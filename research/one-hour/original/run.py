#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""run.py ARM [KEY=VAL ...] [--option ...] : one replay with bin/ARM, prints one JSON line and appends it to log/runs.jsonl

WINDOW=DIR   folder of the blocks (default windows/hour-a/first192; a relative name is looked for in windows/)
CPUS=LIST    processors for the replay (default 0-13)           JUDGE=LIST  processors for the judge
SET=NAME     block of switches in arms/ARM.switches (default: the first one)
TIMED=1      hold the timing lock; all other jobs step aside until the clock is off (tools/quiet.py, tools/aside.py; at most 40 seconds). The row says how many
             processors worked for somebody else while the clock was on (foreign), and whether that was too much (disturbed)
TIMED=long   the same for whole hours: for up to ten minutes and alone, and the machine is recorded once per second (tools/record.py): did the contestant stay
             on its processors, was it alone there, and was the run disturbed? Before it the files of the window leave the memory
LIMIT=S      seconds after which the run is ended (untimed runs: default 110; TIMED=long: default 600, and all others stand still for so long at most).
             A timed run is ended earlier if the program stands still (record.py, STILL)
AWAKE=1      keeps the processors of the contestant awake while the clock is on (tools/awake.c)
ROOM=GB      so much memory is made free, in pages of 2 MB, before a timed run starts (default 8, TIMED=long 99: all but 3 GB)
FILES=DIR    where the program makes its account files (default: timed runs on the disk, untimed ones in memory if there is room)
LABEL=TEXT   goes into the log
MEASURE=1    this contestant is the measure of the others: if it is wrong, alt.py ends the series
Other KEY=VAL go into the environment of the program, options go to the program."""
import fcntl, hashlib, json, os, resource, shutil, subprocess, sys, threading, time
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
WINDOWS = HERE.parent.parent / 'windows'
LOCK = '/dev/shm/PROJECT-timing.lock'
ROOM = 8  # GB
sys.path.append(str(HERE.parent / 'tools'))  # memticket.py, if it does not lie beside this file


def switches(arm, name):
    """arms/ARM.switches: lines "NAME: KEY=VAL ... --option ..."; a word @OTHER takes over the words of another line"""
    f = HERE / 'arms' / (arm + '.switches')
    if not f.exists():
        return []
    sets = {}
    for l in f.read_text().splitlines():
        if l.strip() and not l.startswith('#'):
            k, v = l.split(':', 1)
            sets[k.strip()] = v.split()
    words = lambda l: [x for w in l for x in (words(sets[w[1:]]) if w.startswith('@') else [w])]
    return words(sets[name] if name else next(iter(sets.values()), []))


def timed(pid):
    """is this process another series of timed runs?"""
    try:
        words = open('/proc/%d/cmdline' % pid).read().split('\0')[:4]
    except OSError:
        return False
    return pid != os.getpid() and any(os.path.basename(w) in ('alt.py', 'duel.py', 'race.py') for w in words)


def reserve(gb):
    """memory for a run with a clock, or for a turn of several. In a time that is set aside for clocks (/dev/shm/PROJECT-clocks-only) in front of all runs without
    a clock, also of those that waited before; in a time without clocks it waits, outside of the queue"""
    import memticket
    while memticket.untimed_only() > 0:
        time.sleep(2)
    try:
        clocks = float(open('/dev/shm/PROJECT-clocks-only').read().split()[0]) > time.time()
    except (OSError, ValueError, IndexError):
        clocks = False
    pid = os.getpid()
    if not clocks:
        # only one clock is on at a time: what another series has reserved and does not use yet is there for this one, too. If it is gone when our turn comes,
        # the turn ends without a run
        if any(s == 'runs' and g >= gb - .1 and timed(p) for _, p, g, s in memticket.tickets()):
            return memticket.write('%017.6f-%d-%d' % (time.time(), pid, threading.get_ident()), pid, 0.0, 'runs')
        return memticket.wait(gb=gb)
    name = '0-%d-%d' % (pid, threading.get_ident())
    memticket.write(name, pid, gb, 'waits')
    # other series (0-...) are never loaded at the same time as this one: only one clock is on
    promised = lambda: sum(max(0.0, g - memticket.tree(p) - memticket.files(p)) for n, p, g, s in memticket.tickets() if s == 'runs' and not n.startswith('0-'))
    while memticket.meminfo() - promised() < gb + memticket.KEEP:
        time.sleep(1)
    memticket.write(name, pid, gb, 'runs')


def give_back():
    """the reservation of this process"""
    import memticket
    for ticket in os.listdir(memticket.D):
        if '-%d-' % os.getpid() in ticket:
            os.unlink(os.path.join(memticket.D, ticket))


def out_of_memory(folder):
    """every contestant shall find the blocks where the first one found them: on the disk"""
    for f in folder.rglob('*'):
        if f.is_file():
            n = os.open(f, os.O_RDONLY)
            os.posix_fadvise(n, 0, 0, os.POSIX_FADV_DONTNEED)
            os.close(n)


def run(arm, words, locked=False):
    """locked: the caller holds the timing lock already"""
    own = dict(WINDOW='hour-a/first192', CPUS='0-13', JUDGE='', SET='', TIMED='', LIMIT='', ROOM='', FILES='', LABEL='', AWAKE='', MEASURE='')
    given = dict(w.split('=', 1) for w in words if not w.startswith('--'))
    for k in list(given):
        if k in own:
            own[k] = given.pop(k)
    timed = own['TIMED']
    both = switches(arm, own['SET'])
    env = dict(PATH='/usr/bin:/bin', LC_ALL='C') | dict(w.split('=', 1) for w in both if not w.startswith('--')) | given
    options = [w for w in both if w.startswith('--')] + [w for w in words if w.startswith('--')]
    window = Path(own['WINDOW'])
    window = window if window.is_absolute() else WINDOWS / window
    import memticket
    scratch = Path(own['FILES'] or memticket.place(HERE / 'scratch', window, timed)) / ('%s-%d' % (arm, os.getpid()))
    scratch.mkdir(parents=True)
    env['TMPDIR'] = str(scratch)
    if own['JUDGE']:
        options.append('--judge-cpus=' + own['JUDGE'])
    argv = ['prlimit', '--core=1:1', '--nofile=1000000:1000000', 'taskset', '-c', own['CPUS'], str(HERE / 'bin' / arm), str(window), '--files=' + str(scratch)] + options
    out = open(scratch / 'out', 'w+')
    t0 = time.clock_gettime(4)
    load = os.getloadavg()[0]
    z = dict(program=hashlib.sha256((HERE / 'bin' / arm).read_bytes()).hexdigest())
    try:
        if timed:
            import quiet, record
            long = timed == 'long'
            if long:
                reserve(record.needed(window) / 1024 - memticket.KEEP)  # what the rules of the recorder demand
                out_of_memory(window)
                (HERE / 'log' / 'machine').mkdir(exist_ok=True)
                z['machine_file'] = 'log/machine/%s-%s-%s.json' % (arm, own['SET'], time.strftime('%d-%H%M%S'))
            watch = record.Recorder(own['CPUS'], own['JUDGE'], HERE / z['machine_file'] if long else None, long, window, str(HERE / 'tools/awake') if own['AWAKE'] else None)
            p = quiet.run(argv, float(own['LIMIT'] or quiet.MOST) if long else 40, start=watch.start, on=watch.begin, off=watch.end, gb=float(own['ROOM'] or (99 if long else ROOM)),
                          lock=None if locked else fcntl.LOCK_EX if long else fcntl.LOCK_SH, alive=watch.alive, env=env, stdout=out, stderr=subprocess.STDOUT)
            if isinstance(p, float):
                return dict(arm=arm, busy=p, right=False)
            if p.quiet.get('ended'):
                z['machine'] = watch.report(p.quiet)
                z['foreign'] = z['machine']['average']['foreign']
        else:
            p = subprocess.run(['nice', 'timeout', own['LIMIT'] or '110'] + argv, env=env, stdout=out, stderr=subprocess.STDOUT)
        out.seek(0)
        text = out.read().splitlines()
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
        if timed == 'long':
            give_back()
    one = lambda word: next((l[len(word) + 1:] for l in reversed(text) if l.startswith(word + ' ')), None)
    result = json.loads(one('RESULT') or 'null')
    # the kernel has the most memory of any process that was started here, and before a timed run one of them has made room
    most = (result or {}).get('most_memory_mb') or (None if timed else resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss // 1024)
    z.update(arm=arm, set=own['SET'], label=own['LABEL'], awake=bool(own['AWAKE']), window=window.name, timed=bool(timed), cpus=own['CPUS'], judge_cpus=own['JUDGE'], options=options,
             env={k: v for k, v in env.items() if k not in ('PATH', 'LC_ALL', 'TMPDIR')}, rc=p.returncode, right=p.returncode == 0 and one('RIGHT') is not None,
             wrong=one('WRONG') or ('did not finish' if p.returncode == -9 else None), result=result, load=load, seconds=round(time.clock_gettime(4) - t0, 1),
             most_memory_mb=most, at=time.strftime('%d %H:%M:%S'))
    rows = [l[4:] for l in text if l.startswith('ROW ')]
    if rows:
        z['rows'] = rows
    if not z['right']:
        z['text'] = [l[:1500] for l in text if not l.startswith('ROW ')][-12:]
    with open(HERE / 'log' / 'runs.jsonl', 'a') as f:
        f.write(json.dumps(z) + '\n')
    return z


if __name__ == '__main__':
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    z = run(sys.argv[1], sys.argv[2:])
    print(json.dumps(z))
    sys.exit(0 if z['right'] else 1)
