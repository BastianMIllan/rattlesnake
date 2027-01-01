#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""compare.py NAME NAME ... : in which chains do these versions come to the same? Reads what run.sh has written to work/NAME/out

Three things are compared block by block, because other validators would notice them:
  hash       slot and bank hash of every block
  money      the capitalization, as the engine keeps it and counted again over all accounts
  decision   whether a snapshot is taken or refused, and whether the chain stops
"together" counts the chains that are the same in all three. A chain that one version refuses ends there, so it mostly differs in the hashes and the money, too.
"print" is stricter: every line that the program prints is the same. It has also what no hash covers, for example the field rent_epoch of an account.

For each chain that differs it says which versions agree with each other, and shows the first line in which they don't, with the reason of a refusal.
WORK=DIR  where the versions are (default work). The exit code is 0 if nothing differs in the first three, 1 if something does, 2 if an output is missing."""
import os, re, sys

WHAT = ("hash", "money", "decision", "together", "print")
BLOCK = re.compile(r"  slot (\d+) epoch \d+ hash (\w+) capitalization (\d+) \(counted (\d+)\)$")
WORK = os.environ.get("WORK") or os.path.join(os.path.dirname(os.path.abspath(__file__)), "work")


def read(version):
    """chain -> what it printed, and why it refused something"""
    folder, chains = os.path.join(WORK, version, "out"), {}
    for f in sorted(os.listdir(folder)) if os.path.isdir(folder) else []:
        if f.endswith(".txt"):
            out, err = (open(os.path.join(folder, f[:-4] + e), errors="replace").read() for e in (".txt", ".err"))
            if out.startswith("chain: ") and "Cannot allocate memory" not in err and "  ended with" not in out:
                chains[f[:-4]] = out.splitlines(), err.splitlines()
    return chains


def is_decision(line):
    return "taken" in line or "refused" in line


def facts(lines):
    blocks = [m.groups() for m in map(BLOCK.match, lines) if m]
    # a taken snapshot is followed by whether its hash is the same. That belongs to the hashes, which are compared anyway
    decisions = [re.sub(", the same hash.*", "", x) for x in lines if is_decision(x)]
    hashes, money = [b[:2] for b in blocks], [(b[0], b[2], b[3]) for b in blocks]
    return {"hash": hashes, "money": money, "decision": decisions, "together": (hashes, money, decisions), "print": lines}


def groups(values):
    """[a, b, a] -> [[0, 2], [1]]"""
    found = []
    for i, v in enumerate(values):
        for g in found:
            if values[g[0]] == v:
                g.append(i)
                break
        else:
            found.append([i])
    return found


def main(names):
    if len(names) < 2 or names[0] in ("-h", "--help"):
        sys.exit(__doc__)
    runs = [read(n) for n in names]
    ids = sorted({k for r in runs for k in r}, key=lambda k: (k[0] != "s", k))
    complete = [k for k in ids if all(k in r for r in runs)]
    missing = [(n, [k for k in ids if k not in r]) for n, r in zip(names, runs)]
    all_facts = {k: [facts(r[k][0]) for r in runs] for k in complete}
    title = lambda k: runs[0][k][0][0][len("chain: "):]

    count = {c: sum(k[0] == c for k in complete) for c in "so"}
    blocks = sum(len(all_facts[k][0]["hash"]) for k in complete)
    print(f"{count['s']} chains of stakes, {count['o']} of open. {names[0]} makes {blocks:,} blocks in them.\n")
    print("How many chains are the same:\n")
    wide = max(24, *(len(a) + len(b) + 5 for a in names for b in names))
    print(" " * wide + "".join(f"{p:>10}{'':40}" for p in ("stakes", "open")).rstrip())
    print(" " * wide + ("".join(f"{w:>10}" for w in WHAT)) * 2)
    rows = [(f"{a} and {b}", (i, j)) for i, a in enumerate(names) for j, b in enumerate(names) if i < j]
    if len(names) > 2:
        rows.append((f"all {len(names)}", tuple(range(len(names)))))
    for label, who in rows:
        cells = [sum(all(all_facts[k][i][w] == all_facts[k][who[0]][w] for i in who) for k in complete if k[0] == c) for c in "so" for w in WHAT]
        print(f"{label:{wide}}" + "".join(f"{c:>10}" for c in cells))

    different = 0
    for only_print in (False, True):
        list_ = []
        for k in complete:
            what = [w for w in WHAT[:3] if len(groups([f[w] for f in all_facts[k]])) > 1]
            if only_print == (not what) and len(groups([f["print"] for f in all_facts[k]])) > 1:
                list_.append((k, what))
        if not only_print:
            different = len(list_)
        if not list_:
            continue
        print("\nDifferent only in lines that no hash and no decision of these chains depends on:" if only_print else "\nDifferent:")
        for k, what in list_:
            # a chain can agree in the hashes and differ in a decision: the versions are put together by everything that is seen from outside
            seen = [f["print" if only_print else "together"] for f in all_facts[k]]
            print(f"\n{k}  {title(k)}\n      " + (", ".join(what) + ": " if what else "") + " | ".join(" = ".join(names[i] for i in g) for g in groups(seen)))
            first_difference(names, groups(seen), [r[k] for r in runs])
    for n, m in missing:
        if m:
            print(f"\nNO OUTPUT of {n} for: {' '.join(m)}")
    return 2 if any(m for _, m in missing) or not complete else 1 if different else 0


def first_difference(names, parts, runs):
    """the first line in which the groups differ, and why one of them refuses"""
    texts = [runs[g[0]][0] for g in parts]
    at = next((i for i, x in enumerate(zip(*texts)) if len(set(x)) > 1), min(map(len, texts)))
    for g, t in zip(parts, texts):
        line = t[at].strip() if at < len(t) else "(nothing more)"
        print(f"      {names[g[0]]}: {line[:260]}")
        why = [x.strip() for x in runs[g[0]][1] if re.match(r"  .*(stopped|loading|saving): ", x)]
        if why and any("refused" in x for x in t):
            print(f"        its reason: {why[-1][:330]}")


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
