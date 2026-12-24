#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""race.py WINDOW [CONTESTANT ...] [--option ...] [KEY=VALUE ...] : replays a window with every contestant in turn, one process per run

  replay/race.py windows/484398596                      5 rounds with agave and fang; one line per run goes to results/mine.jsonl
  replay/race.py windows/484398596 --rounds=1 fang      one run
  replay/race.py windows/484398596 --slots=64           only the first 64 slots, to try it
  replay/race.py windows/484398596 --slots=8 --rounds=1 --plant=fee:484398600:7 agave      a planted error (more of them: errors.py)

  --rounds=N     in a round every contestant runs once; the order moves on by one every two rounds and is reversed in every second round
  --cpus=LIST    the processors for everything that is on the clock, for example 0-15, as in the race (default: 16, the threads of the first eight cores that Linux names)
  --judge=LIST   the processors for the threads that compare receipts with the chain (default: two behind these)
  --limit=N      seconds after which a run is ended (default 3600). Such a run is not right
  --out=FILE     default results/mine.jsonl; new rounds are added to it        --tmp=DIR  for the account files that a replay writes (default work/files)
  --json         print the whole line of every run
  BIN=DIR        a variable, not an argument: where the programs are, as in setup.sh (default bin)
  CONTESTANTS=FILE   a variable, too: another list than contestants.txt, for example with the processors of your machine

contestants.txt names the contestants, their programs and their settings. Other options go to the program and KEY=VALUE into its environment, behind these
settings; bin/agave without arguments prints the options.

Every run is compared as a whole with the chain: the bank hash of every block and every receipt. A run is right only if nothing differs, nothing is missing and
the program ended well. A run that is not right is written down like the others, and its contestant gets no figures in the table.
Before each run the files of the window leave the memory, so that everybody reads the blocks from the disk.
No other program is stopped here: close what you can. How much the rest of the machine worked meanwhile stands in every line ("foreign", in processors),
and how often memory had to be made free first ("stalls": thousands of them mean a full machine, and the times are worth little).
Table: results/table.py results/mine.jsonl"""
import hashlib, json, os, resource, shutil, subprocess, sys, threading, time
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
BIN = Path(os.environ.get('BIN') or ROOT / 'bin').resolve()
OWN = dict(rounds='5', cpus='', judge='', limit='3600', out=str(ROOT / 'results/mine.jsonl'), tmp=str(ROOT / 'work/files'), json='')


def contestants():
    """contestants.txt: name, program, and then the settings: --options for the program and variables. {bin} is the folder of the programs"""
    r = {}
    for l in Path(os.environ.get('CONTESTANTS') or HERE / 'contestants.txt').read_text().splitlines():
        if l.strip() and not l.startswith('#'):
            name, program, *words = l.split()
            r[name] = (BIN / program, [w.replace('{bin}', str(BIN)) for w in words])
    return r


def cores():
    """the processors of this machine, core by core: [[0, 1], [2, 3], ...]"""
    r = {}
    for c in sorted(os.sched_getaffinity(0)):
        try:
            k = Path('/sys/devices/system/cpu/cpu%d/topology/thread_siblings_list' % c).read_text().strip()
        except OSError:
            k = str(c)
        r.setdefault(k, []).append(c)
    return sorted(r.values())


def numbers(text):
    """0-3,8 -> [0, 1, 2, 3, 8]"""
    r = []
    for p in text.split(','):
        a, _, b = p.partition('-')
        r += range(int(a), int(b or a) + 1)
    return r


def busy():
    """seconds that all processors have worked since the start of Linux"""
    v = [int(x) for x in open('/proc/stat').readline().split()[1:9]]
    return (v[0] + v[1] + v[2] + v[5] + v[6] + v[7]) / os.sysconf('SC_CLK_TCK')


def stalls():
    """how often somebody who wanted memory had to make it free first, or had to bring 2 MB together, since the start of Linux. On a full machine a replay does that on its clock"""
    v = dict(l.split() for l in open('/proc/vmstat'))
    return sum(int(n) for k, n in v.items() if k == 'compact_stall' or k.startswith('allocstall_'))


def sha(p, known={}):
    if p not in known:
        known[p] = hashlib.sha256(p.read_bytes()).hexdigest()
    return known[p]


def forget(window):
    """the files of the window leave the memory of Linux: otherwise only the first run would read the blocks from the disk"""
    for p in window.iterdir():
        if p.is_file():
            f = os.open(p, os.O_RDONLY)
            os.posix_fadvise(f, 0, 0, os.POSIX_FADV_DONTNEED)
            os.close(f)


def replay(window, name, program, words, cpus, judge, tmp, limit):
    """one run; returns its line for the result file"""
    options = [w for w in words if w.startswith('--')]
    env = dict(w.split('=', 1) for w in words if not w.startswith('--'))
    files = Path(tmp) / ('%s-%d' % (name, os.getpid()))
    files.mkdir(parents=True)
    argv = [str(program), str(window), '--files=%s' % files, '--judge-cpus=' + ','.join(map(str, judge))] + options

    def before():
        os.sched_setaffinity(0, cpus)  # the judge moves its own threads away
        resource.setrlimit(resource.RLIMIT_CORE, (1, 1))
        most = resource.getrlimit(resource.RLIMIT_NOFILE)[1]
        resource.setrlimit(resource.RLIMIT_NOFILE, (most, most))  # Agave keeps many account files open

    forget(window)
    late = []
    load, b, m, t = os.getloadavg()[0], busy(), stalls(), time.clock_gettime(time.CLOCK_MONOTONIC_RAW)
    try:
        with open(files / 'out', 'w+') as out:
            p = subprocess.Popen(argv, env=dict(PATH='/usr/bin:/bin', LC_ALL='C', TMPDIR=str(files), **env), stdout=out, stderr=subprocess.STDOUT, preexec_fn=before)
            timer = threading.Timer(limit, lambda: (late.append(1), p.send_signal(9)))
            timer.start()
            _, status, used = os.wait4(p.pid, 0)
            timer.cancel()
            rc = p.returncode = os.waitstatus_to_exitcode(status)
            seconds = time.clock_gettime(time.CLOCK_MONOTONIC_RAW) - t
            foreign = (busy() - b - used.ru_utime - used.ru_stime) / seconds
            out.seek(0)
            text = out.read().splitlines()
    finally:
        shutil.rmtree(files, ignore_errors=True)
    one = lambda word: next((l[len(word) + 1:] for l in reversed(text) if l.startswith(word + ' ')), None)
    result = one('RESULT')
    z = dict(name=name, window=window.name, program=sha(program), cpus=cpus, judge_cpus=judge, options=options, env=env, rc=rc, right=rc == 0 and one('RIGHT') is not None,
             wrong='not done after %d seconds' % limit if late else one('WRONG'), result=json.loads(result) if result else None, load=round(load, 2), foreign=round(foreign, 2), stalls=stalls() - m, seconds=round(seconds, 1),
             most_memory_mb=used.ru_maxrss // 1024)
    rows = [l[4:] for l in text if l.startswith('ROW ')]
    if rows:
        z['rows'] = rows
    if not z['right']:
        z['text'] = [l[:1500] for l in text if not l.startswith('ROW ')][-12:]
    return z


def order(names, r):
    k = r // 2 % len(names)
    o = names[k:] + names[:k]
    return o[::-1] if r % 2 else o


def look(cpus, judge, tmp):
    """says what is unusual about this machine; nothing here stops a run"""
    flags = set(next(l for l in open('/proc/cpuinfo') if l.startswith('flags')).split())
    lack = {'avx512f', 'avx512vl', 'avx512dq', 'avx512bw', 'avx512ifma', 'avx2', 'bmi2', 'sha_ni'} - flags
    if lack:
        print('NOTE: this processor lacks', *sorted(lack), '- fang then takes slower ways')
    if set(cpus) & set(judge):
        print('NOTE: the judge has no processors of its own here, so its work is on the clock too')
    pages = Path('/sys/kernel/mm/transparent_hugepage/enabled')
    if pages.exists() and '[never]' in pages.read_text():
        print('NOTE: transparent huge pages are off (never)')
    free = next(int(l.split()[1]) for l in open('/proc/meminfo') if l.startswith('MemAvailable')) >> 20
    if free < 16:
        print('NOTE: only %d GB of memory are free; an hour needs about 10 GB and room for the files of the window' % free)
    if shutil.disk_usage(tmp).free < 20 << 30:
        print('NOTE: less than 20 GB are free in', tmp)


def elsewhere(words, cpus):
    """settings that put threads on processors that are not on the clock here: [(setting, [processors])]"""
    env = dict(w.split('=', 1) for w in words if not w.startswith('--'))
    named = {k: numbers(','.join(p for p in v.replace('/', ',').split(',') if p)) for k, v in env.items() if k.endswith('_CPUS') and v}
    return [('%s=%s' % (k, env[k]), sorted(set(v) - set(cpus))) for k, v in named.items() if set(v) - set(cpus)]


def main():
    own, names, extra, window = dict(OWN), [], [], None
    known = contestants()
    for a in sys.argv[1:]:
        k, _, v = a[2:].partition('=')
        if a.startswith('--') and k in own:
            own[k] = v or 'yes'
        elif a in ('-h', '--help'):
            sys.exit(__doc__)
        elif a.startswith('--') or '=' in a:
            extra.append(a)
        elif window is None:
            window = Path(a).resolve()
        elif a in known:
            names.append(a)
        else:
            sys.exit('STOP: no contestant %s in contestants.txt: %s' % (a, ' '.join(known)))
    if window is None:
        sys.exit(__doc__)
    if not (window / 'slots.idx').exists():
        sys.exit('STOP: %s is no window (data/README.md)' % window)
    names = names or [n for n in ('agave', 'fang') if known[n][0].exists()]
    for n in names:
        if not known[n][0].exists():
            sys.exit('STOP: %s is missing, see setup.sh' % known[n][0])
    all_ = cores()
    cpus = numbers(own['cpus']) if own['cpus'] else sorted(c for core in all_[:8] for c in core)
    behind = [core[0] for core in all_ if not set(core) & set(cpus)][:2]
    judge = numbers(own['judge']) if own['judge'] else behind or cpus
    tmp, out = Path(own['tmp']), Path(own['out'])
    tmp.mkdir(parents=True, exist_ok=True)
    out.parent.mkdir(parents=True, exist_ok=True)
    say = (lambda *x: None) if own['json'] else (lambda *x: print(*x, flush=True))
    if not own['json']:
        look(cpus, judge, tmp)
        for n in names:
            for setting, others in elsewhere(known[n][1] + extra, cpus):
                print('NOTE: %s puts threads of %s on processors that the others do not have here: %s. Name those of this PC, behind the window or in a list of your own (contestants.txt)'
                      % (setting, n, ','.join(map(str, others))))
    slots = next((int(w.split('=')[1]) for w in extra if w.startswith('--slots=')), None)
    old = [json.loads(l) for l in open(out)] if out.exists() else []
    if any((x['window'], x.get('slots')) != (window.name, slots) for x in old):
        sys.exit('STOP: %s has runs of other blocks (%s). Name another file with --out' % (out, old[0]['window']))
    begin = 1 + max([x['round'] for x in old], default=-1)
    say('window %s, on the clock: processors %s, judge: %s' % (window.name, ','.join(map(str, cpus)), ','.join(map(str, judge))))
    bad = 0
    for r in range(begin, begin + int(own['rounds'])):
        for n in order(names, r):
            program, words = known[n]
            z = dict(round=r, slots=slots, **replay(window, n, program, words + extra, cpus, judge, tmp, float(own['limit'])))
            bad += not z['right']
            with open(out, 'a') as f:
                f.write(json.dumps(z) + '\n')
            if own['json']:
                print(json.dumps(z), flush=True)
            elif z['right']:
                x = z['result']
                say('%s  %2d %-16s %8.2f s  right: %d bank hashes, %d receipts' % (time.strftime('%T'), r, n, x['ms'] / 1e3, x['blocks'], x['judge']['receipts']))
            else:
                say('%s  %2d %-16s NOT RIGHT  %s' % (time.strftime('%T'), r, n, z['wrong'] or z['text']))
    if not own['json']:
        subprocess.run([sys.executable, str(ROOT / 'results/table.py'), str(out)])
    sys.exit(bad > 0)


if __name__ == '__main__':
    main()
