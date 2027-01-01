#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# summary.py DIR [READING] : sums up DIR/verdict. Which readings accept every recording; if none does, or for the reading nearest to the text, what was refused and why.
import sys, os, re, collections
D = sys.argv[1]
import subprocess
CHOICES = [l.split() for l in subprocess.run(["out/judge", "choices"], capture_output=True, text=True, check=True).stdout.strip().split("\n")]
names = [c[0] for c in CHOICES]; NEAREST = sum(1 << i for i, c in enumerate(CHOICES) if c[1] == "true")
def group(f, n):
    k = n.split(":")[0].split(",")[0]
    if f[0] == "s": return "stakes: " + ("loading" if re.match("save and load|damaged", n) else "what it needs" if re.match("another offset|without Alpenglow", n) else "first blocks")
    if int(f[1:4]) > 112: return "open13, the new ones (113 and on)"
    return "open13: " + ("loading" if n.startswith("snapshot") or n.endswith("in a snapshot") else "what it needs" if k == "needs" else "commissions and fees" if k.startswith(("commission", "block fees")) else "accounts there before" if k == "before" else "genesis, activation, rent, inflation, set, data, gap, forks")
class V: pass
all_ = []
for f in sorted(os.listdir(D + "/verdict")):
    v = V(); v.f = f; t = open(f"{D}/verdict/{f}").read().split("\n"); v.name = "?"; v.count = collections.Counter(); v.rel = []; v.ok = None; v.near = []; v.few = []
    for l in t:
        if l.startswith("name "): v.name = l[5:]
        elif l.startswith("count "): v.count.update({k: int(x) for k, x in (p.split("=") for p in l[6:].split())})
        elif l.startswith("relevant"): v.rel = [int(x) for x in l.split()[1:]]
        elif l.startswith("accepted"): v.ok = {int(x) for x in l.split()[1:]}
        elif l.startswith("nearest "): v.near.append(l[8:])
        elif l.startswith("fewest "): v.few.append(l[7:])
        elif l.startswith("no comparison"): v.count["another chain"] += 1
    if v.ok is None or "NO VERDICT" in t: v.ok = None; v.near = ["NO VERDICT: " + " ".join(t)[-300:]]
    v.mask = sum(1 << i for i in v.rel); v.main = " [" not in v.name; all_.append(v)
def accepts(v, r): return v.ok is not None and ((r & v.mask) | (NEAREST & ~v.mask)) in v.ok
tot = collections.Counter()
for v in all_: tot.update(v.count)
print(f"{D}: {len(all_)} recordings ({sum(v.main for v in all_)} of the chains themselves, {sum(not v.main for v in all_)} of chains to compare with and second forks): " + ", ".join(f"{tot[k]} {k}" for k in ["first-blocks","accounts","entries","steps","stops","by-hand","transfers","taken","refused","unsaved","broken","compared","loads-compared"]))
if tot["broken"]: print("NOT JUDGED, as the test program or the recorder failed between saving and loading, so that nothing was loaded: " + ", ".join(f"{v.f} ({v.name})" for v in all_ if v.count["broken"]))
# every chain that the test programs list has to have a recording of its own
def listed(p): f = f"{D}/print/{p}.list"; return [f"{p}{i+1:03d} {n}" for i, n in enumerate(open(f).read().strip().split("\n"))] if os.path.exists(f) else []
gone = [x for x in listed("s") + listed("o") if not any(v.main and v.f.startswith(x[:4]) for v in all_)]
if gone: print(f"CHAINS WITHOUT A RECORDING OF THEIR OWN ({len(gone)}): " + "; ".join(gone))
if tot["another chain"]: print("WITHOUT A COMPARISON, as the engine without the feature made another chain there: " + ", ".join(v.f for v in all_ if v.count["another chain"]))
if any(v.ok is None for v in all_): print("WITHOUT A VERDICT: " + ", ".join(v.f for v in all_ if v.ok is None))
def table(r):
    g = collections.OrderedDict()
    for v in all_:
        if v.main: c = g.setdefault(group(v.f, v.name), {}); k = v.f.split("-")[0]; c[k] = c.get(k, True) and accepts(v, r)
    other = [v for v in all_ if not v.main]
    return [f"  {k}: {sum(c.values())} of {len(c)} chains accepted" for k, c in g.items()] + [f"  recordings of chains to compare with, and of second forks: {sum(accepts(v, r) for v in other)} of {len(other)} accepted"]
def say(r): return ", ".join(f"{names[i]}={'true' if r >> i & 1 else 'false'}" for i in range(len(names)) if (r ^ NEAREST) >> i & 1) or "the one nearest to the text"
def why(v, r):
    l = v.near if r == NEAREST or not v.few else v.few
    return " || ".join(l[:3]) if l else "accepted in other readings only: " + "; ".join(sorted({say(x) for x in v.ok})[:4])
print("IN THE READING NEAREST TO THE TEXT:"); print("\n".join(table(NEAREST)))
for v in all_:
    if not accepts(v, NEAREST): print(f"  refused {v.f} {v.name}: {why(v, NEAREST)[:420]}   {'(no reading accepts it)' if not v.ok else ''}")
# the readings that accept the most; choices that no recording cares about are left as they are
care = sorted({i for v in all_ for i in v.rel}); kinds = collections.Counter((v.mask, frozenset(v.ok or ())) for v in all_ if v.mask); base = sum(accepts(v, NEAREST) for v in all_ if not v.mask)
def most(fix, near):
    """The most recordings that a reading with these choices accepts, and the number of such readings; exact, one choice after the other is summed out.
    With `near`, among them the ones nearest to the text."""
    K = 1 << 12 if near else 1
    def table(vs, f): return (vs, {m: f(m) for m in range(1 << len(vs)) if all(i not in fix or (m >> j & 1) == fix[i] for j, i in enumerate(vs))})
    T = []
    for (mask, ok), n in kinds.items():
        vs = tuple(i for i in care if mask >> i & 1)
        T.append(table(vs, lambda m: (K * n if sum(1 << i for j, i in enumerate(vs) if m >> j & 1) | (NEAREST & ~mask) in ok else 0, 1)))
    for i in care: T.append(table((i,), lambda m: (-1 if near and m != NEAREST >> i & 1 else 0, 1)))
    left = set(care)
    while left:
        x = min(left, key=lambda i: len({v for vs, _ in T if i in vs for v in vs})); left.discard(x)
        mine = [t for t in T if x in t[0]]; T = [t for t in T if x not in t[0]]; vs = tuple(sorted({v for a, _ in mine for v in a} - {x})); new = {}
        for m in range(1 << len(vs)):
            val = {v: m >> j & 1 for j, v in enumerate(vs)}; best = None
            for b in (0, 1):
                val[x] = b; s, c = 0, 1
                for a, d in mine:
                    e = d.get(sum(val[v] << j for j, v in enumerate(a)))
                    if e is None: break
                    s += e[0]; c *= e[1]
                else: best = (s, c) if best is None or s > best[0] else (s, best[1] + c) if s == best[0] else best
            if best: new[m] = best
        T.append((vs, new))
    s, c = 0, 1
    for _, d in T:
        if 0 not in d: return (-10 ** 9, 0)
        s += d[0][0]; c *= d[0][1]
    return s, c
best, many = most({}, False); best += base
free = [i for i in care if all(most({i: b}, False)[0] + base == best for b in (0, 1))]; fixed = [i for i in care if i not in free]
goal = most({}, True)[0]; fix = {}
for i in care:
    b = NEAREST >> i & 1; fix[i] = b if most({**fix, i: b}, True)[0] == goal else 1 - b
r = NEAREST
for i, b in fix.items(): r = r & ~(1 << i) | b << i
assert sum(accepts(v, r) for v in all_) == best
print(f"CHOICES THAT MATTER IN THESE RECORDINGS: {', '.join(names[i] for i in care)}")
print(f"THE MOST THAT ONE READING ACCEPTS: {best} of {len(all_)}, in {many} readings of {1 << len(care)}")
print("  these choices are the same in all of them: " + ", ".join(f"{names[i]}={'true' if r >> i & 1 else 'false'}{'' if (r ^ NEAREST) >> i & 1 == 0 else ' (not the nearest)'}" for i in fixed))
if free: print("  either way: " + ", ".join(names[i] for i in free) + ("" if many == 1 << len(free) else "  (but not every combination)"))
print(f"  the nearest of them: {r}: {say(r)}"); print("\n".join(table(r)))
for v in all_:
    if not accepts(v, r): print(f"  refused {v.f} {v.name}: {why(v, r)[:420]}   {'(no reading accepts it)' if not v.ok else ''}")
