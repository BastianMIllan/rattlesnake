#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""who.py WINDOW ... : who still sends legacy and v0 transactions, and who v1, by fee payers. And how many old ones never set the limits that have no default in v1"""
import os, sys
from collections import Counter
from multiprocessing import Pool

import again
from again import BUDGET, at, start, transactions


def look(numbers):
    old, new, kept, units, loaded = Counter(), Counter(), 0, Counter(), Counter()
    for r in (again.rows[i] for i in numbers):
        if at("<I", r, 16)[0] & 1:
            continue
        for _, b, q, tx in transactions(r):
            if tx is None:
                new[b[q + 42 : q + 74]] += 1
                k, a = b[q + 40], b[q + 41]
                heads, budget = q + 42 + 32 * a + 4 * bin(at("<I", b, q + 4)[0]).count("1"), b.find(BUDGET, q + 42, q + 42 + 32 * a)
                kept += budget >= 0 and (budget - q - 42) // 32 in {b[heads + 4 * i] for i in range(k)}
            else:
                payer, asked = tx[4][0], {data[0] for program, _, data in tx[6] if tx[4][program] == BUDGET}
                old[payer] += 1
                units[payer] += 2 not in asked
                loaded[payer] += 4 not in asked
    return old, new, kept, units, loaded


def line(name, old, new):
    both = len(old.keys() & new.keys())
    print(name, sum(old.values()), sum(new.values()), len(old), len(new), both, len(old) + len(new) - both, sep=",")


if __name__ == "__main__":
    print("window,transactions legacy or v0,transactions v1,fee payers with legacy or v0,fee payers with v1,with both,all fee payers")
    all_old, all_new, all_kept, all_units, all_loaded = Counter(), Counter(), 0, Counter(), Counter()
    for window in sys.argv[1:]:
        old, new, many = Counter(), Counter(), os.path.getsize(window + "/slots.idx") // 384
        with Pool(None, start, (window,)) as pool:
            for o, n, k, u, l in pool.imap_unordered(look, [range(i, min(i + 64, many)) for i in range(1, many, 64)]):
                old.update(o)
                new.update(n)
                all_kept += k
                all_units.update(u)
                all_loaded.update(l)
        line(os.path.basename(os.path.normpath(window)), old, new)
        all_old.update(old)
        all_new.update(new)
    line("together", all_old, all_new)
    print("\nshare of the legacy and v0 transactions,sent by so many fee payers")
    run, all_of_them, marks = 0, sum(all_old.values()), [0.25, 0.5, 0.75, 0.9]
    for i, (_, n) in enumerate(all_old.most_common(), 1):
        run += n
        while marks and run >= marks[0] * all_of_them:
            print(f"{marks.pop(0):.0%},{i}")
    print("\nlegacy and v0 transactions that never set,transactions,fee payers with one or more")
    for name, c in (("a limit for compute units", all_units), ("a limit for loaded account data", all_loaded)):
        print(name, sum(c.values()), sum(n > 0 for n in c.values()), sep=",")
    print(f"\nv1 transactions with instructions for the compute budget,{all_kept}")
    print(f"fee payers with one legacy or v0 transaction,{sum(n == 1 for n in all_old.values())}")
