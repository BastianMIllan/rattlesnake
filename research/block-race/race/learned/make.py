#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""make.py WINDOW OUTDIR [--cpu N --cpus A,B,..] : makes the two learned files from a replay of a window, see README.md next to this file

1. rattlesnake without learned files replays the window and writes down which basic blocks every run of a program went through (RS_BTRACE=1)
2. kind.bin is counted from that trace
3. a second replay, with this kind.bin, counts every place where the interpreter had to help (RS_COUNT=1)
4. split8.txt are those places where one check for several memory accesses failed although every access was allowed, at least 8 times
Both replays are checked against the chain like every other run. The trace needs about 25 MB of memory per block of the window."""
import argparse, array, collections, hashlib, json, struct, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent; sys.path.insert(0, str(HERE.parent)); sys.dont_write_bytecode = True
import race

def kinds(trace, nodes, out):
    """Per program: key u64, n u32 (basic blocks), m u32 (kinds, at most 64, the most used ones), m times (kind u32, runs u32),
    n counts u32 (runs that went through this block), n sets u64 (bit j: at least 34 % of the runs of kind j went through it)."""
    size = {}
    with open(nodes, 'rb') as f:
        while len(h := f.read(16)) == 16: key, nn, ln = struct.unpack('<QII', h); size[key] = nn; f.seek(20 * nn + ln, 1)
    t = array.array('I'); t.frombytes(Path(trace).read_bytes()); p = 0; runs = 0
    cs = collections.defaultdict(lambda: collections.defaultdict(collections.Counter)); w = collections.defaultdict(collections.Counter)
    while p < len(t): # one run of a program: number, key, number of blocks, first 8 bytes and length of the instruction data, the blocks
        seq, k0, k1, n, d0, d1, dl = t[p:p + 7]; key = k0 | k1 << 32; k = 256 if dl in (0, 0xffffffff) else d0 & 255 # kind 256 = no data
        cs[key][k].update(t[p + 7:p + 7 + n]); w[key][k] += 1; runs += 1; p += 7 + n
    with open(out, 'wb') as o:
        for key, nn in size.items():
            ks = [k for k, _ in w[key].most_common(64)]; cnt = array.array('I', bytes(4 * nn)); bits = array.array('Q', bytes(8 * nn))
            for k, c in cs[key].items():
                j = ks.index(k) if k in ks else None; r = w[key][k]
                for i, v in c.items():
                    cnt[i] += v
                    if j is not None and v >= .34 * r: bits[i] |= 1 << j
            o.write(struct.pack('<QII', key, nn, len(ks)))
            for k in ks: o.write(struct.pack('<II', k, w[key][k]))
            o.write(cnt.tobytes()); o.write(bits.tobytes())
    print('kind.bin: %d programs, %d basic blocks, %d runs' % (len(size), sum(size.values()), runs))
def split(stderr, out, least=8):
    """lines "key place" (key of the program in hex, number of the instruction), sorted"""
    c = next(json.loads(l[5:]) for l in open(stderr, errors='replace') if l.startswith('CEIL '))
    s = sorted((x[3], x[4]) for x in c['slow'] if x[0] == 1 and x[5] >= least)
    Path(out).write_text(''.join('%s %d\n' % x for x in s)); print('split8.txt: %d places' % len(s))
def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter); a.add_argument('window'); a.add_argument('out')
    a.add_argument('--cpu', type=int); a.add_argument('--cpus'); a.add_argument('--bin', default=str(race.ROOT / 'bin')); a.add_argument('--tmp', default='/dev/shm'); o = a.parse_args()
    cpus = [int(x) for x in o.cpus.split(',')] if o.cpus else [c for c in race.cores() if c][:6]; cpu = o.cpu if o.cpu is not None else cpus[len(cpus) // 2]
    out = Path(o.out).resolve(); out.mkdir(parents=True, exist_ok=True); prog, kv = race.contestants()['rattlesnake-nofiles']
    def run(what, **extra):
        d, _ = race.replay(Path(o.bin).resolve() / prog, {**kv, **extra}, o.window, cpu, cpus, o.tmp, o.bin, keep=out / 'work'); print(what, 'right' if d['match'] else 'NOT RIGHT %s' % d, flush=True)
        if not d['match']: sys.exit(1)
    run('replay with a trace:', RS_BTRACE='1'); kinds(out / 'work/rsprof.btrace', out / 'work/rsprof.nodes', out / 'kind.bin')
    run('replay with counters:', RS_COUNT='1', RS_KIND=str(out / 'kind.bin')); split(out / 'work/stderr', out / 'split8.txt')
    for n in ('kind.bin', 'split8.txt'): print(hashlib.sha256((out / n).read_bytes()).hexdigest(), n)
if __name__ == '__main__': main()
