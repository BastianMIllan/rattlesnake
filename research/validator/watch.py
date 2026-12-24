#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""watch.py FOLDER : asks every node of the cluster every few seconds and writes one line of JSON per round into FOLDER/watch.jsonl: slot, finalized slot, transactions, memory,
vote credits; the leader schedule of every epoch once. Runs inside the namespace of the cluster (cluster.sh in NAME python3 watch.py FOLDER), until the file FOLDER/stop is there."""
import json, os, sys, time, urllib.request
D = sys.argv[1]
PAUSE = float(sys.argv[2]) if len(sys.argv) > 2 else 5

def ask(node, method, *params):
    body = json.dumps({'jsonrpc': '2.0', 'id': 1, 'method': method, 'params': list(params)}).encode()
    q = urllib.request.Request('http://127.0.0.1:%d' % (8899 + 1000 * node), body, {'Content-Type': 'application/json'})
    try:
        return json.load(urllib.request.urlopen(q, timeout=4)).get('result')
    except (OSError, ValueError):
        return None

def memory(node):
    try:
        pid = open('%s/n%d/pid' % (D, node)).read().strip()
        s = open('/proc/%s/status' % pid).read()
        t = open('/proc/%s/stat' % pid).read().rsplit(')', 1)[1].split()
        return [int(s.split('VmRSS:')[1].split()[0]) // 1024, (int(t[11]) + int(t[12])) / 100]
    except (OSError, ValueError, IndexError):
        return None

nodes = [int(l.split()[0]) for l in open(D + '/nodes')]
known = set()
out = open(D + '/watch.jsonl', 'a')
while not os.path.exists(D + '/stop'):
    start = time.time()
    line = {'time': round(start, 1), 'nodes': {}}
    for n in nodes:
        slot = ask(n, 'getSlot', {'commitment': 'processed'})
        x = {'slot': slot, 'memory_mb_cpu_s': memory(n)}
        if slot is not None:
            x['finalized'] = ask(n, 'getSlot', {'commitment': 'finalized'})
            x['transactions'] = ask(n, 'getTransactionCount', {'commitment': 'finalized'})
            v = ask(n, 'getVoteAccounts', {'commitment': 'finalized', 'keepUnstakedDelinquents': True}) or {}
            x['votes'] = {a['nodePubkey']: [sum(c[1] - c[2] for c in a['epochCredits']), a['epochCredits'][-1:], a['rootSlot'], k == 'delinquent'] for k in v for a in v[k]}
            e = ask(n, 'getEpochInfo', {'commitment': 'finalized'}) or {}
            x['epoch'] = e.get('epoch')
            for epoch in ([] if x['epoch'] is None else [x['epoch'], x['epoch'] + 1]):
                if epoch not in known:
                    s = ask(n, 'getEpochSchedule') or {}
                    if not s:
                        continue
                    first = (2 ** epoch - 1) * 32 if s['warmup'] and epoch < s['firstNormalEpoch'] else (epoch - s['firstNormalEpoch']) * s['slotsPerEpoch'] + s['firstNormalSlot']
                    leaders = ask(n, 'getLeaderSchedule', first)
                    if leaders:
                        known.add(epoch)
                        line.setdefault('schedule', []).append({'epoch': epoch, 'first': first, 'leaders': leaders})
        line['nodes'][n] = x
    print(json.dumps(line), file=out, flush=True)
    time.sleep(max(0.1, PAUSE - (time.time() - start)))
