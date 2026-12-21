#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Run paired J3 builds or recheck an exported experiment using only the standard library."""

import argparse
import ast
import csv
import hashlib
import os
from pathlib import Path
import re
import statistics
import subprocess

C218 = "c86bb0483f0d2e5a4e792ad43fedd6c100b1a834fc82fcc58f517c0a82cae2d2"
CASES = ("alu", "branch", "mixed", "load", "store", "accounts")
ARMS = ("original", "indexed")
FIELDS = ("pair", "cpu", "position", "build", "binary_sha256", "case", "ns", "ending")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def collect(exe, check=False):
    cmd = [exe] if check else [exe, "--sample"]
    output = subprocess.run(cmd, check=True, text=True, stdout=subprocess.PIPE, timeout=240).stdout
    data = {}
    for line in output.splitlines():
        if line.startswith("sample "):
            _, case, ns, ending = line.split(" ", 3)
            require(case not in data and int(ns) > 0, "Invalid sample")
            data[case] = (int(ns), ending)
    require(tuple(data) == CASES, "Missing case or wrong benchmark version")
    if check:
        require(output.count("ends as the interpreter does") == len(CASES), "Reference check failed")
    return data


def signature(values):
    return {case: ending for case, (_, ending) in values.items()}


def check_ending(value):
    status, result, regs, pc, units, memory = ast.literal_eval(value)
    require(type(status) is int and isinstance(regs, list), "Invalid state shape")
    words = [result, pc, units, memory, *regs]
    require(status == 0 and len(regs) == 11 and result == regs[0], "Unexpected exit")
    require(all(type(x) is int and 0 <= x < 2**64 for x in words), "Malformed state")


def take_samples(args):
    executables = dict(zip(ARMS, [args.original.resolve(), args.indexed.resolve()]))
    pins = {name: digest(exe) for name, exe in executables.items()}
    require(len(set(pins.values())) == 2, "Choose two different binaries")
    cpus = args.cpus or [min(os.sched_getaffinity(0))]
    require(len(set(cpus)) == len(cpus) and set(cpus) <= os.sched_getaffinity(0), "Invalid CPU list")
    require(args.pairs > 0 and args.pairs % (2 * len(cpus)) == 0, "Balance both orders on each CPU")
    os.sched_setaffinity(0, {cpus[0]})
    reference = signature(collect(executables["original"], True))
    require(reference == signature(collect(executables["indexed"], True)), "Reference mismatch")
    print("Both builds agree with the interpreter on all six cases.", flush=True)
    with args.out.open("x", newline="", encoding="utf-8") as f:
        writer = csv.writer(f, lineterminator="\n")
        writer.writerow(FIELDS)
        for i in range(args.pairs):
            cpu = cpus[i % len(cpus)]
            os.sched_setaffinity(0, {cpu})
            order = ARMS if (i // len(cpus) + i % len(cpus)) % 2 == 0 else ARMS[::-1]
            for position, arm in enumerate(order):
                exe = executables[arm]
                require(digest(exe) == pins[arm], "Executable changed")
                values = collect(exe)
                require(signature(values) == reference, f"Result mismatch in {arm}, pair {i+1}")
                for case, (ns, ending) in values.items():
                    writer.writerow([i + 1, cpu, position, arm, pins[arm], case, ns, ending])
            f.flush()
            print(f"Checked pair {i + 1}/{args.pairs}", flush=True)


def summarize(path):
    with path.open(newline="", encoding="utf-8") as f:
        reader = csv.DictReader(f)
        require(tuple(reader.fieldnames or ()) == FIELDS, "Unexpected header")
        rows = list(reader)
    require(rows and len(rows) % 12 == 0, "Incomplete pair")
    pins, reference, seen, first, placement = {}, {}, {}, {}, {}
    for r in rows:
        require(set(r) == set(FIELDS) and None not in r.values(), "Irregular row")
        pair, cpu, pos = (int(r[x]) for x in ("pair", "cpu", "position"))
        arm, case, pin = r["build"], r["case"], r["binary_sha256"]
        require(arm in ARMS and case in CASES and pos in (0, 1), "Unknown sample")
        require(re.fullmatch("[0-9a-f]{64}", pin) is not None, "Invalid SHA-256")
        require(pins.setdefault(arm, pin) == pin, "Changed binary")
        require(cpu >= 0 and pair > 0, "Bad CPU or pair")
        require(int(r["ns"]) > 0 and cpu == placement.setdefault(pair, cpu), "Bad timing or placement")
        leader = arm if pos == 0 else next(x for x in ARMS if x != arm)
        require(first.setdefault(pair, leader) == leader, "Inconsistent order")
        check_ending(r["ending"])
        require(reference.setdefault(case, r["ending"]) == r["ending"], "Result mismatch")
        key = pair, case, arm
        require(key not in seen, "Duplicate measurement")
        seen[key] = int(r["ns"])
    require(len(set(pins.values())) == 2, "Duplicate binary")
    pairs = range(1, len(rows) // 12 + 1)
    require(set(placement) == set(pairs), "Missing pair")
    for cpu in sorted(set(placement.values())):
        order = [first[i] for i in pairs if placement[i] == cpu]
        require(order.count(ARMS[0]) * 2 == len(order), "Unbalanced order")
    print("case       original_ms  indexed_ms   paired_change  lower_time")
    for case in CASES:
        base, test = ([seen[i, case, arm] for i in pairs] for arm in ARMS)
        ratios = [100 * (new / old - 1) for new, old in zip(test, base)]
        med = statistics.median
        print(f"{case:10s} {med(base)/1e6:11.3f} {med(test)/1e6:11.3f} "
              f"{med(ratios):+13.2f}% {sum(x < 0 for x in ratios):6d}/{len(ratios)}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--original", type=Path)
    parser.add_argument("--indexed", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--pairs", type=int, default=12)
    parser.add_argument("--cpus", type=int, nargs="+")
    parser.add_argument("--verify", type=Path, help="check and summarize any paired CSV")
    parser.add_argument("--published", action="store_true", help="check the exact archived C218 data")
    opts = parser.parse_args()
    if opts.published:
        if any([opts.verify, opts.original, opts.indexed, opts.out]):
            parser.error("--published uses the bundled CSV alone")
        path = Path(__file__).resolve().parent / "results" / "c218.csv"
        require(digest(path) == C218, "Archived CSV changed")
        summarize(path)
    elif opts.verify:
        summarize(opts.verify)
    elif opts.original and opts.indexed and opts.out:
        take_samples(opts)
        summarize(opts.out)
    else:
        parser.error("provide --verify CSV or --original EXE --indexed EXE --out CSV")
