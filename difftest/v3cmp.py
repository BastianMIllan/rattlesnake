#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Compares the answers of one program's runs: Agave's interpreter, Agave's JIT and our
runner, line by line (`agave-run exec` and `runner exec` output, the load line first).

  v3cmp.py NAME agave.txt jit.txt ours.txt

Lines where ours stops at a syscall the spec doesn't model (`nm:`) are left out of the Rattle
comparison. Where the JIT ran out of units (fault 0) and only its memory differs, the line is counted
as `budget-memory`: the JIT of Agave 4.3.2 checks the units only at branches and calls, that of 4.5.1
before each load and store too. Prints one summary line and the first differences.
"""
import sys


def jit_view(line):
    f = line.split()
    if len(f) >= 7 and f[:3] == ["1", "F", "0"]:
        f[6] = "-"
    return " ".join(f)


def main():
    name, a, j, o = sys.argv[1], *[open(p).read().splitlines() for p in sys.argv[2:5]]
    assert len(a) == len(j) == len(o), (name, len(a), len(j), len(o))
    ran = same = nm = diff = jsame = jbudget = jdiff = 0
    shown = 0
    for k, (x, y, z) in enumerate(zip(a, j, o)):
        if k > 0 and x.startswith("1 "):
            ran += 1
        if " nm:" in z:
            nm += 1
        elif x == z:
            same += 1
        else:
            diff += 1
            if shown < 3:
                shown += 1
                print(f"  DIFF {name} line {k + 1}: agave `{x[:160]}` ours `{z[:160]}`")
        if x == y:
            jsame += 1
        elif jit_view(x) == jit_view(y):
            jbudget += 1
        else:
            jdiff += 1
            if shown < 6:
                shown += 1
                print(f"  JIT DIFF {name} line {k + 1}: interpreter `{x[:160]}` jit `{y[:160]}`")
    load = "loaded" if a[0].startswith("1 ") else "refused"
    print(f"{name:44} {load:7} {ran:6} runs | ours: {same} same, {nm} nm, {diff} differ | jit: {jsame} same, {jbudget} budget-memory, {jdiff} differ")
    sys.exit(1 if diff or jdiff else 0)


main()
