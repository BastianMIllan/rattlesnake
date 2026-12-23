#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Compares the runs that reach a syscall the specification does not model, up to that syscall.

  unmodeled.py cases|cases3|exec LABEL CASES OURS AGAVE RUNNER [PROGRAM.so]

OURS holds the proved VM's answers to CASES. A run that reaches such a syscall stops there with
` nm:KEY` and the compute units used so far, the call itself included. Here each of these cases
runs once more on both VMs, with just that many units as its budget. The syscall then fails in
Agave at its first charge, before it does anything else. So the compute units, the call depth, the
memory and the log of both VMs have to be the same: they are the state at the call.
`sol_alloc_free_` is free, so there Agave runs out of units at the next instruction. It changes no
memory of the program. Agave runs the cases on its interpreter and on its JIT.

Prints one line of counts, then one line for each syscall with its key.
"""
import collections
import os
import struct
import subprocess
import sys

from hunt import spans

ALLOC_FREE = "2213547663"


def main():
    mode, label, cases, ours, agave, runner = sys.argv[1:7]
    args = {"cases": [], "cases3": ["v3"], "exec": ["exec"] + sys.argv[7:8]}[mode]
    head = 1 if mode == "exec" else 0
    data = open(cases, "rb").read()
    lines = open(ours).read().splitlines()[head:]
    cut, first, outside = bytearray(), [], []
    for (start, end, out), line in zip(spans(mode, data), lines, strict=True):
        # A program that the verifier refuses never runs in Agave: hunt.py compares that verdict.
        if " nm:" in line and line[0] == "1":
            field = line.split(" ")
            at = start if mode == "exec" else start + 8 + struct.unpack_from("<Q", data, start)[0]
            cut += data[start:at] + struct.pack("<Q", int(field[3])) + data[at + 8:end]
            first.append(field)
            outside.append(out)
    path = ours + ".cut"
    open(path, "wb").write(cut)

    def run(vm, jit):
        env = {k: v for k, v in os.environ.items() if k != "AGAVE_JIT"} | ({"AGAVE_JIT": "1"} if jit else {})
        out = subprocess.run([vm] + args + [path], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                             text=True, env=env, check=True)
        return [line.split(" ") for line in out.stdout.splitlines()[head:]]

    same, differ = collections.Counter(), collections.Counter()
    if first:
        for f, no_jit, a, j, o in zip(first, outside, run(agave, False), run(agave, True), run(runner, False),
                                      strict=True):
            # The cut budget does not change where the proved VM stops.
            assert o[:6] == f[:6], (f, o)
            key = f[2][3:]
            stop = "0" if key == ALLOC_FREE else "s:budget"
            # No loader makes a table with a function past the program's end, and the JIT panics there.
            good = (a == j or no_jit and j[1] == "PANIC") and a[:4] == ["1", "F", stop, o[3]] and a[5:] == o[5:]
            (same if good else differ)[key] += 1
            if not good and sum(differ.values()) <= 3:
                print(f"  DIFF {label}\n    agave {' '.join(a)}\n    jit   {' '.join(j)}\n    ours  {' '.join(o)}")
    os.remove(path)
    print(f"{label} unmodeled {len(first)} upto-same {sum(same.values())} upto-diff {sum(differ.values())}")
    for key in sorted(same | differ, key=int):
        print(f"  key {key} upto-same {same[key]} upto-diff {differ[key]}")


if __name__ == "__main__":
    main()
