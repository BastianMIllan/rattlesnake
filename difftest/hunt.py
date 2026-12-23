#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

"""Compares the answers of three VMs on the same cases and saves each disagreement as a reproducer.

  hunt.py cases|cases3|exec LABEL CASES INTERP JIT OURS FINDS [PROGRAM.so]

INTERP and JIT are Agave 4.5.1's answers with its interpreter and with its JIT, which is how
validators run programs; OURS is the proved VM's. `cases` files hold one generated program
per case (`agave-run CASES`, `runner CASES`), `cases3` the same for sBPF version 3 (`agave-run
v3 CASES`, `runner v3 CASES`); `exec` files hold inputs for one real program
(`agave-run exec PROGRAM.so CASES`), whose answers start with the loader's line.

The JIT has to give the interpreter's answer, field for field. Where only the memory differs, after
the compute budget ran out (code 0), the run is counted as `jit-budget-memory`. Agave 4.5.1's JIT
looks at the budget before each load and store, so there this count has to be 0. That of Agave
4.3.2 looks only at branches and calls, and stores before that may differ. Agave throws away what a
failed instruction wrote.

Ours must give the interpreter's answer exactly, except for runs that reach a syscall the spec
doesn't model yet (` nm:`). They are counted apart, and `unmodeled.py` compares them up to there.

Each disagreement goes to FINDS as LABEL-caseN.bin, a file with that one case, which the same
commands run on their own, and LABEL-caseN.txt, with the three answers and those commands.
Prints one line of counts.
"""
import os
import struct
import sys

MAX_SAVED = 20


def spans(mode, data):
    """The byte range of each case, and whether its table of functions has one past the program's
    end. The generator makes such tables to test `call` faults; Agave's ELF loader never does (it
    checks every function it registers against `.text`), and its JIT relies on that and panics."""
    at, out = 0, []

    def u64():
        nonlocal at
        v = struct.unpack_from("<Q", data, at)[0]
        at += 8
        return v

    while at < len(data):
        start, outside = at, False
        if mode == "exec":
            u64(), u64(), u64()  # budget, heap and the address of the instruction's data
            for _ in range(u64()):
                u64(), u64()
                n = u64()
                at += n
        else:
            n = u64()
            slots = n // 8
            at += n  # program
            u64()  # budget
            at += 8 * 11  # registers
            for _ in range(u64()):
                u64(), u64()
                n = u64()
                at += n
            for _ in range(u64()):
                u64()
                outside |= u64() >= slots
        out.append((start, at, outside))
    return out


def jit_view(line):
    f = line.split(" ")
    if len(f) >= 7 and f[:3] == ["1", "F", "0"]:
        f[6] = "*"
    return " ".join(f)


def main():
    mode, label, cases, interp, jit, ours, finds = sys.argv[1:8]
    program = sys.argv[8] if len(sys.argv) > 8 else ""
    data = open(cases, "rb").read()
    a = open(interp).read().splitlines()
    j = open(jit).read().splitlines()
    o = open(ours).read().splitlines()
    head = 1 if mode == "exec" else 0
    case_spans = spans(mode, data)
    if not (len(a) == len(j) == len(o) == len(case_spans) + head):
        print(f"{label} BROKEN: {len(case_spans)} cases, {len(a)}/{len(j)}/{len(o)} answers")
        sys.exit(1)
    n = jit_same = jit_budget = jit_diff = jit_outside = ours_same = ours_nm = ours_diff = saved = 0
    for i, (x, y, z) in enumerate(zip(a, j, o)):
        jit_bad = x != y and jit_view(x) != jit_view(y)
        if jit_bad and i >= head and case_spans[i - head][2] and y.startswith("1 PANIC "):
            # Where the JIT does give an answer for such a table, it has to be the right one.
            jit_bad = False
            jit_outside += 1
        elif x != y and not jit_bad:
            jit_budget += 1
        elif not jit_bad:
            jit_same += 1
        else:
            jit_diff += 1
        if i >= head and x[:1] == "0":
            # The verifier refused the program, so Agave never runs it; the runner runs it anyway
            # for its own tests. Only the verdict is compared, as `difftest cmp` does.
            ours_bad = z[:1] != "0"
            ours_same += not ours_bad
            ours_diff += ours_bad
        elif " nm:" in z:
            ours_nm += 1
            ours_bad = False
        else:
            ours_bad = x != z
            ours_same += not ours_bad
            ours_diff += ours_bad
        if i < head:
            # The loader's line: it must match, but it isn't a run.
            if jit_bad or ours_bad:
                print(f"{label} LOAD DIFFERS")
            jit_same -= not jit_bad
            ours_same -= not ours_bad
        n += 1
        if (jit_bad or ours_bad) and saved < MAX_SAVED:
            saved += 1
            name = f"{label}-case{i - head}" if i >= head else f"{label}-load"
            os.makedirs(finds, exist_ok=True)
            if i >= head:
                s, e, _ = case_spans[i - head]
                open(os.path.join(finds, name + ".bin"), "wb").write(data[s:e])
            if mode == "exec":
                run = f"agave-run exec {program} {name}.bin   (AGAVE_JIT=1 for the JIT)\nrunner exec {program} {name}.bin"
            else:
                v = "v3 " if mode == "cases3" else ""
                run = f"agave-run {v}{name}.bin   (AGAVE_JIT=1 for the JIT)\nrunner {v}{name}.bin"
            what = " and ".join(w for w, bad in (("the JIT differs from the interpreter", jit_bad),
                                                 ("the proved VM differs from the interpreter", ours_bad)) if bad)
            open(os.path.join(finds, name + ".txt"), "w").write(
                f"{what}\n\ninterpreter: {x}\njit:         {y}\nrattle:      {z}\n\nto run it again:\n{run}\n")
    print(f"{label} runs {n - head} jit-same {jit_same} jit-budget-memory {jit_budget} jit-diff {jit_diff} "
          f"jit-outside {jit_outside} "
          f"ours-same {ours_same} ours-nm {ours_nm} ours-diff {ours_diff}")


if __name__ == "__main__":
    main()
