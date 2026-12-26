#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""tables.py OUT_DIR RESULTS_DIR ... : the tables of this folder, out of what the replay wrote for one window or several

totals.json   the counts of all windows together
hours.csv     the main counts of every window
programs.tsv  every program that is given the list of instructions or checks signatures, with what came out
failures.tsv  what worked and fails now, by reason and program, with examples"""
import collections, csv, json, os, sys

csv.field_size_limit(10**9)
out, folders = sys.argv[1], sys.argv[2:]
os.makedirs(out, exist_ok=True)
read = lambda name: csv.DictReader(open(name, encoding="utf8", newline=""), delimiter="\t", quoting=csv.QUOTE_NONE)
CHECKS = ("Ed25519SigVerify111111111111111111111111111", "KeccakSecp256k11111111111111111111111111111", "Secp256r1SigVerify1111111111111111111111111")
PLAIN = CHECKS + ("ComputeBudget111111111111111111111111111111", "11111111111111111111111111111111", "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL", "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb")

CLASSES = ["same", "other log or units", "works, other return data or inner instructions", "works, other accounts", "fails with another error", "failed, now works", "worked, now fails"]
hours = open(out + "/hours.csv", "w", newline="")
print("window,first slot,last slot,transactions,already v1,written again,the same,with instructions for the compute budget,of these worked before,worked and fails now", file=hours)
total = {"transactions": 0, "already_v1": 0, "not_converted": 0, "ways": {}, "without_limits": {}}
programs = collections.defaultdict(collections.Counter)
by = collections.defaultdict(dict)
for f in folders:
    s = json.load(open(f + "/summary.json"))
    assert not s["plant"] and s["not_converted"] == 0
    slots, (k, d) = [int(l.split(",")[0]) for l in open(f + "/bytes.csv")], (s["ways"][w] for w in ("keep", "drop"))
    print(os.path.basename(os.path.normpath(f)), min(slots), max(slots), s["transactions"], s["already_v1"], k["original_worked"] + k["original_failed"], k["result"]["same"], d["original_worked"] + d["original_failed"], d["original_worked"], d["result"]["worked, now fails"], sep=",", file=hours)
    for k in ("transactions", "already_v1", "not_converted"):
        total[k] += s[k]
    for k, n in s["without_limits"].items():
        total["without_limits"][k] = total["without_limits"].get(k, 0) + n
    for way, x in s["ways"].items():
        t = total["ways"].setdefault(way, {"original_worked": 0, "original_failed": 0, "units_where_both_worked": [0, 0], "result": {}})
        for k in ("original_worked", "original_failed"):
            t[k] += x[k]
        t["units_where_both_worked"] = [a + b for a, b in zip(t["units_where_both_worked"], x["units_where_both_worked"])]
        for k, n in x["result"].items():
            t["result"][k] = t["result"].get(k, 0) + n
    for r in read(f + "/programs.tsv"):
        for k, n in r.items():
            if k not in ("way", "program"):
                programs[r["program"]][r["way"], k] += int(n)
    for r in read(f + "/differences.tsv"):
        by[r["slot"], r["index"]][r["way"]] = r
json.dump(total, open(out + "/totals.json", "w"), indent=1)

with open(out + "/programs.tsv", "w", newline="") as f:
    print("program", "keep: all the same", *("drop: " + c for c in CLASSES), "blank: the same", "blank: not the same", sep="\t", file=f)
    for p, c in sorted(programs.items(), key=lambda t: (-t[1]["drop", "worked, now fails"], -sum(t[1].values()), t[0])):
        blank = {k: n for (w, k), n in c.items() if w == "blank"}
        assert sum(n for (w, k), n in c.items() if w == "keep") == c["keep", "same"]
        print(p, c["keep", "same"], *(c["drop", k] for k in CLASSES), blank.get("same", 0), sum(blank.values()) - blank.get("same", 0), sep="\t", file=f)

groups, checks = collections.defaultdict(list), 0
for x in by.values():
    d = x.get("drop")
    if not d or d["class"] != "worked, now fails":
        continue
    if d["at"] in CHECKS:
        checks += 1
        r, b = (x.get(way) for way in ("renumber", "both"))
        fails = r is not None and r["class"] == "worked, now fails"
        assert not (fails and b and b["class"] == "worked, now fails")
        reason = "signature check names an instruction by number" + (", and so does the instruction of the program" if fails else "")
        program = next(p for p in d["programs"].split(",") if p not in PLAIN) if r is None or r["at"] == "-" else r["at"]
    else:
        program, reason = d["at"], "reads the settings out of the list" if "blank" in x else "looks at the list in another way"
    groups[reason, program].append(d)
# every one of these ran again with the right number in the check, and every one that needs a second number with both
assert total["ways"]["renumber"]["original_worked"] == checks
assert total["ways"]["both"]["original_worked"] >= sum(len(l) for (reason, _), l in groups.items() if reason.endswith("of the program"))
with open(out + "/failures.tsv", "w", newline="") as f:
    print("reason", "program", "transactions", "fee payers", "most frequent error", "its last words", "examples", sep="\t", file=f)
    for (reason, program), l in sorted(groups.items(), key=lambda t: -len(t[1])):
        most = lambda k: collections.Counter(r[k] for r in l).most_common(1)[0][0]
        pick = [l[0], l[len(l) // 2], l[-1]]
        print(reason, program, len(l), len({r["payer"] for r in l}), most("after"), most("says") if not reason.startswith("signature") else "-", " ".join(dict.fromkeys(r["signature"] for r in pick)), sep="\t", file=f)
reasons = collections.Counter()
for (reason, _), l in groups.items():
    reasons[reason] += len(l)
print(dict(reasons), "| fee payers", len({r["payer"] for l in groups.values() for r in l}), "| programs", len({p for _, p in groups}))
