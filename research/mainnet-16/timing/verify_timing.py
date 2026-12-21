#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Offline timing audit for C212 through C216. Python 3.9+ standard library.

C = Agave JIT route in the shared harness. D = saved C171 hybrid.
F = the experiment's hybrid. Each group uses the same 16 reconstructed
slots. Run IDs 1 through 3 were observers, excluded before measuring.
Process time covers launch to exit, including harness checks. Transaction
time starts before verification and ends after commit and batch release.
Cohorts describe whole transactions. Binding, slot and transaction clocks
overlap. First and later slots do not imply cold or warm OS caches.

This checks consistency and arithmetic. The digests identify the private
artifacts. They cannot authenticate measurements or reproduce execution
without the originals. No executable or private evidence is read here.
"""

import argparse
import csv
import gzip
import hashlib
import itertools
import re
import statistics
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent
EXPERIMENTS = ("C212", "C213", "C214", "C215", "C216")
ORDER = "CFD DFC FDC CDF DCF FCD FCD DCF CDF FDC DFC CFD".split()
SLOTS = range(483398302, 483398318)
COUNTS = {"pump": 608, "leaf": 482, "other": 3620}
METRICS = ("process init prefill window bind tx pump leaf other finish "
           "first_slot later_slots").split()
SHA256 = {
    "cohorts.csv": "4946f6e60ae5882eabf8797e876b6b6b7b2d2a776877bee87e6659c9ed85a187",
    "provenance.csv": "3962fab3ce92b78f93a2d29ac2d0078e1d0483457937b237276a6c8c209104de",
    "runs.csv": "a1f012a2b2f91beeea7357748789a23ef39ad301e36f8b4d1eeca0f5dd15dea8",
    "slots.csv": "10cdf80d1ddd58abe62a17b1c50df166a55d61378255a3435c34ef4a6fd26017",
    "summary.csv": "2a45659f3445e3f52a2e13b627e38211f7e473d590c056b76ac3d154dc33867c",
    "transactions.csv.gz": "96e6bdde45da28f658b59dd61ac132ddb7b25e36885e2e3ede46573d1f7262cf",
}


def check(ok, message):
    if not ok:
        raise ValueError(message)


def read(name, count):
    with (ROOT / name).open(encoding="ascii", newline="") as f:
        rows = list(csv.DictReader(f))
    check(len(rows) == count, name + " row count")
    return rows


def integrity():
    for name, digest in SHA256.items():
        data = (ROOT / name).read_bytes()
        if name.endswith(".csv"):
            data = data.replace(b"\r\n", b"\n")
        check(hashlib.sha256(data).hexdigest() == digest, name + " has changed")
    pins = read("provenance.csv", 5)
    check([p["experiment"] for p in pins] == list(EXPERIMENTS), "campaign set")
    for key in list(pins[0])[1:]:
        values = {p[key] for p in pins}
        check(all(re.fullmatch("[0-9a-f]{64}", h) for h in values), key)
        common = key.startswith(("host_", "observer_", "common_", "saved_"))
        check(len(values) == (1 if common else 5), "pin count for " + key)
    for start in (0, 1):
        expected = set(map("".join, itertools.permutations("CDF")))
        check(set(ORDER[start::2]) == expected, "unbalanced schedule")


def workload():
    by_slot = {slot: [] for slot in SLOTS}
    for row in read("cohorts.csv", 4710):
        group = by_slot[int(row["slot"])]
        check(int(row["index"]) == len(group), "slot order")
        check(row["failed"] in ("0", "1"), "failure indicator")
        group.append((row["cohort"], int(row["failed"])))
    check(Counter(c for g in by_slot.values() for c, _ in g) == COUNTS, "cohorts")
    check(sum(f for g in by_slot.values() for _, f in g) == 1491, "failures")
    return by_slot


def audit_run(row, slots, transactions, labels, reference):
    tag, run, arm = row["experiment"], int(row["run"]), row["arm"]
    where = f"{tag} run {run} ({arm})"
    trace = hashlib.sha256(b"slot,index,tx_ns,pump_calls,child_requests\n")
    prefix = f"{tag},{run},".encode("ascii")
    total = Counter()
    durations = []
    pump_calls = requests = 0
    for slot, group in labels.items():
        s = next(slots)
        key = (tag, run, int(row["pair"]), arm, slot)
        check((s["experiment"], int(s["run"]), int(s["pair"]), s["arm"],
               int(s["slot"])) == key, where + " slot order")
        identity = (s["bank_hash"], s["block_id"])
        check(reference.setdefault(slot, identity) == identity, where + " hashes")
        check(int(s["txns"]) == len(group) and
              int(s["failures"]) == sum(f for _, f in group), where + " counts")
        sums = Counter()
        for index, (cohort, _) in enumerate(group):
            line = next(transactions)
            check(line.startswith(prefix), where + " transaction order")
            body = line[len(prefix):]
            trace.update(body)
            number, position, ns, calls, children = map(int, body.split(b","))
            check(number == slot and position == index and ns > 0, where + " index")
            pump_calls += calls
            requests += children
            counts = (calls, children)
            if arm == "C":
                check(counts == (0, 0), where + " unexpected worker")
            else:
                check((calls > 0) == (cohort == "pump"), where + " PumpSwap cohort")
                check(reference.setdefault((slot, index), counts) == counts,
                      where + " worker counts")
            sums[cohort] += ns
        for metric in COUNTS:
            check(sums[metric] == int(s[metric + "_ns"]), where + " slot " + metric)
        durations.append(int(s["slot_ns"]))
        check(sum(sums.values()) == int(s["tx_ns"]) <= durations[-1], where + " slot")
        total.update(sums)
    check((pump_calls, requests) == ((0, 0) if arm == "C" else (1188, 3063)),
          where + " routed workload")
    check(trace.hexdigest() == row["times_sha256"], where + " raw timing hash")
    times = {k: int(row[k + "_ns"]) for k in METRICS}
    check(all(n > 0 for n in times.values()), where + " nonpositive timing")
    check(all(times[k] == total[k] for k in COUNTS), where + " totals")
    check(times["tx"] == sum(total.values()), where + " transaction total")
    check(durations[0] == times["first_slot"] and
          sum(durations[1:]) == times["later_slots"], where + " slot totals")
    check(times["tx"] + times["bind"] <= sum(durations) and
          sum(durations) + times["finish"] <= times["window"] and
          times["init"] + times["prefill"] + times["window"] <= times["process"],
          where + " inconsistent clock intervals")
    return times


def distribution(x):
    return [min(x), statistics.median(x), max(x), statistics.mean(x)]


def comparisons(tag, runs, summary, verbose):
    for pair in ("FC", "DC", "FD"):
        test, control = pair
        scopes = {"all": [], "cpu18": [], "cpu24": [], "earlier": [],
                  "later": [], "first_triple": [], "following": []}
        for number, order in enumerate(ORDER, 1):
            values = runs[number, test], runs[number, control]
            for name in ("all", "cpu18" if number % 2 else "cpu24",
                         "earlier" if order.index(test) < order.index(control) else "later",
                         "first_triple" if number == 1 else "following"):
                scopes[name].append(values)
        for scope, records in scopes.items():
            for metric in METRICS:
                key = tag, pair, scope, metric
                r = summary.pop(key)
                diffs = [(x[metric] - y[metric]) / 1e6 for x, y in records]
                pct = [(x[metric] / y[metric] - 1) * 100 for x, y in records]
                wins = sum(v < 0 for v in diffs)
                check((int(r["n"]), int(r["faster"])) == (len(records), wins), key)
                for unit, values in (("ms", diffs), ("pct", pct)):
                    for kind, value in zip(("min", "median", "max", "mean"), distribution(values)):
                        check(abs(float(r[kind + "_" + unit]) - value) <= 0.00000501, key)
                if metric == "process" and (verbose or scope == "all"):
                    print(f"{tag} {test}/{control} {scope:12} {statistics.median(diffs):+10.3f} ms "
                          f"{statistics.median(pct):+9.4f}%  {wins:2}/{len(records)} lower")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--splits", action="store_true", help="show CPU and order details")
    args = parser.parse_args()
    integrity()
    labels = workload()
    reference = {}
    summary = {(r["experiment"], r["pair"], r["scope"], r["metric"]): r
               for r in read("summary.csv", 1260)}
    slots = iter(read("slots.csv", 2880))
    rows = iter(read("runs.csv", 180))
    results = {}
    with gzip.open(ROOT / "transactions.csv.gz", "rb") as tx:
        check(next(tx) == b"experiment,run,slot,index,tx_ns,pump_calls,child_requests\n",
              "transaction header")
        for tag in EXPERIMENTS:
            runs = results[tag] = {}
            for number, order in enumerate(ORDER, 1):
                cpu = 18 if number % 2 else 24
                for i, arm in enumerate(order, 1):
                    r = next(rows)
                    actual = (r["experiment"], int(r["pair"]), r["order"], int(r["cpu"]),
                              r["arm"], int(r["run"]))
                    check(actual == (tag, number, order, cpu, arm, number * 3 + i), "schedule")
                    runs[number, arm] = audit_run(r, slots, tx, labels, reference)
        check(not tx.read(1), "extra transaction data")
    print("Paired process medians. Negative means the first arm took less time.")
    for tag, runs in results.items():
        comparisons(tag, runs, summary, args.splits)
    check(not summary, "extra summary records")
    print("OK. 60 timed triples, 180 launches, 2,880 slot times, "
          "847,800 transaction times and 1,260 distributions checked.")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, StopIteration, OSError) as error:
        raise SystemExit(f"Timing audit failed: {error!r}")
