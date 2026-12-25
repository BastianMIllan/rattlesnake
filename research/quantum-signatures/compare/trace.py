"""Adds up what trace.c wrote: python3 -I trace.py PROGRAM TRACE FUNCTIONS

One line for the whole program, then one for each of the FUNCTIONS functions that ran most."""

import bisect
import collections
import re
import subprocess
import sys

KINDS = {
    "L": "without vector prefix",
    "1": "AVX 128 bits",
    "2": "AVX 256 bits",
    "3": "AVX-512 128 bits",
    "4": "AVX-512 256 bits",
    "5": "AVX-512 512 bits",
}

program, trace, functions = sys.argv[1], sys.argv[2], int(sys.argv[3])
symbols = []
for line in subprocess.run(["nm", "-C", "--defined-only", program], capture_output=True, text=True).stdout.splitlines():
    parts = line.split(" ", 2)
    if len(parts) == 3 and parts[1] in "tTwWi":
        symbols.append((int(parts[0], 16), re.sub(r"::h[0-9a-f]{16}$", "", parts[2])))
symbols.sort()
starts = [at for at, _ in symbols]

total = collections.Counter()
by_function = collections.defaultdict(collections.Counter)
for line in open(trace):
    at, kind, times = line.split()
    index = bisect.bisect(starts, int(at, 16)) - 1
    name = symbols[index][1] if index >= 0 else "?"
    total[kind] += int(times)
    by_function[name][kind] += int(times)


def text(counter):
    return ", ".join(f"{counter[k]} {KINDS[k]}" for k in KINDS if counter[k])


print(f"  all: {text(total)}")
for name, counter in sorted(by_function.items(), key=lambda item: -sum(item[1].values()))[:functions]:
    print(f"    {name[:90]}: {text(counter)}")
