#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# verify.sh RUN K [TOOL [VAR=VALUE ...]] : replays the whole ledger of node K with the unchanged agave-ledger-tool (or another TOOL) and compares every bank hash with the one that the node itself had
# written into its log. From the genesis on, or from the snapshot in the folder SNAPS. LEDGER=another folder than run/RUN/nK/ledger. One line of JSON per run, also in run/RUN/verify.jsonl.
HERE=$(cd "$(dirname "$0")" && pwd)
BASE=${BASE:-$HERE/work}
D=$BASE/run/$1 k=$2 tool=${3:-$BASE/bin/stock/agave-ledger-tool}; shift 2; [ $# -gt 0 ] && shift
L=${LEDGER:-$D/n$k/ledger}; T=$D/verify-$k-$$; mkdir -p $T
from=--no-snapshot; [ -n "${SNAPS:-}" ] && from="--snapshots $SNAPS --use-snapshot-archives-at-startup always"
env "$@" prlimit --core=1:1 --nofile=1048576:1048576 nice -n 8 taskset -c ${CPUS:-0-13} unshare -rn $tool --ledger $L verify $from \
  --accounts $T/accounts --max-genesis-archive-unpacked-size 1073741824 --record-slots $T/slots.json --print-bank-hash > $T/log 2>&1
r=$?
python3 - $T/slots.json $D/n$k/log "$(basename $L)" $k $r "$(basename $(dirname $(dirname $tool)))/$(basename $(dirname $tool))" <<'Y' | tee -a $D/verify.jsonl
import json, re, sys
slots = {s['slot']: s['bank_hash'] for s in json.load(open(sys.argv[1]))['bank_hash_details']}
log, made = {}, set()
for line in open(sys.argv[2], errors='replace'):
    m = re.search(r'bank frozen: (\d+) hash: (\w+)', line)
    if m: log.setdefault(int(m[1]), set()).add(m[2])
    m = re.search(r'new fork:(\d+) parent:\d+ \(leader\)', line)
    if m: made.add(int(m[1]))
both = [s for s in slots if s in log]
bad = [s for s in both if log[s] != {slots[s]}]
print(json.dumps({'node': int(sys.argv[4]), 'ledger': sys.argv[3], 'tool': sys.argv[6], 'rc': int(sys.argv[5]), 'slots_of_the_tool': len(slots), 'first': min(slots), 'last': max(slots),
                  'also_in_the_log_of_the_node': len(both), 'made_by_the_node_itself': len([s for s in both if s in made]), 'different': len(bad), 'only_in_the_tool': len(slots) - len(both),
                  'only_in_the_log': len([s for s in log if s not in slots and min(slots) < s < max(slots)])}))
for s in bad[:5]: print('DIFFERENT', s, log[s], slots[s])
Y
grep -v solana_metrics $T/log | grep -i "error\|panicked\|dead slot\|mismatch\|Exiting" | grep -v "bank snapshots directory" | cut -c1-250 | sort | uniq -c | sort -rn | head -5
find $T/accounts $T/slots.json -delete 2>/dev/null; exit $r
