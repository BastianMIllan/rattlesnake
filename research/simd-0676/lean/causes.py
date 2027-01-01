#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# causes.py NAME... : a table for the report: chains accepted per group in the reading nearest to the text; what one reading accepts at most; totals; attacks
import sys, re, io, contextlib
names = sys.argv[1:]; G = {}
for n in names:
    sys.argv = ["summary.py", "engines/" + n]; g = {}
    with contextlib.redirect_stdout(io.StringIO()): exec(open("summary.py").read(), g)
    G[n] = g
def chains(g, r):
    c = {}
    for v in g["all_"]:
        if v.main: k = v.f.split("-")[0]; x = c.setdefault(k, [g["group"](v.f, v.name), True, True]); x[1] &= bool(g["accepts"](v, r)); x[2] &= bool(v.ok)
    return c
rows = []
for n in names:
    for k in chains(G[n], G[n]["NEAREST"]).values():
        if k[0] not in rows: rows.append(k[0])
print("| chains | " + " | ".join(names) + " |"); print("|---|" + "---|" * len(names))
for w in rows: print(f"| {w} | " + " | ".join((lambda c: f"{sum(x[1] for x in c)} of {len(c)}")([x for x in chains(G[n], G[n]['NEAREST']).values() if x[0] == w]) for n in names) + " |")
print("| **all chains, reading nearest to the text** | " + " | ".join(f"**{sum(x[1] for x in chains(G[n], G[n]['NEAREST']).values())}**" for n in names) + " |")
print("| all chains, best single reading of this engine | " + " | ".join(str(sum(x[1] for x in chains(G[n], G[n]['r']).values())) for n in names) + " |")
print("| chains with a recording that no reading accepts | " + " | ".join(str(sum(not x[2] for x in chains(G[n], G[n]['r']).values())) for n in names) + " |")
for what, f in [("recordings", lambda g: len(g["all_"])), ("first blocks of an epoch", lambda g: g["tot"]["first-blocks"]), ("published accounts", lambda g: g["tot"]["accounts"]), ("entries", lambda g: g["tot"]["entries"]),
                ("snapshots taken / refused", lambda g: f"{g['tot']['taken']} / {g['tot']['refused']}"), ("stops of the engine", lambda g: g["tot"]["stops"])]: print(f"| {what} | " + " | ".join(str(f(G[n])) for n in names) + " |")
def attacks(n):
    try: t = open(f"engines/{n}/attacks.txt").read().strip().split("\n")[-1]; m = re.match(r"\d+ ways, (\d+) changed recordings refused, (\d+) not", t); return f"{m[1]} / {m[2]}"
    except Exception: return "-"
print("| changed recordings refused / not refused | " + " | ".join(attacks(n) for n in names) + " |")
for n in names: print(f"\n{n}: best single reading {G[n]['r']}: {G[n]['say'](G[n]['r'])}; readings as good: {G[n]['many']}")
