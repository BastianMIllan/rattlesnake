#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""race.py WINDOW [CONTESTANT ...] : replays a window of real blocks with every contestant, in turn, on one core

  race/race.py blocks/484198446                    check every contestant once, then 10 rounds; lines go to results/mine.jsonl
  race/race.py blocks/484198446 --check            only the check: one replay each with every comparison switched on, no times
  race/race.py blocks/484198446 --rounds 3 agave rattlesnake

  --rounds N   default 10                          --out FILE.jsonl  default results/mine.jsonl; new rounds are added to it
  --cpu N      the core whose clock counts         --cpus A,B,..     the cores that load and compile before the clock starts
  --bin DIR    the programs, default bin           --tmp DIR         for temporary files, default /dev/shm (memory)
  --nothing-recorded   no logs and inner instructions are kept, as in a validator that only votes
  --plant MISTAKE      tests the judge: plants one mistake and only runs the check, which then has to fail. receipt:SLOT:N the recorded fee of transaction N,
                       sig:SLOT:N one bit of the signature that the engine gets, entry:SLOT:N one bit of the signature in the block,
                       lamport:ACCOUNT one lamport and data:ACCOUNT:BYTE one bit in the state before the first block

One run is one process: it reads the blocks, builds the parent state, compiles all programs on --cpus, and only then its clock starts, on --cpu alone.
In a round every contestant runs once. The order moves on by one contestant every two rounds and is reversed in every second round.
No other program is stopped here: close what you can. How much the rest of the machine worked meanwhile stands in every line ("foreign", in processors).
A run counts as right only if the program ended well, every bank hash and every receipt equals the recorded one, and the files with the written accounts
equal those of agave on the same window. A run that is not right is written down and counted in the table, never dropped, and its contestant gets no figures there.
If a check fails, or a planted mistake is not noticed, nothing is timed and this program ends with an error.
Table: race/table.py results/mine.jsonl"""
import argparse, hashlib, json, lzma, os, resource, shutil, subprocess, sys, time
from pathlib import Path
HERE = Path(__file__).resolve().parent; ROOT = HERE.parent; LEARNED = HERE / 'learned'
CHAIN = ('mainnet-genesis-cert.json', 'mainnet-rank-map-1064.json') # two public files about the start of the present consensus, needed for every window
KIND = '6e6b8dd56a84e948555d6be6e75e3d848c6793dc0cfc470820f6312f64a3b0ce'
sha = lambda p: hashlib.sha256(Path(p).read_bytes()).hexdigest()

def contestants():
    r = {}
    for l in (HERE / 'contestants.txt').read_text().splitlines():
        if l.strip() and l[0] != '#': n, b, *kv = l.split(); r[n] = (b, dict(x.split('=', 1) for x in kv))
    return r
def learned():
    """kind.bin is shipped compressed; unpacked once and checked"""
    f = LEARNED / 'kind.bin'
    if not f.exists():
        b = lzma.decompress((LEARNED / 'kind.bin.xz').read_bytes()); assert hashlib.sha256(b).hexdigest() == KIND, 'kind.bin.xz is damaged'
        t = f.with_suffix('.part'); t.write_bytes(b); t.rename(f)
def cores():
    """one processor of every physical core"""
    r = {}
    for c in sorted(os.sched_getaffinity(0)):
        try: k = Path('/sys/devices/system/cpu/cpu%d/topology/thread_siblings_list' % c).read_text().strip()
        except OSError: k = c
        r.setdefault(k, c)
    return sorted(r.values())
def busy():
    """seconds that all processors have worked since the start of Linux"""
    v = [int(x) for x in open('/proc/stat').readline().split()[1:9]]; return (v[0] + v[1] + v[2] + v[5] + v[6] + v[7]) / os.sysconf('SC_CLK_TCK')

def replay(binary, switches, window, cpu, cpus, tmp='/dev/shm', bindir=ROOT / 'bin', keep=None):
    """one run; returns the line for the result file and the hashes of the files with the written accounts"""
    window = Path(window).resolve(); info = json.loads((window / 'harness/window.json').read_text())
    t = Path(tmp) / ('race-%d-%d' % (os.getpid(), time.time_ns() % 10**9)); out = t / 'run001'; out.mkdir(parents=True, mode=0o700); scratch = t / 'temp'; scratch.mkdir()
    try:
        for n in CHAIN: (t / n).symlink_to(ROOT / 'replay/chain' / n)
        env = dict(PATH='/usr/bin:/bin', LC_ALL='C', TMPDIR=str(scratch), HOME=str(scratch), RAYON_NUM_THREADS='2', SOLANA_RAYON_THREADS='2', PARENT_PREFILL='1',
                   PARALLEL_LOAD='6', C87_CPU=str(cpu), RS_GROUP=','.join(map(str, cpus)), RS_WINDOW=str(window))
        env.update({k: v.format(learned=LEARNED, bin=Path(bindir).resolve()) for k, v in switches.items()})
        def before(): resource.setrlimit(resource.RLIMIT_CORE, (1, 1)); os.sched_setaffinity(0, cpus) # no core dumps
        load, b0, t0 = os.getloadavg()[0], busy(), time.clock_gettime(time.CLOCK_MONOTONIC_RAW)
        with open(out / 'stderr', 'xb') as err, open(out / 'result', 'xb') as res:
            p = subprocess.Popen([str(binary), 'run001'], env=env, cwd=t, stdout=res, stderr=err, preexec_fn=before)
            _, status, used = os.wait4(p.pid, 0); rc = p.returncode = os.waitstatus_to_exitcode(status)
        wall = time.clock_gettime(time.CLOCK_MONOTONIC_RAW) - t0; foreign = (busy() - b0 - used.ru_utime - used.ru_stime) / wall
        text = (out / 'stderr').read_text(errors='replace').splitlines(); one = lambda w: next((json.loads(l[len(w) + 1:]) for l in text if l.startswith(w + ' ')), None)
        m, c, sg, j, sl, ck = (one(w) for w in ('METRIC', 'CEIL', 'SIGT', 'JUDGE', 'SLOTS', 'CLOCK'))
        d = dict(match=False, window=window.name, cpu=cpu, rc=rc, load=round(load, 2), foreign=round(foreign, 2), proc=round(wall * 1e3, 1), rss=used.ru_maxrss // 1024, judge=j)
        if m and c and sg and sl and ck: # times in milliseconds; cycles are converted with the measured speed of the time stamp counter
            ms = ck['tsc_ghz'] * 1e6; d['ghz'] = ck['tsc_ghz']; d['prefill'] = m['prefill_ns'] / 1e6; d['whole'] = m['window_ns'] / 1e6
            d['tx'] = m['tx_ns'] / 1e6; d['nosig'] = d['tx'] - sg['cycles'] / ms; d['vm'] = c['vm_ms'] * c['tsc_ghz'] / ck['tsc_ghz']
            d['slots'] = [dict(slot=x['slot'], n=x['n'], units=x['units'], tx=round(x['ns'] / 1e6, 4), nosig=round(x['ns'] / 1e6 - x['sig'] / ms, 4), vm=round(x['vm'] / ms, 4),
                               faults=x['faults'], kernel=round(x['kernel_ns'] / 1e6, 3), off=round((x['ns'] - x['cpu_ns']) / 1e6, 3), others=round(x['others_ns'] / 1e6, 3)) for x in sl]
        native = [json.loads(l[7:]) for l in text if l.startswith('NATIVE ')]
        files = {p.name: sha(p) for p in sorted(out.iterdir()) if p.name not in ('stderr', 'result', 'times.csv', 'receipts')}
        d['match'] = rc == 0 and len(native) == info['count'] and all(x['match'] for x in native) and bool(j) and j['mismatches'] == 0 and [j['transactions'], j['failed']] == info['totals'] and j['bank_hashes'] == info['count']
        differ = [l[:700] for l in text if l.startswith(('DIFFER ', 'transaction '))] # a transaction that is refused before it runs is named in a line of its own
        if differ: d['differ'] = differ[:12]; d['differ_n'] = len(differ)
        if rc: d['err'] = [l[:600] for l in text if 'panicked' in l or l.startswith('CRASH')][:4] + text[-3:]
        if keep:
            Path(keep).mkdir(parents=True, exist_ok=True); shutil.copy(out / 'stderr', keep)
            for p in scratch.glob('rsprof*'): shutil.move(str(p), str(Path(keep) / p.name))
        return d, files
    finally: shutil.rmtree(t, ignore_errors=True)

def order(names, r):
    k = r // 2 % len(names); o = names[k:] + names[:k]; return o[::-1] if r % 2 else o
def look(cpu, cpus):
    """says what is unusual about this machine; stops only if a run would be useless"""
    flags = set(next(l for l in open('/proc/cpuinfo') if l.startswith('flags')).split()); lack = {'avx512f', 'avx512vl', 'avx512dq', 'avx512bw', 'avx512ifma', 'avx2', 'bmi2', 'sha_ni'} - flags
    if lack: print('NOTE: this processor lacks', *sorted(lack), '- rattlesnake then takes slower ways and the result is another one')
    try:
        thp = Path('/sys/kernel/mm/transparent_hugepage/enabled').read_text()
        if '[never]' in thp: print('NOTE: transparent huge pages are off (never), the race had them on (madvise)')
        gov = Path('/sys/devices/system/cpu/cpu%d/cpufreq/scaling_governor' % cpu)
        if gov.exists() and gov.read_text().strip() != 'performance': print('NOTE: the clock of core %d is governed by "%s"; "performance" gives steadier times' % (cpu, gov.read_text().strip()))
    except OSError: pass
    free = next(int(l.split()[1]) for l in open('/proc/meminfo') if l.startswith('MemAvailable')) >> 20
    if free < 16: print('NOTE: only %d GB of memory are free, a run on 192 blocks needs about 10 GB and room for the block data' % free)

def main():
    a = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    a.add_argument('window'); a.add_argument('names', nargs='*'); a.add_argument('--rounds', type=int, default=10); a.add_argument('--check', action='store_true')
    a.add_argument('--out', default=str(ROOT / 'results/mine.jsonl')); a.add_argument('--cpu', type=int); a.add_argument('--cpus'); a.add_argument('--bin', default=str(ROOT / 'bin'))
    a.add_argument('--tmp', default='/dev/shm'); a.add_argument('--nothing-recorded', action='store_true'); a.add_argument('--plant'); o = a.parse_intermixed_args()
    all_ = contestants(); names = o.names or [n for n in list(all_)[:8] if (Path(o.bin) / all_[n][0]).exists()]
    for n in names:
        if n not in all_ or not (Path(o.bin) / all_[n][0]).exists(): sys.exit('STOP: no contestant or no program for ' + n)
    have = [c for c in cores() if c]; cpus = [int(x) for x in o.cpus.split(',')] if o.cpus else have[:6] if o.cpu is None or o.cpu in have[:6] else have[:5] + [o.cpu]
    cpu = o.cpu if o.cpu is not None else cpus[len(cpus) // 2]
    if not cpus or cpu not in cpus or 0 in cpus: sys.exit('STOP: --cpu has to be one of --cpus, and processor 0 can not be used')
    learned(); look(cpu, cpus); win = Path(o.window).resolve(); run = lambda n, extra: replay(Path(o.bin).resolve() / all_[n][0], {**all_[n][1], **extra}, win, cpu, cpus, o.tmp, o.bin)
    out = Path(o.out); out.parent.mkdir(parents=True, exist_ok=True); print('window %s, clock on processor %d, loading on %s' % (win.name, cpu, cpus)); say = lambda *x: print(time.strftime('%T'), *x, flush=True)
    old = [json.loads(l) for l in open(out)] if out.exists() and not (o.check or o.plant) else []
    if any(x['window'] != win.name for x in old): sys.exit('STOP: %s has runs on other blocks (%s). Name a new file with --out' % (out, old[0]['window']))
    # ---- every contestant once with every comparison switched on; agave first, its account files are the reference
    info = json.loads((win / 'harness/window.json').read_text()); ref = ROOT / ('results/accounts-%d-%d.json' % (info['parent']['slot'], info['count'])); want = json.loads(ref.read_text()) if ref.exists() else None; checks = out.with_name(out.stem + '-checks.jsonl')
    bad = False
    for n in (['agave'] if want is None and 'agave' not in names and not o.plant else []) + sorted(names, key=lambda n: n != 'agave'):
        d, files = run(n, dict(RS_AUDIT='1', **(dict(RS_SPOIL=o.plant) if o.plant else {})))
        if o.plant:
            missed = d['match'] and want in (None, files); bad |= missed
            say('%-27s %s' % (n, 'DID NOT NOTICE the planted mistake' if missed else 'noticed it: ' + json.dumps({k: d.get(k) for k in ('rc', 'differ', 'err')})[:900])); continue
        if want is None:
            if not d['match']: sys.exit('STOP: agave itself does not reproduce these blocks here: %s' % json.dumps(d)[:1500])
            want = files; ref.write_text(json.dumps(files, indent=0))
        d['accounts'] = files == want; d['match'] = d['match'] and d['accounts']; bad |= not d['match']; d.pop('slots', None)
        with open(checks, 'a') as f: f.write(json.dumps(dict(spec=n, program=sha(Path(o.bin) / all_[n][0]), **d)) + '\n')
        say('check %-27s %s' % (n, 'right: %d transactions, %d bank hashes, %d changed values noticed' % (d['judge']['transactions'], d['judge']['bank_hashes'], d['judge']['changes_noticed']) if d['match'] else 'NOT RIGHT ' + json.dumps({k: d.get(k) for k in ('rc', 'accounts', 'judge', 'differ', 'err')})[:1200]))
    if bad: sys.exit('STOP: ' + ('a planted mistake was not noticed' if o.plant else 'a contestant is not right, so nothing is timed (RULES.md, line 30)'))
    if o.check or o.plant: return
    # ---- the race
    first = 1 + max([x['round'] for x in old] + [-1]); extra = dict(RS_RECORD='0') if o.nothing_recorded else {}
    for r in range(first, first + o.rounds):
        for n in order(names, r):
            d, files = run(n, extra); d['match'] = d['match'] and files == want
            with open(out, 'a') as f: f.write(json.dumps(dict(round=r, spec=n, **d)) + '\n')
            say('%2d %-27s %s' % (r, n, 'tx %7.1f ms  nosig %7.1f  vm %7.1f' % (d['tx'], d['nosig'], d['vm']) if 'tx' in d else 'NO RESULT'), '' if d['match'] else 'NOT RIGHT')
    subprocess.run([sys.executable, str(HERE / 'table.py'), str(out)])
if __name__ == '__main__': main()
