#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""blocks.py A B [FIRST LAST] : asks two nodes of a test cluster (RPC addresses) that keep the history of transactions for the same finalized blocks, and compares all that they say about every transaction:
error, fee, balances before and after, balances of tokens, calls between programs, log, computing units, returned data. The nodes need --enable-rpc-transaction-history --enable-extended-tx-metadata-storage."""
import collections, json, sys, urllib.request
def ask(node, method, *params):
    body = json.dumps({'jsonrpc': '2.0', 'id': 1, 'method': method, 'params': params}).encode()
    with urllib.request.urlopen(urllib.request.Request('http://' + node, body, {'Content-Type': 'application/json'}), timeout=60) as r: return json.load(r)
a, b = sys.argv[1:3]
low, high = (int(sys.argv[3]), int(sys.argv[4])) if len(sys.argv) > 4 else (1, min(ask(n, 'getSlot', {'commitment': 'finalized'})['result'] for n in (a, b)))
count, kinds, shown = collections.Counter(), collections.Counter(), 0
options = {'encoding': 'base64', 'transactionDetails': 'full', 'rewards': True, 'commitment': 'finalized', 'maxSupportedTransactionVersion': 1}
for slot in range(low, high + 1):
    x, y = ask(a, 'getBlock', slot, options), ask(b, 'getBlock', slot, options)
    if not x.get('result') or not y.get('result'):
        count['blocks that both do not have' if not x.get('result') and not y.get('result') else 'blocks that only one has'] += 1
        kinds[(x.get('error') or y.get('error') or {}).get('message', '?')[:60]] += 1
        continue
    x, y = x['result'], y['result']; count['blocks'] += 1
    p, q = x.pop('transactions'), y.pop('transactions')
    if x['rewards'] != y['rewards'] and sorted(map(json.dumps, x['rewards'])) == sorted(map(json.dumps, y['rewards'])):
        count['blocks with the same rewards in another order'] += 1; x['rewards'] = y['rewards']   # the order comes from a hash table that is another one in every process, see Bank::maybe_burn_vat_from_staked_accounts
    if x != y or len(p) != len(q):
        count['blocks different'] += 1
        if shown < 10: shown += 1; print('DIFFERENT block', slot, [k for k in x if x[k] != y.get(k)], len(p), len(q))
    for s, t in zip(p, q):
        count['transactions'] += 1; count['of these failed'] += s['meta']['err'] is not None
        count['lines of the logs'] += len(s['meta'].get('logMessages') or []); count['calls between programs'] += sum(len(i['instructions']) for i in s['meta'].get('innerInstructions') or [])
        if s != t:
            count['transactions different'] += 1; keys = [k for k in s['meta'] if s['meta'][k] != t['meta'].get(k)]; kinds.update('field ' + k for k in keys)
            if shown < 10: shown += 1; print('DIFFERENT transaction in', slot, keys, *[(s['meta'][k], t['meta'].get(k)) for k in keys[:1]])
print(json.dumps({'first': low, 'last': high, **count, 'blocks different': count['blocks different'], 'transactions different': count['transactions different'], 'other': dict(kinds)}))
sys.exit(1 if count['blocks different'] or count['transactions different'] or not count['blocks'] else 0)
