# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Makes the bytes for popcorn again from fib.bin, the machine code that Fang wrote, and compares them with the three .hex files.

    python3 research/popcorn/make.py

fib.bin and shared.bin have the format that fang/example/README.md describes.
"""
import pathlib, struct

here = pathlib.Path(__file__).resolve().parent
program, shared = (here / "fib.bin").read_bytes(), (here / "shared.bin").read_bytes()
distance = struct.unpack_from("<Q", program, 24)[0]             # from the shared routines to this code
size = struct.unpack_from("<I", program, 48)[0]
code = program[4096 + 64:4096 + size]                           # the first 64 bytes are filling that never runs

# the routines of the engine: their places count from the first byte of the shared code
names = "fail sysr slow_ix slow_ra fin_ix finret deepr callxr firstr entry ended memcpy memcmp memset memmove".split()
routines = dict(zip(struct.unpack_from("<15I", shared, 40), names))
at = 4096 + struct.unpack_from("<I", shared, 100)[0]
at += 4 + 8 * struct.unpack_from("<I", shared, at)[0]
for k in range(struct.unpack_from("<I", shared, at)[0]):
    key, _, place = struct.unpack_from("<3Q", shared, at + 4 + 24 * k)
    routines[place] = "sol_log_64_" if key == 0x5C2A3178 else f"system call {key:08x}"

# the jumps and calls that leave the program's code: (where the distance stands, where it leads)
leaving = []
for k in range(1, len(code) - 3):
    to = distance + 64 + k + 4 + struct.unpack_from("<i", code, k)[0]
    if to in routines and (code[k - 1] in (0xE8, 0xE9) or code[k - 1] >> 4 == 8 and code[k - 2] == 0x0F):
        leaving.append((k, routines[to]))


def whole(units):
    """our starting piece with this many compute units, and Fang's code behind it"""
    start = bytes.fromhex("b816000000 bf0f000000 0f0b")         # asks popcorn for a page of memory for the stack
    start += b"\xbf" + struct.pack("<I", 0x8000080)             # rdi: here Fang's code keeps the limit of its stack
    start += b"\xbd" + struct.pack("<I", units)                 # ebp: the compute units that are left
    start += b"\xe8" + struct.pack("<i", 28)                    # calls the program
    end = len(start)
    start += b"\xeb\xfe"                                        # it has ended, or its units have: wait here
    log = len(start)
    start += bytes.fromhex("83ed64 78") + struct.pack("b", end - log - 5)               # sol_log_64_ costs 100 units
    start += bytes.fromhex("52 57 31d2 31ff 4989f2 b810000000 0f0b 31c0 5f 5a c3")      # sends r1 to popcorn's worker
    out = bytearray(start + code)
    for k, name in leaving:
        to = log if name == "sol_log_64_" else end
        struct.pack_into("<i", out, len(start) + k, to - (len(start) + k + 4))
    return start, out


start, fib = whole(200_000)
print(f"{len(start)} bytes at the start: ours, not proved")
print(f"{len(code)} bytes behind them: Fang's machine code, with {len(leaving)} other jump distances")
for k, name in leaving:
    print(f"  byte {len(start) + k}: led to {name} in our engine, leads to {'our code for it' if name == 'sol_log_64_' else 'the end'} now")
same = [k for k in range(len(code)) if fib[len(start) + k] != code[k] and not any(j <= k < j + 4 for j, _ in leaving)]
print("all other bytes are Fang's:", not same)
flipped = bytearray(fib)
flipped[161] ^= 8                                               # 5b, pop rbx, becomes 53, push rbx
for name, made in ("fib.hex", fib), ("fib-1000.hex", whole(1_000)[1]), ("fib-flipped.hex", flipped):
    print(f"{name}: {len(made)} bytes,", "the same" if made.hex() == (here / name).read_text().strip() else "NOT THE SAME")
