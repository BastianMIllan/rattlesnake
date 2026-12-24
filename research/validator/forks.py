#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""forks.py FOLDER K[,K...] TIMES [--pause=SECONDS] [--stop=FROM,TO] [--seed=N] : makes forks. Waits until node K begins a block as leader, stops the node somewhere in the middle of its slots (0 to 600 ms
later) for some seconds, and lets it go on. The others skip its slots; its late blocks arrive afterwards and hang beside the chain. One line of JSON per stop, in FOLDER/disturb.jsonl."""
import json, os, random, re, signal, sys, time
D, who, times = sys.argv[1], [int(k) for k in sys.argv[2].split(',')], int(sys.argv[3])
option = lambda n, d: next((a.split('=')[1] for a in sys.argv if a.startswith('--%s=' % n)), d)
random.seed(int(option('seed', '1')))
low, high = map(float, option('stop', '0.8,4').split(','))
made = re.compile(rb'new fork:(\d+) parent:(\d+) \(leader\)')
out = open(D + '/disturb.jsonl', 'a')
for n in range(times):
    k = random.choice(who)
    with open('%s/n%d/log' % (D, k), 'rb') as f:
        f.seek(0, 2)
        rest, begin, m = b'', time.time(), None
        while not m and time.time() - begin < 120:
            rest = rest[-200:] + f.read()
            m = made.search(rest)
            if not m:
                time.sleep(0.01)
    if not m:
        continue
    wait, pause = random.uniform(0, 0.6), random.uniform(low, high)
    time.sleep(wait)
    try:
        pid = int(open('%s/n%d/pid' % (D, k)).read())
        os.kill(pid, signal.SIGSTOP)
        time.sleep(pause)
        os.kill(pid, signal.SIGCONT)
    except (OSError, ValueError) as e:
        print('node', k, e)
        continue
    print(json.dumps({'time': round(time.time(), 1), 'what': 'stopped as leader', 'node': k, 'slot': int(m[1]), 'after_ms': round(wait * 1000), 'for_s': round(pause, 2)}), file=out, flush=True)
    time.sleep(float(option('pause', '20')) * random.uniform(0.5, 1.5))
