#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""snapshots.py FOLDER-OF-A-RUN : the names of all full snapshots that the nodes of a run have made. A name carries the slot and the hash of all accounts, so two nodes must give the same name for the same slot."""
import collections
import json
import re
import sys

D = sys.argv[1]
kind = {}
seen = collections.defaultdict(lambda: collections.defaultdict(set))    # slot -> hash -> nodes
for line in open(D + '/nodes'):
    k = line.split()[0]
    for l in open('%s/n%s/log' % (D, k), errors='replace'):
        m = re.search(r'Successfully created \S*/snapshot-(\d+)-(\w+)\.tar', l)
        if m:
            seen[int(m[1])][m[2]].add(k)
both = [s for s, by in seen.items() if sum(len(n) for n in by.values()) > 1]
print(json.dumps({'snapshots_of_two_or_more_nodes_for_the_same_slot': len(both), 'with_another_hash': sum(len(seen[s]) > 1 for s in both),
                  'by_node': {k: sum(any(k in n for n in seen[s].values()) for s in both) for k in sorted({k for by in seen.values() for n in by.values() for k in n})}}))
sys.exit(any(len(seen[s]) > 1 for s in both))
