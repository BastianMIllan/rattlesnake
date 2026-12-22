#!/usr/bin/env python3
"""gwin.py ROUNDS TAG window=DIR [at=3] [cpus=18] NAME=ARM[+KEY=VAL..] or NAME=BINARY:KEY=VAL.. : alternating timed rounds of the race.
Every run loads next to other work (at runs side by side). When it stands at its gate, every other process of this project is stopped (freeze.py),
the gate opens, and the others go on when the last block of the run is finished. One line per run in log/alt-TAG.jsonl; table with stats.py TAG [BASE].
ARM is a name from arms.txt (NAME BINARY KEY=VAL ...), BINARY a path or a name in /dev/shm/PROJECT-race/bin."""
import sys, subprocess, json, os, threading, queue, time
from pathlib import Path
S = Path(__file__).resolve().parent; W = Path('/dev/shm/PROJECT-' + S.name); sys.path.insert(0, str(S.parent / 'tools'))
import freeze; freeze.HOLD = 60
ALONE = os.environ.get('RS_EXCLUSIVE') == '1' # the caller holds the timing lock: nothing else of the project is built or timed
R = int(sys.argv[1]); tag = sys.argv[2]; rest = sys.argv[3:]
opt = dict(x.split('=', 1) for x in rest if x.startswith(('at=', 'cpus=', 'window='))); rest = [x for x in rest if not x.startswith(('at=', 'cpus=', 'window='))]
at = int(opt.get('at', 3)); cpus = opt.get('cpus', '18').split(','); win = opt['window']
arms = {l.split()[0]: l.split()[1:] for l in open(S / 'arms.txt') if l.strip() and l[0] != '#'}
def spec(s):
    n, v = s.split('=', 1) if '=' in s.split('+')[0].split(':')[0] else (s.split('+')[0], s)
    h, *more = v.split('+'); q = list(arms[h]) if h in arms else h.split(':')
    return n, q + more
specs = [spec(s) for s in rest]; (S / 'log').mkdir(exist_ok=True); path = S / 'log' / ('alt-%s.jsonl' % tag)
done = 1 + max([json.loads(l)['round'] for l in open(path)] + [-1]) if path.exists() else 0
log = open(path, 'a'); lk = threading.Lock(); q = queue.Queue()
for r in range(done, done + R):
    k = r // 2 % len(specs); o = specs[k:] + specs[:k]
    for x in (o[::-1] if r % 2 else o): q.put((r,) + x)
def one(i, cpu, r, name, p):
    b = p[0] if '/' in p[0] else str(W / 'bin' / p[0]); g = '%s/gate-%d-%d' % (W, os.getpid(), i)
    for f in (g, g + '.ready', g + '.done'):
        if os.path.exists(f): os.unlink(f)
    os.mkfifo(g); info = {}
    c = subprocess.Popen(([] if ALONE else [str(S.parent / 'tools/join.py')]) + ['timeout', '300', 'python3', '-B', str(S / 'run.py'), b, 'alt_%s_%d' % (name, i), cpu, 'WINDOW=' + win, 'GATE=' + g] + p[1:], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    while c.poll() is None and not os.path.exists(g + '.ready'): time.sleep(.05)
    if c.poll() is None:
        z = freeze.Freeze(c.pid); z.on()
        try:
            load = os.getloadavg()[0]
            while c.poll() is None:
                try: os.close(os.open(g, os.O_WRONLY | os.O_NONBLOCK)); break
                except OSError: time.sleep(.005)
            while c.poll() is None and not os.path.exists(g + '.done'): time.sleep(.005)
        finally: z.off()
        info = z.info
    out, err = c.communicate()
    for f in (g, g + '.ready', g + '.done'):
        if os.path.exists(f): os.unlink(f)
    try: z = json.loads(out.strip().splitlines()[-1])
    except Exception: print(r, name, 'NO RESULT', (out + err)[-500:], flush=True); return
    c = z.get('ceil', {})
    d = dict(round=r, spec=name, match=z['match'], window=z['window'], tx=z.get('tx_ms'), nosig=z.get('txnosig_ms'), vm=z.get('vm_ms'), prefill=z.get('prefill_ms'), whole=z.get('window_ms'), slots=z.get('slots'), audited=z.get('audited'),
             faults=z.get('faults'), kernel=z.get('kernel_ms'), load=z.get('load'), foreign=z.get('foreign'), ghz=z.get('ghz'), rate=z.get('instant_rate'), rss=z.get('rss_mb'), proc=z.get('process_ms'), clock_faults=z.get('clock_faults'),
             clock_kernel=z.get('clock_kernel_ms'), clock_off=z.get('clock_off_ms'), clock_others=z.get('clock_others_ms'), cpu=cpu, cs=c.get('sizes'), runs=c.get('runs'), judge=z.get('judge'), arg=p, err=z.get('err'), gate=info)
    with lk:
        log.write(json.dumps(d) + '\n'); log.flush()
        print('%2d %-8s match %s tx %7.1f nosig %7.1f vm %7.1f prefill %5.0f | stopped %s held %s ms' % (r, name, d['match'], d['tx'] or 0, d['nosig'] or 0, d['vm'] or 0, d['prefill'] or 0, info.get('frozen'), info.get('held_ms')), '' if d['match'] else (z.get('err'), z.get('bad'), z.get('differ')), flush=True)
def work(i):
    time.sleep(3 * i)
    while True:
        try: x = q.get_nowait()
        except queue.Empty: return
        one(i, cpus[i % len(cpus)], *x)
t = [threading.Thread(target=work, args=(i,)) for i in range(at)]
[x.start() for x in t]; [x.join() for x in t]
