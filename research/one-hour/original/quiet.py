#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""quiet.py : a quiet machine for one timed run. It says that a clock is on (/dev/shm/PROJECT-clock-on), and then everybody pauses his own
jobs: this program those that were started here with tools/bg.sh, also one that starts meanwhile, and aside.py those of the others, if they have started
it. Nobody else's process is touched. All go on afterwards, whatever happens: a watchdog in a session of its own sees to that when the time is over or
when the runner has died. Whether the machine was quiet enough is decided by record.py.
Then it makes room: most of the free memory is taken in pages of 2 MB and given back, so that the contestant finds such pages and does not have to make
them itself, on its clock. The contestant starts behind that: what it has loaded before its clock would otherwise go to the swap file.

  python3 quiet.py [SECONDS] COMMAND ...   runs COMMAND on the quiet machine (if it knows the gate, only while its clock is on)
  python3 quiet.py free                    lets everything go on that some quiet.py has stopped (needed only if somebody killed both of its processes)

It needs both locks: nobody else measures (/dev/shm/PROJECT-timing.lock, alone) or stops processes (/dev/shm/PROJECT-freeze.lock) meanwhile."""
import ctypes, fcntl, glob, mmap, os, select, signal, subprocess, sys, threading, time

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(HERE, 'tools'))
from aside import CLOCK, parents, table

LOCK = '/dev/shm/PROJECT-freeze.lock'  # one clock at a time
LIST = '/dev/shm/PROJECT-quiet.%d'
MOST = 600  # seconds
BUSY = 1.5  # if more processors than that still work for others after three seconds, a timed run does not start


def jobs():
    """the jobs that were started in this folder with tools/bg.sh"""
    out = set()
    for f in glob.glob(os.path.join(HERE, 'log', '*.pid')):
        try:
            p = int(open(f).read())
            if os.path.samefile('/proc/%d/cwd' % p, HERE):
                out.add(p)
        except (OSError, ValueError):
            pass
    return out


def busy():
    """processors that work, on average over a twentieth of a second"""
    idle = lambda: sum(int(x) for x in open('/proc/stat').readline().split()[4:6])
    a, t = idle(), time.monotonic()
    time.sleep(.05)
    return os.cpu_count() - (idle() - a) / os.sysconf('SC_CLK_TCK') / (time.monotonic() - t)


def go_on(path):
    """lets the processes of a list go on, the last one first"""
    try:
        pids = [int(p) for p in open(path).read().split()]
    except OSError:
        return 0
    for p in reversed(pids):
        try:
            os.kill(p, signal.SIGCONT)
        except OSError:
            pass
    return len(pids)


def end_clock(runner):
    try:
        if open(CLOCK).read().split()[0] == str(runner):
            os.unlink(CLOCK)
    except (OSError, IndexError):
        pass


def watchdog(pipe, seconds, path):
    """The runner holds the other end of the pipe. If it dies, the pipe ends."""
    for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(s, lambda *_: None)
    end = time.monotonic() + seconds
    while (left := end - time.monotonic()) > 0:
        if select.select([pipe], [], [], left)[0]:
            break
    end_clock(path.rsplit('.', 1)[1])
    over = path + '.over'
    try:
        os.rename(path, over)  # a runner that still lives stops nobody without its list
    except OSError:
        return
    for _ in range(3):  # a process may have been stopped just now
        go_on(over)
        time.sleep(.1)
    os.unlink(over)


def available():
    """GB"""
    return next(int(l.split()[1]) for l in open('/proc/meminfo') if l.startswith('MemAvailable:')) / 1048576


def room(gb, keep=5.0):
    """takes `gb` GB in pages of 2 MB, writes to them and gives them back; at least `keep` GB stay untouched for the others. Returns how many it got."""
    huge, populate_write, page = 14, 23, 2 << 20  # numbers of madvise
    size = int(min(gb, available() - keep) * 512) * page
    if size <= 0:
        return 0.0
    libc = ctypes.CDLL(None, use_errno=True)
    libc.mmap.restype = ctypes.c_void_p
    libc.mmap.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_long]
    libc.madvise.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_int]
    p = libc.mmap(None, size + page, mmap.PROT_READ | mmap.PROT_WRITE, mmap.MAP_PRIVATE | mmap.MAP_ANONYMOUS, -1, 0)
    if p in (None, ctypes.c_void_p(-1).value):
        return 0.0
    begin = (p + page - 1) & -page
    libc.madvise(begin, size, huge)
    return size / 2**30 if libc.madvise(begin, size, populate_write) == 0 else 0.0


class Quiet:
    """on() ... off(): what this process starts is left alone, and so are its parents"""

    def __init__(self, seconds=MOST, gb=0):
        """seconds: when the watchdog ends it; gb: so much room is made"""
        self.seconds, self.gb, self.stopped, self.late, self.info = seconds, gb, [], [], {}

    def on(self):
        t = time.monotonic()
        self.lock = open(LOCK, 'a')
        fcntl.flock(self.lock, fcntl.LOCK_EX)
        self.info['wait_s'] = round(time.monotonic() - t, 1)
        self.path = LIST % os.getpid()
        self.list = open(self.path, 'w')
        r, self.pipe = os.pipe()
        self.dog = subprocess.Popen([sys.executable, '-I', os.path.abspath(__file__), 'watchdog', str(r), str(self.seconds), self.path], pass_fds=(r,),
                                    start_new_session=True, stdin=subprocess.DEVNULL)
        os.close(r)
        self.keep = {self.dog.pid, *parents(os.getpid(), table())}
        with open(CLOCK + '.new', 'w') as f:
            f.write('%d %.1f' % (os.getpid(), time.time() + self.seconds))
        os.rename(CLOCK + '.new', CLOCK)
        while self.sweep():
            pass
        t = time.monotonic()
        time.sleep(.15)
        while (n := busy()) > .5 and time.monotonic() - t < 3:  # until the others have stepped aside
            pass
        self.info.update(quiet_after_s=round(time.monotonic() - t, 2), busy_before=round(n, 2))
        if self.gb > 0 and n <= BUSY:
            t = time.monotonic()
            # a process of its own: its memory is given back in any case
            p = subprocess.run([sys.executable, '-I', os.path.abspath(__file__), 'room', str(self.gb)], capture_output=True, text=True)
            self.info.update(room_gb=float(p.stdout or 0), room_s=round(time.monotonic() - t, 2), wanted_gb=self.gb if self.gb < 99 else 0)
        time.sleep(.05)
        self.info['stopped'] = len(self.stopped)
        self.begin, self.over = time.monotonic(), threading.Event()
        self.thread = threading.Thread(target=self.look, daemon=True)
        self.thread.start()

    def sweep(self):
        """stops what is not stopped yet; how many"""
        if not os.path.exists(self.path):  # the time is over
            return 0
        processes, roots, new = table(), jobs(), []
        for p, (_, state) in processes.items():
            if p not in self.keep and state not in 'ZTtX' and roots.intersection(line := list(parents(p, processes))) and os.getpid() not in line:
                new.append(p)
        if new:
            self.list.write(' '.join(map(str, new)) + ' ')
            self.list.flush()
        for p in new:
            try:
                os.kill(p, signal.SIGSTOP)
            except OSError:
                pass
        self.stopped += new
        return len(new)

    def look(self):
        """Has anything started, or was anything set going by somebody else? The kernel counts new processes, so this costs next to nothing."""
        last, n = None, 0
        while not self.over.wait(.05):
            n += 1
            newest = open('/proc/loadavg').read().split()[4]
            if newest != last or n % 40 == 0:
                last = newest
                before = len(self.stopped)
                if self.sweep():
                    self.late += [(round(time.monotonic() - self.begin, 2), p) for p in self.stopped[before:]]

    def off(self):
        self.over.set()
        self.thread.join()
        self.info.update(held_s=round(time.monotonic() - self.begin, 2), late=self.late, watchdog='asleep' if self.dog.poll() is None else 'WAS NEEDED')
        self.list.close()
        end_clock(os.getpid())
        go_on(self.path)
        os.close(self.pipe)  # the watchdog does the same once more and removes the list
        self.dog.wait()
        self.lock.close()


def run(argv, seconds=MOST, start=lambda: None, on=lambda pid: None, off=lambda: None, gb=0, lock=fcntl.LOCK_EX, alive=lambda: True, **kw):
    """Like subprocess.run for a program with a gate (RS_GATE=A,D: it writes R into D when it has loaded everything, waits for a byte from A, and writes D
    when its clock is off). The machine is quiet from before its start until its clock is off, or for `seconds`: then the program is ended.
    If the machine does not become quiet the program does not start, and the result is the number of processors that others use.
    start, on, off: called before the program starts, right before its clock and right behind it. alive: asked every five seconds; if it says no, the
    program is ended as if its time were over.
    lock: how the timing lock is taken; None: the caller holds it."""
    a, b = os.pipe()
    c, d = os.pipe()
    with open('/dev/shm/PROJECT-timing.lock') as f:
        if lock is not None:
            fcntl.flock(f, lock)
        q = Quiet(seconds, gb)
        q.on()
        if q.info['busy_before'] > BUSY:
            q.off()
            for x in (a, b, c, d):
                os.close(x)
            return q.info['busy_before']
        end = time.monotonic() + seconds

        def said():
            while (left := end - time.monotonic()) > 0 and alive():
                if select.select([c], [], [], min(left, 5))[0]:
                    return os.read(c, 1)
            return b''

        ended = False
        try:
            start()
            p = subprocess.Popen(argv, pass_fds=(a, d), **dict(kw, env=dict(kw.get('env', os.environ), RS_GATE='%d,%d' % (a, d))))
            os.close(a)
            os.close(d)
            if said() == b'R':
                t = time.monotonic()
                os.sync()  # the state of the start goes to the disk now and not on the clock
                q.info['sync_s'] = round(time.monotonic() - t, 2)
                on(p.pid)
                os.write(b, b'G')
                ended = said() == b'D'
                off()
            if not ended and (time.monotonic() > end or not alive()):
                p.kill()
        finally:
            q.off()
            os.close(b)
            os.close(c)
    p.wait()
    p.quiet = dict(q.info, ended=ended)
    return p


if __name__ == '__main__':
    if sys.argv[1:2] == ['watchdog']:
        watchdog(int(sys.argv[2]), float(sys.argv[3]), sys.argv[4])
    elif sys.argv[1:2] == ['room']:
        print(round(room(float(sys.argv[2])), 2))
    elif sys.argv[1:] == ['free']:
        for path in glob.glob('/dev/shm/PROJECT-quiet.*'):
            print(path, go_on(path))
    elif len(sys.argv) > 1:
        words = sys.argv[1:]
        most = float(words.pop(0)) if words[0].replace('.', '').isdigit() else MOST
        with open('/dev/shm/PROJECT-timing.lock') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            q = Quiet(most)
            q.on()
            try:
                rc = subprocess.run(words).returncode
            finally:
                q.off()
        print(q.info, file=sys.stderr)
        sys.exit(rc)
    else:
        sys.exit(__doc__)
