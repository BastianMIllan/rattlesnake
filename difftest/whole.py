#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Runs whole generated programs on Agave's interpreter, on Agave's JIT and on the proved VM.

  whole.py [PROGRAMS] [JOBS] [FIRST SEED]

First come PROGRAMS programs for sBPF version 0 and as many for version 3 (`programs.py`), each
with 12 inputs. An input runs once with many compute units, and then with 14 other budgets: small
ones, some on the way to the end, and those around the units that the first run used. That makes
180 runs for each program. Then come the cases of `edges.py`: every kind of access at the ends of
every region. Each of them runs with many units and once more with few.

All three answers have to be the same, for loading the program and for every run. No run is set
aside, because these programs call only system calls that the specification has. A run with
different answers goes to finds/, together with its program and the commands that run it again.
"""
import collections
import concurrent.futures
import os
import random
import struct
import subprocess
import sys

import edges
import programs

AGAVE, RUNNER = "../agave/target/release/agave-run", "../bazel-bin/runner/runner"
INPUTS, BUDGETS, MAX_SAVED = 12, 14, 3
PARTS = 16  # of the cases of edges.py, so that several processors share them


def answers(vm, elf, cases, jit=False):
    env = {k: v for k, v in os.environ.items() if k != "AGAVE_JIT"}
    if jit:
        env["AGAVE_JIT"] = "1"
    out = subprocess.run([vm, "exec", elf, cases], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                         text=True, env=env, check=True)
    return out.stdout.splitlines()


def used(answer):
    return int(answer.split(" ", 4)[3])


def end(answer):
    f = answer.split(" ", 3)
    if f[0] == "0":
        return "refused"
    return "ended" if f[1] == "E" else "out of units" if f[2] in ("0", "s:budget") else "failed"


def save(name, elf, case, lines):
    os.makedirs("finds", exist_ok=True)
    for path, data in ((name + ".so", open(elf, "rb").read()), (name + ".bin", case)):
        open("finds/" + path, "wb").write(data)
    with open(f"finds/{name}.txt", "w") as f:
        f.write("interpreter: %s\njit:         %s\nrattle:      %s\n\nto run it again:\n" % lines)
        f.write(f"agave-run exec {name}.so {name}.bin   (AGAVE_JIT=1 for the JIT)\nrunner exec {name}.so {name}.bin\n")


def compare(label, elf, cases, count):
    """Runs these cases on all three, adds to `count`, and saves what differs. The interpreter's answers."""
    path = elf[:-3] + ".bin"
    open(path, "wb").write(b"".join(cases))
    a, j, o = answers(AGAVE, elf, path), answers(AGAVE, elf, path, jit=True), answers(RUNNER, elf, path)
    if not len(a) == len(j) == len(o) == len(cases) + 1:
        raise RuntimeError(f"{label}: {len(cases)} cases, {len(a)}/{len(j)}/{len(o)} answers")
    saved = 0
    for n, (x, y, z) in enumerate(zip(a, j, o)):
        count["jit-diff"] += x != y
        count["ours-diff"] += x != z
        if (x != y or x != z) and saved < MAX_SAVED:
            saved += 1
            save(f"{label}-case{n - 1}" if n else f"{label}-load", elf, cases[max(n, 1) - 1], (x, y, z))
        if n:  # the first line is the answer to loading the program
            count["runs"] += 1
            count[end(x)] += 1
            if x[0] == "1":
                count["units"] += used(x)
                count["at 64 calls"] += x.split(" ", 6)[5] == "64"
    os.remove(path)
    return a[1:]


def whole(version, seed):
    """One generated program."""
    count, rng = collections.Counter(programs=1), random.Random(seed + 1)
    elf = f"hunt/whole-{os.getpid()}.so"
    program = programs.program(version == 3, seed)
    open(elf, "wb").write(program.elf())
    inputs = program.inputs(INPUTS)
    many = [programs.case(rng.choice([3000, 20000, 60000, 200000]), *i) for i in inputs]
    first = compare(f"whole-v{version}-{seed}", elf, many, count)
    few = [programs.case(b, *i) for i, x in zip(inputs, first) if x[0] == "1"
           for b in programs.budgets(rng, used(x), BUDGETS)]
    if few:
        compare(f"whole-few-v{version}-{seed}", elf, few, count)
    os.remove(elf)
    return version, "whole programs", count


def ends(version, seed, part):
    """The ends of the regions."""
    count, rng = collections.Counter(programs=part == 0), random.Random(seed + part)
    elf = f"hunt/edges-{version}-{part}.so"
    program = edges.Probe(version == 3)
    open(elf, "wb").write(program.elf())
    many = [c for n, c in enumerate(edges.inputs(program)) if n % PARTS == part]
    first = compare(f"edges-v{version}-{part}", elf, many, count)
    few = []
    for case, x in zip(many, first):
        u = used(x)
        few.append(struct.pack("<Q", rng.choice([max(u, 1) - 1, u, u + 1, rng.randrange(u + 1)])) + case[8:])
    compare(f"edges-few-v{version}-{part}", elf, few, count)
    os.remove(elf)
    return version, "ends of regions", count


def main():
    given = [int(x) for x in sys.argv[1:]]
    n, jobs, seed = given + [500, 8, 1][len(given):]
    os.chdir(os.path.dirname(os.path.abspath(__file__)))
    os.makedirs("hunt", exist_ok=True)
    total, broken = collections.defaultdict(collections.Counter), 0
    with concurrent.futures.ProcessPoolExecutor(jobs) as pool:
        work = [pool.submit(whole, v, seed + k) for k in range(n) for v in (0, 3)]
        work += [pool.submit(ends, v, seed, part) for part in range(PARTS) for v in (0, 3)]
        for done in concurrent.futures.as_completed(work):
            try:
                version, what, count = done.result()
                total[version, what] += count
            except Exception as e:
                broken += 1
                print("BROKEN:", e)
    for (version, what), c in sorted(total.items(), key=lambda t: (t[0][1], t[0][0])):
        print(f"{what}, v{version}: {c['programs']} programs, {c['runs']} runs: {c['ended']} ended, "
              f"{c['failed']} failed ({c['at 64 calls']} at 64 calls), {c['out of units']} out of units, "
              f"{c['refused']} refused, {c['units']} units; JIT vs interpreter: {c['jit-diff']} DIFFER; "
              f"proved VM vs interpreter: {c['ours-diff']} DIFFER")
    if broken or any(c["jit-diff"] or c["ours-diff"] for c in total.values()):
        sys.exit(1)


if __name__ == "__main__":
    main()
