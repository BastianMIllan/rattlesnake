#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Tables from the lists that count/ makes:  who.py LIST.tsv... [--csv=FOLDER]
Counts the transactions that begin with AdvanceNonceAccount and have no recent blockhash, so that only the nonce made them valid."""
import collections, sys

BUDGET, ATA = "ComputeBudget111111111111111111111111111111", "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL"
TOKENS = {"TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb"}
MEMO = {"MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr", "Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo"}
STAKE = "Stake11111111111111111111111111111111111111"
SIMPLE = {"transfer", "system", BUDGET, ATA, STAKE} | TOKENS | MEMO
AGES = ["1 to 10 blocks", "11 to 150 blocks", "151 to 1,500 blocks", "more, written within the hour", "written before the hour"]


def age(text):
    if text == "-":
        return 4
    n = int(text)
    return 0 if n <= 10 else 1 if n <= 150 else 2 if n <= 1500 else 3


lists = [a for a in sys.argv[1:] if not a.startswith("--")]
folder = next((a[6:] for a in sys.argv[1:] if a.startswith("--csv=")), None)
new = lambda: collections.Counter()
count, failed, units, kinds, kind_failed, payers, programs, program_failed, ages, young_units, young_program = (new() for _ in range(11))
kind_payers, blocks, nonces, recent = collections.defaultdict(set), set(), set(), 0
later = by_last = other = young_by_last = 0
for name in lists:
    last = {}
    for line in open(name):
        f = line.rstrip("\n").split("\t")
        height, before = int(f[20]), last.get(f[8])
        last[f[8]] = height
        if f[10] != "-":
            recent += 1
            continue
        called = {x.split(":")[0] for x in f[18].split(",")} if f[18] else set()
        others, bad, old = called - SIMPLE, f[11] != "-", age(f[19])
        kind = "calls another program" if others else "stakes" if STAKE in called else "moves tokens" if called & TOKENS else "moves SOL" if "transfer" in called else "nothing else"
        count[name] += 1
        failed[name] += bad
        units[name] += int(f[14])
        young_units[old <= 1] += int(f[14])
        kinds[kind] += 1
        kind_failed[kind] += bad
        kind_payers[kind].add(f[7])
        payers[f[7]] += 1
        blocks.add(f[0])
        nonces.add(f[8])
        ages[kind, old] += 1
        for p in others:
            programs[p] += 1
            program_failed[p] += bad
            young_program[p] += old <= 1
        # the same age a second way: every use advances the nonce, so it is the distance to the last use of this nonce account
        if before is not None:
            later += 1
            by_last += f[19] == str(height - before)
            young_by_last += height - before <= 150
total = sum(count.values())
part = lambda n, of: f"{n} ({100 * n / of:.1f}%)"
for name in lists:
    print(f"{name}: {count[name]} needed a nonce, {failed[name]} of them failed, {units[name]} compute units")
print(f"together {total}, {sum(failed.values())} failed, in {len(blocks)} blocks, {len(nonces)} nonce accounts, {len(payers)} fee payers; {recent} more have a recent blockhash")
for k, v in kinds.most_common():
    print(f"  {k}: {part(v, total)}, {len(kind_payers[k])} fee payers, {part(kind_failed[k], v)} failed")
print(f"  fee payers that moved only SOL or tokens at least once: {len(kind_payers['moves SOL'] | kind_payers['moves tokens'])}")
order = [v for _, v in payers.most_common()]
print("  share of the largest fee payers: " + ", ".join(f"{n}: {100 * sum(order[:n]) / total:.1f}%" for n in (1, 10, 100, 1000)))
print("age of the nonce when its transaction landed")
groups = {"all": list(kinds), "calls another program": ["calls another program"], "moves SOL or tokens": ["moves SOL", "moves tokens"], "nothing else, or stakes": ["nothing else", "stakes"]}
table = {g: [sum(ages[k, a] for k in ks) for a in range(5)] for g, ks in groups.items()}
for g, row in table.items():
    print(f"  {g}: at most 150 blocks {part(row[0] + row[1], sum(row))}; " + ", ".join(f"{AGES[a]} {part(row[a], sum(row))}" for a in range(5)))
print(f"  compute units with a nonce of at most 150 blocks: {part(young_units[True], sum(young_units.values()))}")
print(f"  second way, from the last use of the same nonce account: the same age in {by_last} of {later} later uses; at most 150 blocks in {part(young_by_last, total)} of all")
if folder:
    with open(folder + "/programs.csv", "w") as f:
        f.write("program,transactions,failed,nonce_at_most_150_blocks_old\n" + "".join(f"{p},{v},{program_failed[p]},{young_program[p]}\n" for p, v in programs.most_common() if v >= 100))
    with open(folder + "/ages.csv", "w") as f:
        f.write("group," + ",".join('"' + a + '"' for a in AGES) + "\n" + "".join(f'"{g}",' + ",".join(map(str, row)) + "\n" for g, row in table.items()))
