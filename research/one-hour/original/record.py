#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""record.py : what else happened on this PC while the clock of a run was on. Two questions: did the contestant stay on its processors, alone, and was the
run disturbed? Both are answered by rules, never by the time of the run.

"foreign" = processors that worked for somebody else, on average (1.0 = one hardware thread all the time): the time that all processors of this Linux were
not idle, minus the time of the program and of this recorder. "foreign_inside" = the part of it on the processors of the contestant.
"stalls" = how often somebody who wanted memory had to make it free first, or to bring 2 MB together (compact_stall, allocstall_*, /proc/vmstat): on a full
machine the contestant does that itself, on its clock.

begin(pid) and end() take the exact counts right before and behind the clock; in between one line of numbers per second. Linux: time that every processor
was not idle, processor time and memory of the program, of its threads and of everybody else, swapping. Windows, if this Linux runs under it: frequency and limits of
the processors, the time that Windows itself used, the time that our virtual processors waited for a real one (typeperf). The temperature can not be read
without administrator rights; a processor that is too hot becomes slower, and that is seen.

  python3 record.py show FILE               the table of a recorded run
  python3 record.py ready WINDOW [SECONDS]  would a run count now? The same rules for ten seconds in which the contestant sleeps
"""
import csv, json, os, re, statistics, subprocess, sys, threading, time

TYPEPERF = '/mnt/c/Windows/System32/typeperf.exe'
INTEROP = '/run/WSL/1_interop'  # the way to Windows that does not end with the window from which we were started
HV = '\\Hyper-V Hypervisor '
COUNTERS = (['\\Processor Information(0,%d)\\Actual Frequency' % i for i in range(os.cpu_count())]
            + ['\\Processor Information(0,%d)\\Performance Limit Flags' % i for i in range(os.cpu_count())]
            + [HV + 'Root Virtual Processor(_Total)\\% Total Run Time', HV + 'Logical Processor(*)\\% Total Run Time',
               HV + 'Virtual Processor(*)\\CPU Wait Time Per Dispatch', HV + 'Virtual Processor(*)\\Logical Processor Dispatches/sec'])
JUDGE = re.compile(r'judge\d+$')
TICK = 1000 / os.sysconf('SC_CLK_TCK')  # ms
STILL, NOTHING = 120, 0.1  # a contestant that needs less than a tenth of a processor for two minutes waits for something that will never come

# A run is disturbed if one of these is exceeded. In "processors": 1.0 is one hardware thread, all the time.
LIMITS = dict(
    inside=0.30,       # other work inside of Linux on the processors of the contestant, on average. Part of it is the contestant's own: what the
                       # processors need to fall asleep and to wake up again is nobody's time (0.05 to 0.10 for Agave)
    inside_worst=1.0,  # the same in the worst second
    foreign=0.75,      # other work inside of Linux on all processors, on average
    windows=4.0,       # work of Windows itself, on average (2.0 to 2.5 when nothing special happens)
    waited=0.25,       # time that virtual processors of the contestant were ready but had no real one, on average
    slower=0.05,       # share by which the frequency may be below the median of the run (of the processors that worked) for ten seconds in a row
    swapped_mb=50,     # read back from the swap file
    # Memory. A run of an hour fills what is left with the pages of its own files, whatever there was at the start, and then it has to clear away before
    # it gets a large page: that belongs to the run. For a short one there has to be enough
    stalls=100,        # per second, runs of less than 10 seconds
    available=5.0,     # when the clock of a longer run starts: so many times the size of accounts.bin, and 2 GB (an hour of blocks: 12.5 GB; it grows by 8),
                       # but 25 GB are enough for every window
    room_gb=25.0,      # before the program of a longer run was started, so much could be made free in pages of 2 MB: the same start for everybody
)


def cpus(text):
    out = set()
    for part in text.split(','):
        a, _, b = part.partition('-')
        out |= set(range(int(a), int(b or a) + 1))
    return out


def raw():
    return time.clock_gettime_ns(time.CLOCK_MONOTONIC_RAW)


def processors():
    """ms by the clock of the time service; the ms that each processor was idle since the start of the system, measured with the same clock; and the ms that it
    worked, counted by its timer in ticks of 4 ms. While a virtual processor has no real one its timer stands still, and the ticks of this time are missing"""
    idle, work = [], []
    for l in open('/proc/stat'):
        w = l.split()
        if w[0] == 'cpu':
            continue
        if not w[0].startswith('cpu'):
            break
        v = [int(x) * TICK for x in w[1:9]]
        idle.append(v[3] + v[4])
        work.append(sum(v) - v[3] - v[4])
    return time.clock_gettime_ns(time.CLOCK_MONOTONIC) / 1e6, idle, work


def read(path, default=''):
    try:
        with open(path) as f:
            return f.read()
    except OSError:
        return default


def memory():
    """what the kernel had to do to find memory, since the start of the system"""
    v = {k: int(n) for k, n in (l.split() for l in read('/proc/vmstat').splitlines())}
    return dict(swapped_in_mb=v['pswpin'] / 256, swapped_out_mb=v['pswpout'] / 256, stalls=v['compact_stall'] + sum(n for k, n in v.items() if k.startswith('allocstall_')),
                thrown_out_mb=v['pgsteal_direct'] / 256, no_huge_page=v['thp_fault_fallback'])


def tree(pid):
    """A contestant is its process and all processes below it. Some of these may run in a sandbox, where /proc shows little: only their parents say whose
    they are."""
    parents, out = {}, [pid]
    for p in os.listdir('/proc'):
        t = read('/proc/%s/stat' % p) if p.isdigit() else ''
        if t:
            parents[int(p)] = int(t[t.rindex(')') + 2:].split()[1])
    for p in out:
        out += [c for c, q in parents.items() if q == p]
    return out


def others(pids):
    """processor ms of every process that is not one of these: {pid: (name, ms)}"""
    out = {}
    for p in os.listdir('/proc'):
        if p.isdigit() and int(p) not in (*pids, os.getpid()):
            t = read('/proc/%s/stat' % p)
            if t:
                f = t[t.rindex(')') + 2:].split()
                out[int(p)] = (t[t.index('(') + 1:t.rindex(')')], (int(f[11]) + int(f[12])) * TICK)
    return out


def needed(window):
    """MB that have to be there at the start of a long run"""
    most = LIMITS['room_gb'] * 1024
    try:
        return min(most, LIMITS['available'] * os.stat(os.path.join(window, 'accounts.bin')).st_size / 2**20 + 2048)
    except PermissionError:  # the window is still closed
        return most


class Recorder:
    def __init__(self, inside, judge, path=None, windows=True, window=None, awake=None):
        """inside, judge: lists of processors like "0-15"; windows: ask Windows as well; window: the folder of the blocks; awake: this program keeps the
        processors of the contestant awake while the clock is on (awake.c)"""
        self.inside, self.outside, self.path = cpus(inside), cpus(judge or '28-31'), path
        self.awake, self.list, self.spinner = awake, inside, None
        self.need = needed(window) if window else 0
        self.lines, self.windows, self.masks = [], [], {}
        # the recorder itself runs beside the judge
        os.sched_setaffinity(0, {max(self.outside)})
        self.typeperf = None
        self.asked = windows and os.path.exists(TYPEPERF)

    def start(self):
        """Windows needs a second or two until it answers: call this before the contestant loads its data"""
        if self.asked:
            env = dict(os.environ, WSL_INTEROP=INTEROP) if os.path.exists(INTEROP) else None
            try:
                self.typeperf = subprocess.Popen([TYPEPERF, '-si', '1'] + COUNTERS, cwd='/mnt/c', env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                                 stderr=subprocess.DEVNULL, text=True, errors='replace')
                threading.Thread(target=self.listen, daemon=True).start()
            except OSError:
                pass

    def listen(self):
        for l in self.typeperf.stdout:
            if l.startswith('"'):
                self.windows.append((raw(), next(csv.reader([l]))))

    def threads(self):
        """{thread: (name, ms on a processor, ms ready but waiting)}; their processors go into self.masks"""
        out = {}
        for p in self.pids:
            try:
                tasks = os.listdir('/proc/%d/task' % p)
            except OSError:
                if p == self.pid:
                    raise
                continue
            for t in tasks:
                d = '/proc/%d/task/%s/' % (p, t)
                name, times, status = read(d + 'comm').strip(), read(d + 'schedstat').split(), read(d + 'status')
                if len(times) < 2:
                    continue
                out[int(t)] = (name, int(times[0]) / 1e6, int(times[1]) / 1e6)
                m = re.search(r'Cpus_allowed_list:\s*(\S+)', status)
                if m:
                    self.masks.setdefault(re.sub(r'\d+$', '', name), set()).add(m[1])
        return out

    def count(self):
        """the exact counts of this moment"""
        spent = lambda pid: time.clock_gettime_ns((~pid << 3) | 2) / 1e6  # processor time of a process
        self.pids = tree(self.pid)
        threads = self.threads()
        process = spent(self.pid)
        for p in self.pids[1:]:
            try:
                process += spent(p)
            except OSError:  # it has just ended
                pass
        kernel, rss, shared = 0, [], [0]
        for p in self.pids:
            stat = read('/proc/%d/stat' % p)
            kernel += int(stat[stat.rindex(')') + 2:].split()[12]) * TICK if stat else 0
            status = read('/proc/%d/status' % p)
            rss += map(int, re.findall(r'VmRSS:\s*(\d+)', status))
            shared += map(int, re.findall(r'RssShmem:\s*(\d+)', status))
        info = {l.split(':')[0]: int(l.split()[1]) // 1024 for l in read('/proc/meminfo').splitlines()}
        # of several processes the largest: most of their memory is shared
        state = dict(memory_mb=max(rss) // 1024 if rss else None, shared_mb=max(shared) // 1024, available_mb=info['MemAvailable'], free_mb=info['MemFree'], files_mb=info['Cached'])
        return dict(at=raw(), processors=processors(), process=process, own=time.process_time() * 1e3, awake=spent(self.spinner.pid) if self.spinner else 0.0,
                    threads=threads, memory=memory(), kernel=kernel, state=state)

    def begin(self, pid):
        self.pid = pid
        if self.awake:
            self.spinner = subprocess.Popen([self.awake, self.list])
            time.sleep(.05)
        self.others = others(tree(pid))
        self.first = self.count()
        self.over = threading.Event()
        self.thread = threading.Thread(target=self.sample, daemon=True)
        self.thread.start()

    def sample(self):
        last, n = self.first, 0
        while not self.over.wait(max(0, (self.first['at'] + (n + 1) * 10**9 - raw()) / 1e9)):
            n += 1
            try:
                now = self.count()
            except OSError:  # it has died
                return
            self.lines.append(self.difference(last, now))
            last = now

    def alive(self):
        """False: the contestant stands still"""
        last = [l['contestant'] for l in self.lines[-STILL:]]
        return len(last) < STILL or sum(last) / STILL >= NOTHING

    def difference(self, a, b):
        s = (b['at'] - a['at']) / 1e6
        judge = sum(ms - a['threads'].get(t, ('', 0, 0))[1] for t, (name, ms, _) in b['threads'].items() if JUDGE.match(name))
        waited = sum(w - a['threads'].get(t, ('', 0, 0))[2] for t, (name, _, w) in b['threads'].items() if not JUDGE.match(name))
        # the clock of the time service runs a little faster or slower than true time
        (from_, idle, ticks), (to, idle_after, ticks_after) = a['processors'], b['processors']
        passed = to - from_
        work = [(passed - (y - x)) * s / passed for x, y in zip(idle, idle_after)]
        # Exact to about 20 ms for a processor that worked all the time; one that falls asleep often is sometimes counted too much and sometimes too little
        missing = [work[c] - (ticks_after[c] - ticks[c]) * s / passed for c in sorted(self.inside)]
        contestant = b['process'] - a['process'] - judge
        awake = b['awake'] - a['awake']  # it takes only what nobody else wants
        inside = sum(work[c] for c in self.inside) - contestant - awake
        outside = sum(w for c, w in enumerate(work) if c not in self.inside) - judge - (b['own'] - a['own'])
        return dict(second=round((b['at'] - self.first['at']) / 1e9, 3), ms=round(s, 1), clock_rate=round(passed / s, 4), contestant=round(contestant / s, 3), judge=round(judge / s, 3),
                    foreign=round((inside + outside) / s, 3), foreign_inside=round(inside / s, 3), ready_but_waiting=round(waited / s, 3), awake=round(awake / s, 3),
                    missing_ms=round(sum(missing), 1), missing_most_ms=round(max(missing), 1),
                    in_the_kernel=round((b['kernel'] - a['kernel']) / s, 3), **b['state'], **{k: round(n - a['memory'][k], 1) for k, n in b['memory'].items()})

    def end(self):
        self.last = self.count()
        self.others_after = others(self.pids)
        if self.spinner:
            self.spinner.kill()
            self.spinner.wait()
        self.over.set()
        self.thread.join()
        if self.typeperf:
            time.sleep(1.2)  # the numbers of the last second
            self.typeperf.terminate()

    def windows_lines(self):
        if len(self.windows) < 3:
            return []
        head, out, n = self.windows[0][1], [], os.cpu_count()
        find = lambda text: [i for i, h in enumerate(head) if text in h.lower()]
        frequency, flags = find('actual frequency'), find('performance limit flags')
        root, total = find('root virtual processor(_total)'), find('hypervisor logical processor(_total)')
        lp = {int(m[1]): i for i in find('hv lp ') if (m := re.search(r'hv lp (\d+)\)', head[i].lower()))}
        load = [lp.get(i) for i in range(len(frequency))]
        vp = lambda text: {int(m[1]): i for i in find(text) if (m := re.search(r'hv vp (\d+)\)', head[i].lower()))}
        wait, dispatches = vp('cpu wait time per dispatch'), vp('logical processor dispatches/sec')
        for at, row in self.windows[1:]:
            v = lambda i: float(row[i]) if i < len(row) and row[i].strip() else 0.0
            f = [v(i) for i in frequency]
            # a processor that sleeps is slow, and that does not matter: each one counts as much as it works
            w = [v(i) for i in load] if None not in load and sum(v(i) for i in load) else [1] * len(f)
            stolen = {c: v(wait[c]) * v(dispatches[c]) / 1e9 for c in wait if c in dispatches}
            out.append(dict(second=round((at - self.first['at']) / 1e9, 2), mhz=round(sum(x * y for x, y in zip(f, w)) / sum(w)) if f else None, mhz_lowest=round(min(f)) if f else None,
                            limited=sum(v(i) != 0 for i in flags), windows=round(v(root[0]) * n / 100, 3) if root else None,
                            busy_threads=round(v(total[0]) * n / 100, 2) if total else None,
                            waited=round(sum(s for c, s in stolen.items() if c in self.inside), 3) if stolen else None))
        seconds = (self.last['at'] - self.first['at']) / 1e9
        # a line speaks about the second before it
        return [l for l in out if .5 <= l['second'] <= seconds + 1.0]

    def report(self, quiet=None):
        whole, lines, win = self.difference(self.first, self.last), self.lines, self.windows_lines()
        a, b = self.first['threads'], self.last['threads']
        by = {}
        for t, (name, ms, wait) in b.items():
            group = by.setdefault(re.sub(r'\d+$', '', name), [0, 0.0, 0.0])
            group[0] += 1
            group[1] += ms - a.get(t, ('', 0, 0))[1]
            group[2] += wait - a.get(t, ('', 0, 0))[2]
        used = sorted(((ms - self.others.get(p, ('', 0))[1], name, p) for p, (name, ms) in self.others_after.items()), reverse=True)
        strangers = {n: sorted(m) for n, m in self.masks.items() if n != 'judge' and not all(cpus(x) <= self.inside for x in m)}
        judges = sorted(self.masks.get('judge', []))
        mean = lambda key: statistics.mean(l[key] for l in win if l[key] is not None) if any(l[key] is not None for l in win) else None
        # the first line begins before the clock
        mhz = [l['mhz'] for l in win if l['mhz'] and l['second'] > 1] or [l['mhz'] for l in win if l['mhz']]
        tens = [statistics.mean(mhz[i:i + 10]) for i in range(max(1, len(mhz) - 9))] if mhz else []
        out = dict(
            seconds=round((self.last['at'] - self.first['at']) / 1e9, 3), processors=dict(contestant=sorted(self.inside), judge=judges),
            at_start=self.first['state'], average=whole, worst_second=max([l['foreign_inside'] for l in lines], default=whole['foreign_inside']),
            threads={n: dict(threads=g[0], processor_ms=round(g[1], 1), ready_but_waiting_ms=round(g[2], 1), processors=sorted(self.masks.get(n, []))) for n, g in sorted(by.items())},
            others=[(name, p, round(ms)) for ms, name, p in used[:8] if ms >= 20], quiet=quiet or {},
            windows=dict(windows=mean('windows'), waited=mean('waited'), busy_threads=mean('busy_threads'), mhz=statistics.median(mhz) if mhz else None,
                         mhz_lowest_ten=round(min(tens)) if mhz else None, limited=max([l['limited'] for l in win], default=None), seconds=len(win)) if win else None)
        out['alone'] = [] if not strangers and all(cpus(x).isdisjoint(self.inside) for x in judges) else ['threads that may run elsewhere: %s, judge %s' % (strangers, judges)]
        out['disturbed'] = self.verdict(out, self.need)
        if self.asked and not win:
            out['disturbed'].append('Windows has not answered')
        if self.path:
            with open(self.path, 'w') as f:
                json.dump(dict(out, lines=lines, windows_lines=win), f)
        return out

    @staticmethod
    def verdict(r, need=0):
        """the reasons why this run does not count; none: it counts. need: MB that must have been there at the start of a long run"""
        L, w, q, bad = LIMITS, r['windows'], r['quiet'], []
        over = lambda what, x, limit: bad.append('%s: %.2f, allowed %.2f' % (what, x, limit)) if x is not None and x > limit else None
        over('others on the processors of the contestant', r['average']['foreign_inside'], L['inside'])
        over('others on the processors of the contestant in one second', r['worst_second'], L['inside_worst'])
        over('others on all processors', r['average']['foreign'], L['foreign'])
        over('MB read back from the swap file', r['average']['swapped_in_mb'], L['swapped_mb'])
        if r['seconds'] < 10:
            over('times per second that memory had to be made free first', r['average']['stalls'] / r['seconds'], L['stalls'])
        elif r['at_start']['available_mb'] + r['at_start']['shared_mb'] < need:  # shared memory that it has taken before the clock is filled later
            bad.append('%d MB were there at the start, %d are needed' % (r['at_start']['available_mb'], need))
        if w:
            over('Windows itself', w['windows'], L['windows'])
            over('waiting for a real processor', w['waited'], L['waited'])
            over('processors that were limited (heat, power)', w['limited'], 0)
            if w['mhz']:
                over('slowest ten seconds below the usual frequency', 1 - w['mhz_lowest_ten'] / w['mhz'], L['slower'])
        if q:
            if q.get('room_gb', 99) < (q.get('wanted_gb', 0) - .5 if r['seconds'] < 10 else L['room_gb']):
                bad.append('only %.1f GB could be made free' % q['room_gb'])
            if q.get('watchdog') != 'asleep':
                bad.append('the watchdog had to end the quiet time')
        return bad


def table(path):
    r = json.load(open(path))
    form = '%-8s %11s %7s %7s %8s %8s %8s %10s %9s %8s %8s %7s %7s %7s'
    print(form % ('second', 'contestant', 'kernel', 'judge', 'foreign', 'inside', 'waiting', 'missing ms', 'memory MB', 'free MB', 'files MB', 'in MB', 'out MB', 'stalls'))
    for l in r['lines']:
        print(form % tuple(l[k] for k in ('second', 'contestant', 'in_the_kernel', 'judge', 'foreign', 'foreign_inside', 'ready_but_waiting', 'missing_most_ms', 'memory_mb', 'free_mb',
                                          'files_mb', 'swapped_in_mb', 'swapped_out_mb', 'stalls')))
    print('%-8s %6s %7s %8s %8s %8s %8s' % ('Windows', 'MHz', 'lowest', 'limited', 'Windows', 'waited', 'busy'))
    for l in r['windows_lines']:
        print('%-8s %6s %7s %8s %8s %8s %8s' % tuple(l[k] for k in ('second', 'mhz', 'mhz_lowest', 'limited', 'windows', 'waited', 'busy_threads')))
    print(json.dumps({k: v for k, v in r.items() if k not in ('lines', 'windows_lines')}, indent=1))


def ready(window, seconds=10.5):
    """says what would disturb a run now, and who works"""
    p = subprocess.Popen(['taskset', '-c', '0-15', 'sleep', '1000'])
    r = Recorder('0-15', '28-31', None, True, window)
    r.start()
    time.sleep(3)
    r.begin(p.pid)
    time.sleep(seconds)
    r.end()
    p.kill()
    p.wait()
    out = r.report()
    a, w = out['average'], out['windows'] or {}
    show = lambda x: 'unknown' if x is None else '%.2f' % x
    print('work of others on the processors of the contestant: %.2f, in the worst second %.2f; on all processors %.2f; of Windows itself %s' % (
        a['foreign_inside'], out['worst_second'], a['foreign'], show(w.get('windows'))))
    print('memory: %.1f GB available, %.1f are needed; %.1f GB free' % (a['available_mb'] / 1024, r.need / 1024, a['free_mb'] / 1024))
    for name, pid, ms in out['others']:
        print('  %5.1f %% of a processor  pid %-8d %s' % (ms / out['seconds'] / 10, pid, read('/proc/%d/cmdline' % pid).replace('\0', ' ')[:120] or name))
    print('NOT READY: ' + '; '.join(out['disturbed']) if out['disturbed'] else 'READY')
    return not out['disturbed']


if __name__ == '__main__':
    if len(sys.argv) == 3 and sys.argv[1] == 'show':
        table(sys.argv[2])
    elif len(sys.argv) in (3, 4) and sys.argv[1] == 'ready':
        sys.exit(not ready(sys.argv[2], *map(float, sys.argv[3:])))
    else:
        sys.exit(__doc__)
