#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Token transfers for the side-by-side demo.

  demo.py make PROGRAM out.bin      the scenarios' inputs for PROGRAM (ptoken or token2022)
  demo.py show PROGRAM cases.bin AGAVE JIT RATTLE
                                    the three VMs' answers (`show` mode), decoded side by side

Each scenario is one instruction to the token program, on accounts serialized the way Agave hands
them to a program. `show` reads every account back out of the memory each VM left behind, so the
balances it prints are what the programs actually wrote, not what we expect them to write.
"""
import hashlib
import struct
import sys

from inputs import IDS, SYSTEM, Account, b58, mint_data, serialize, token_data

DECIMALS = 6
UNIT = 10 ** DECIMALS
TOKEN_ERRORS = [
    "NotRentExempt", "InsufficientFunds", "InvalidMint", "MintMismatch", "OwnerMismatch",
    "FixedSupply", "AlreadyInUse", "InvalidNumberOfProvidedSigners", "InvalidNumberOfRequiredSigners",
    "UninitializedState", "NativeNotSupported", "NonNativeHasBalance", "InvalidInstruction",
    "InvalidState", "Overflow", "AuthorityTypeNotSupported", "MintCannotFreeze", "AccountFrozen",
    "MintDecimalsMismatch", "NonNativeNotSupported",
]
BUILTIN_ERRORS = {
    1: "Custom(0)", 2: "InvalidArgument", 3: "InvalidInstructionData", 4: "InvalidAccountData",
    5: "AccountDataTooSmall", 6: "InsufficientFunds", 7: "IncorrectProgramId",
    8: "MissingRequiredSignature", 9: "AccountAlreadyInitialized", 10: "UninitializedAccount",
    11: "NotEnoughAccountKeys", 12: "AccountBorrowFailed",
}


def key(name):
    return hashlib.sha256(b"rattlesnake demo " + name.encode()).digest()


def scenarios(program):
    pid = b58(IDS[program])
    mint_key = key("mint")
    alice, bob, mallory, authority = key("alice"), key("bob"), key("mallory"), key("mint authority")

    def world():
        mint = Account(mint_key, pid, 1_461_600, mint_data(authority, 5_000 * UNIT, DECIMALS))
        a = Account(key("alice's token account"), pid, 2_039_280, token_data(mint_key, alice, 1_000 * UNIT))
        b = Account(key("bob's token account"), pid, 2_039_280, token_data(mint_key, bob, 100 * UNIT))
        signer = lambda k, signs=True: Account(k, SYSTEM, 0, b"", signer=signs, writable=False)
        return mint, a, b, signer

    def transfer(amount):
        return bytes([3]) + struct.pack("<Q", amount)

    def checked(amount, decimals=DECIMALS):
        return bytes([12]) + struct.pack("<QB", amount, decimals)

    out = []
    mint, a, b, signer = world()
    out.append(("Alice sends Bob 250 tokens", [a, b, signer(alice)], transfer(250 * UNIT),
                [("Alice", a), ("Bob", b)]))
    mint, a, b, signer = world()
    out.append(("Alice sends Bob 12.5 tokens, checking the mint and its decimals",
                [a, mint, b, signer(alice)], checked(12_500_000), [("Alice", a), ("Bob", b)]))
    mint, a, b, signer = world()
    out.append(("Alice tries to send 2,000 tokens (she has 1,000)", [a, b, signer(alice)],
                transfer(2_000 * UNIT), [("Alice", a), ("Bob", b)]))
    mint, a, b, signer = world()
    out.append(("Mallory signs a transfer out of Alice's account", [a, b, signer(mallory)],
                transfer(1_000 * UNIT), [("Alice", a), ("Bob", b)]))
    mint, a, b, signer = world()
    out.append(("Alice's transfer arrives without her signature", [a, b, signer(alice, signs=False)],
                transfer(250 * UNIT), [("Alice", a), ("Bob", b)]))
    mint, a, b, signer = world()
    out.append(("Alice claims 9 decimals in a checked transfer", [a, mint, b, signer(alice)],
                checked(250 * UNIT, 9), [("Alice", a), ("Bob", b)]))
    mint, a, b, signer = world()
    out.append(("The mint authority mints Bob 1,000 new tokens", [mint, b, signer(authority)],
                bytes([7]) + struct.pack("<Q", 1_000 * UNIT), [("Bob", b), ("Supply", mint)]))
    return out


def make(program, path):
    out = bytearray()
    for _, accounts, data, _ in scenarios(program):
        inp = serialize(accounts, data, b58(IDS[program]))
        out += struct.pack("<QQQ", 200_000, 32 * 1024, len(inp)) + inp
    open(path, "wb").write(out)


def accounts_in(memory):
    """Agave's serialized input, read back: each account's key and data, in order."""
    at, out = 8, []
    (n,) = struct.unpack_from("<Q", memory, 0)
    for _ in range(n):
        if memory[at] != 0xFF:
            out.append(out[memory[at]])
            at += 8
            continue
        k = memory[at + 8:at + 40]
        (length,) = struct.unpack_from("<Q", memory, at + 80)
        data = memory[at + 88:at + 88 + length]
        at += 88 + length + 10240
        at += (-at) % 8
        at += 8
        out.append((k, data))
    return out


def answers(path):
    lines = open(path).read().splitlines()
    return lines[0], [(lines[i], lines[i + 1]) for i in range(1, len(lines), 2)]


def outcome(line):
    f = line.split(" ")
    if f[0] != "1":
        return "refused by the loader", None, []
    logs = []
    if " L " in line:
        logs = [bytes.fromhex(h).decode("utf-8", "replace") for h in line.split(" L ", 1)[1].split(",")]
    used = int(f[3])
    if f[1] == "E":
        r0 = int(f[2])
        if r0 == 0:
            return "ok", used, logs
        if r0 < 2 ** 32:
            name = TOKEN_ERRORS[r0] if r0 < len(TOKEN_ERRORS) else f"Custom({r0})"
            return f"x {name}", used, logs
        return f"x {BUILTIN_ERRORS.get(r0 >> 32, hex(r0))}", used, logs
    return f"x fault {f[2]}", used, logs


def tokens(n):
    whole, frac = divmod(n, UNIT)
    return f"{whole:,}" + (f".{frac:06d}".rstrip("0") if frac else "")


def show(program, cases_path, paths):
    names = ["Agave interpreter", "Agave JIT", "rattlesnake (proved)"]
    runs = [answers(p) for p in paths]
    loads = {r[0] for r in runs}
    every = scenarios(program)
    width = 28
    print(f"  loaded by all three: {'same program, same functions, same entry point' if len(loads) == 1 else 'LOADS DIFFER'}")
    agree = 0
    for i, (title, _, _, watch) in enumerate(every):
        print(f"\n  {i + 1}. {title}")
        print("     " + " " * 16 + "".join(n.ljust(width) for n in names))
        results = [outcome(r[1][i][0]) for r in runs]
        memories = [bytes.fromhex(r[1][i][1][2:]) for r in runs]
        print("     " + "result".ljust(16) + "".join(res[0].ljust(width) for res in results))
        print("     " + "compute units".ljust(16) + "".join(f"{res[1]:,}".ljust(width) for res in results))
        for label, acct in watch:
            cells = []
            for m in memories:
                data = dict(accounts_in(m)).get(acct.key, b"")
                if label == "Supply":
                    before = struct.unpack_from("<Q", acct.data, 36)[0]
                    after = struct.unpack_from("<Q", data, 36)[0]
                else:
                    before = struct.unpack_from("<Q", acct.data, 64)[0]
                    after = struct.unpack_from("<Q", data, 64)[0]
                cells.append(f"{tokens(before)} -> {tokens(after)}" if before != after else f"{tokens(after)} (unchanged)")
            print("     " + label.ljust(16) + "".join(c.ljust(width) for c in cells))
        for line in results[0][2]:
            print("     " + "log".ljust(16) + line)
        same = len({r[1][i][0] for r in runs}) == 1 and len(set(memories)) == 1
        agree += same
        print("     " + ("identical: result, compute units, every log line, every byte of every account"
                         if same else "DIFFERENT"))
    print(f"\n  {agree} of {len(every)} scenarios identical in all three VMs")
    return agree == len(every)


if __name__ == "__main__":
    if sys.argv[1:2] == ["make"] and len(sys.argv) == 4:
        make(sys.argv[2], sys.argv[3])
    elif sys.argv[1:2] == ["show"] and len(sys.argv) == 7:
        sys.exit(0 if show(sys.argv[2], sys.argv[3], sys.argv[4:7]) else 1)
    else:
        raise SystemExit(__doc__)
