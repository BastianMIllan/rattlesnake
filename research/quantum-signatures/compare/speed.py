"""Times the paths on the same valid signatures, on one processor.

    python3 -I speed.py PATHS PROCESSOR ROUNDS

PATHS is a file like paths.txt. The signatures are the first 2,000 valid ones of border.bin with a
short message: 40 bytes, and a context of 32. Counted is the processor time in user mode of the
whole program, minus the time that it needs for the same file with signatures of a wrong length,
which it reads and refuses before any work. Of all rounds the smallest time counts."""

import os
import resource
import struct
import subprocess
import sys
import tempfile

SIGNATURES = 2000


def cases(data):
    at = 0
    while at < len(data):
        _, expected, _, *lengths = struct.unpack_from("<HBB4I", data, at)
        at += 20
        fields = []
        for n in lengths:
            fields.append(data[at : at + n])
            at += n
        yield expected, fields


def runner_input(chosen):
    return b"".join(struct.pack("<HBB4I", 1, 1, 0, *map(len, f)) + b"".join(f) for f in chosen)


def proved_input(chosen):
    lines = (" ".join(["verify 44", key.hex(), msg.hex(), ctx.hex(), sig.hex()]) for key, ctx, msg, sig in chosen)
    return ("\n".join(lines) + "\n").encode()


def user_time(command, env, data=None):
    before = resource.getrusage(resource.RUSAGE_CHILDREN).ru_utime
    done = subprocess.run(command, input=data, capture_output=True, env={**os.environ, **env}, check=True)
    return resource.getrusage(resource.RUSAGE_CHILDREN).ru_utime - before, done.stdout


paths_file, processor, rounds = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
os.sched_setaffinity(0, {processor})
good = []
for expected, fields in cases(open("border.bin", "rb").read()):
    if expected == 1 and len(fields[2]) <= 200:
        good.append(fields)
    if len(good) == SIGNATURES:
        break
short = [[key, ctx, msg, sig[:-1]] for key, ctx, msg, sig in good]
long = [[key, ctx, msg, sig + b"\0"] for key, ctx, msg, sig in good]

paths = []
for line in open(paths_file):
    if not line.startswith("#"):
        name, env, program = line.rstrip("\n").split("|")
        paths.append((name, dict(e.split("=", 1) for e in env.split(",") if e), program))

times = {name: [] for name, _, _ in paths}
with tempfile.TemporaryDirectory(dir="/dev/shm") as tmp:
    open(f"{tmp}/good", "wb").write(runner_input(good))
    open(f"{tmp}/bad", "wb").write(runner_input(short))
    good_lines, bad_lines = proved_input(good), proved_input(long)
    for _ in range(rounds):
        for name, env, program in paths:
            if program.startswith("judge:"):
                work, out = user_time([program[6:]], env, good_lines)
                assert out.split() == [b"valid"] * SIGNATURES
                rest, out = user_time([program[6:]], env, bad_lines)
                assert out.split() == [b"invalid"] * SIGNATURES
            else:
                work, _ = user_time([program, f"{tmp}/good", f"{tmp}/out"], env)
                assert open(f"{tmp}/out", "rb").read() == b"\1" * SIGNATURES
                rest, _ = user_time([program, f"{tmp}/bad", f"{tmp}/out"], env)
                assert set(open(f"{tmp}/out", "rb").read()) <= {0, 2}
            times[name].append((work, rest))

print(f"microseconds per check: {SIGNATURES} signatures, processor {processor}, best of {rounds}")
for name, all_times in times.items():
    best = min(t[0] for t in all_times) - min(t[1] for t in all_times)
    print(f"{best / SIGNATURES * 1e6:8.1f}  {name}")
