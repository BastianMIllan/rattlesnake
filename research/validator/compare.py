#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""compare.py FOLDER [--fang=K,K] : compares the nodes of a test cluster by what they wrote into their logs (FOLDER/nK/log) and by the leader schedules in FOLDER/watch.jsonl.

  every slot: the bank hash of every node that finished it. "different" has to be 0
  every node: blocks made as leader, how many of them became final, how many were skipped; votes; slots that it declared dead; panics
  every slot that one node declared dead and another one finished: with a leader that sends one block to all, "refused_by_one_finished_by_another" has to be 0

Ends with 1 if one hash differs, or if such a slot is there."""
import collections, json, re, sys
D = sys.argv[1]
FANG = next(({int(k) for k in a[7:].replace(' ', ',').split(',') if k} for a in sys.argv if a.startswith('--fang=')), set())
names = [l.split() for l in open(D + '/nodes')]

FROZEN = re.compile(r'bank frozen: (\d+) hash: (\w+) signature_count: (\d+)')
FINAL = re.compile(r'Finalized Block \{ slot: (\d+), block_id: (?:BlockId\()?(\w+)')
VOTE = re.compile(r': Voting ([\w-]+) for (?:Block \{ slot: )?(\d+)')
MADE = re.compile(r'new fork:(\d+) parent:(\d+)( \(leader\))?')
# the line that the replay stage of this version writes for a dead slot, and those of the ledger tool
DEAD = re.compile(r'(replay-stage-mark_dead_slot .*slot=(\d+)i|slot (\d+) failed to verify: .*|slot (\d+) failed to freeze.*|(?:M|m)arking slot (\d+) dead.*|.*[Dd]ead slot.*)')
START = re.compile(r'^== ')

frozen = collections.defaultdict(dict)      # slot -> node -> [hash of each time]
signatures = {}
final = collections.defaultdict(dict)       # slot -> block -> nodes
made = collections.defaultdict(set)         # node -> slots
children = collections.defaultdict(lambda: collections.defaultdict(set))    # node -> parent -> children
votes = collections.defaultdict(collections.Counter)
skips = collections.defaultdict(set)
dead = collections.defaultdict(list)
refused = collections.defaultdict(set)      # slot -> nodes that declared it dead
panics = collections.defaultdict(list)
starts = collections.Counter()
for k, *_ in names:
    k = int(k)
    try:
        f = open('%s/n%d/log' % (D, k), errors='replace')
    except OSError:
        continue
    for line in f:
        m = FROZEN.search(line)
        if m:
            frozen[int(m[1])].setdefault(k, []).append(m[2])
            signatures[int(m[1])] = int(m[3])
            continue
        m = VOTE.search(line)
        if m:
            votes[k][m[1]] += 1
            if m[1] == 'skip':
                skips[k].add(int(m[2]))
            continue
        m = FINAL.search(line)
        if m:
            final[int(m[1])].setdefault(m[2], set()).add(k)
            continue
        m = MADE.search(line)
        if m:
            if m[3]:
                made[k].add(int(m[1]))
            children[k][int(m[2])].add(int(m[1]))
            continue
        if START.match(line):
            starts[k] += 1
        elif 'panicked at' in line:
            panics[k].append(line.strip()[:300])
        elif 'ead' in line or 'failed to ' in line:      # DEAD on every line needs minutes
            m = DEAD.search(line)
            if m:
                dead[k].append(line.strip()[:260])
                refused[int(next((g for g in m.groups()[1:] if g), -1))].add(k)

equal = different = 0
again = 0
bad = []
common = collections.Counter()
for slot, by in sorted(frozen.items()):
    again += sum(len(h) - 1 for h in by.values())
    if len(by) < 2:
        continue
    common[len(by)] += 1
    all_hashes = {h for hs in by.values() for h in hs}
    if len(all_hashes) == 1:
        equal += 1
    else:
        different += 1
        bad.append((slot, {k: hs for k, hs in by.items()}))

# a slot that is dead here and finished there: not even an equal hash makes that good
split = [(s, sorted(by), sorted(set(frozen.get(s, {})) - by)) for s, by in sorted(refused.items()) if set(frozen.get(s, {})) - by]

# who had which slot
leader = {}
credits = {}
epoch = None                                # number of the last epoch that a node was seen in; the first one has the number 0
try:
    for line in open(D + '/watch.jsonl'):
        w = json.loads(line)
        for s in w.get('schedule', []):
            for who, slots in s['leaders'].items():
                for i in slots:
                    leader[s['first'] + i] = who
        for x in w['nodes'].values():
            if x.get('epoch') is not None:
                epoch = max(epoch or 0, x['epoch'])
            for who, v in (x.get('votes') or {}).items():
                credits[who] = max(credits.get(who, 0), v[0])
except OSError:
    pass
top = max(final, default=0)
result = {'slots_frozen_by_two_or_more': equal + different, 'by_number_of_nodes': dict(sorted(common.items())), 'equal': equal, 'different': different, 'refused_by_one_finished_by_another': len(split), 'hashed_again_after_a_restart': again,
          'final_slots': len(final), 'two_final_blocks_for_one_slot': sum(len(b) > 1 for b in final.values()), 'highest_final_slot': top, 'signatures': sum(signatures.values()),
          'last_epoch': epoch, 'nodes': {}}
frozen_by = lambda k: {s for s, by in frozen.items() if k in by}
for k, who, _ in names:
    k = int(k)
    own = [s for s, w in leader.items() if w == who and s <= top]
    ok = [s for s in own if s in final]
    others = [s for s in frozen if k in frozen[s] and leader.get(s) != who and s in final]
    result['nodes'][k] = {
        'kind': 'Fang' if k in FANG else 'Agave', 'starts': starts[k], 'slots_as_leader': len(own), 'became_final': len(ok), 'skipped': len(own) - len(ok),
        'skipped_percent': round(100 * (len(own) - len(ok)) / len(own), 2) if own else None, 'began_a_block': len(made[k]), 'replayed_blocks_of_others': len(others),
        'parents_with_two_or_more_children': sum(len(c) > 1 for c in children[k].values()), 'finished_but_never_final': len([s for s in frozen if k in frozen[s] and s not in final and s < top]),
        'votes': dict(votes[k]), 'credits': credits.get(who), 'dead': len(dead[k]), 'panics': len(panics[k])}
print(json.dumps(result, indent=1))
for slot, by in bad[:20]:
    print('DIFFERENT', slot, by)
for slot, no, yes in split[:20]:
    print('REFUSED BY', no, 'FINISHED BY', yes, 'slot', slot)
for k in dead:
    for line in dead[k][:5]:
        print('dead at node', k, line)
for k in panics:
    for line in panics[k][:5]:
        print('panic at node', k, line)
sys.exit(1 if different or split else 0)
