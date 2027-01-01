#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# table.py NAME... : the same chains side by side for several engines. For each recording that the reading nearest to the text refuses in at least one of them:
# who is accepted in it (yes), only in other readings (other), or in none (NO), and the first fault.
import sys, re
sys.argv, names = ["summary.py", "engines/" + sys.argv[1]], sys.argv[1:]
import io, contextlib
def load(n):
    sys.argv = ["summary.py", "engines/" + n]; g = {}
    with contextlib.redirect_stdout(io.StringIO()): exec(open("summary.py").read(), g)
    return g
E = {n: load(n) for n in names}; rows = {}
for n, g in E.items():
    for v in g["all_"]:
        k = (v.f.split("-")[0], v.name); s = "yes" if g["accepts"](v, g["NEAREST"]) else "other" if v.ok else "NO"
        r = rows.setdefault(k, {}); old = r.get(n); rank = ["yes", "other", "NO"]
        if old is None or rank.index(s) > rank.index(old[0]): r[n] = (s, re.sub(r"step \d+: ", "", (v.near or [""])[0]))
print("chain | " + " | ".join(names))
for k, r in sorted(rows.items()):
    if any(x[0] != "yes" for x in r.values()):
        print(f"{k[0]} {k[1]} | " + " | ".join(r.get(n, ("-",))[0] for n in names)); seen = set()
        for n in names:
            w = r.get(n, ("", ""))
            if w[0] not in ("", "yes") and w[1][:60] not in seen: seen.add(w[1][:60]); print(f"      {n}: {w[1][:230]}")
