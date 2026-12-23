#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""memticket.py : several people run large programs on one PC. Runs without a clock wait until there is memory for them, in the order in which they came, and
series of runs with a clock reserve theirs. During a race nobody else runs, and nothing waits.

  python3 memticket.py GB COMMAND ...   waits for so much memory, then becomes the command
  python3 memticket.py                  who has reserved how much?
In Python: wait(gb=2.6) or wait(window) right before a run; place(folder, window, timed): where the run puts its account files (runs without a clock:
into memory if there is room, because the memory that Linux uses for files grows with every file that is written)."""
import fcntl, os, shutil, sys, threading, time
D = '/dev/shm/PROJECT-mem'; F = '/dev/shm/PROJECT-files'; KEEP = 3.5; LONGEST = 900


def meminfo(name='MemAvailable'):
    return next(int(l.split()[1]) for l in open('/proc/meminfo') if l.startswith(name + ':')) / 1048576


def tree(root):
    """memory in GB that a process and everything below it hold"""
    kids = {}
    for d in os.listdir('/proc'):
        if d.isdigit():
            try: kids.setdefault(int(open('/proc/%s/stat' % d).read().rsplit(')', 1)[1].split()[1]), []).append(int(d))
            except (OSError, IndexError): pass
    s, todo = 0, [root]
    while todo:
        p = todo.pop(); todo += kids.get(p, [])
        try: s += sum(int(l.split()[1]) for l in open('/proc/%d/status' % p) if l.startswith(('RssAnon', 'RssShmem')))
        except OSError: pass
    return s / 1048576


def files(pid):
    """GB of the account files in memory that belong to a process"""
    s = 0
    for d in (os.listdir(F) if os.path.isdir(F) else []):
        if d.rsplit('-', 1)[-1] == str(pid):
            for a, b, c in os.walk(F + '/' + d):
                for x in c:
                    try: s += os.lstat(a + '/' + x).st_blocks * 512
                    except OSError: pass
    return s / 1073741824


def clocks_only():
    """seconds for which only timed series may start; 0 for the series themselves"""
    if os.environ.get('RS_CLOCK') or os.path.basename(sys.argv[0]) in ('alt.py', 'duel.py', 'race.py', 'race12.py', 'pair12.py', 'quiet.py', 'bench.py'): return 0
    try: return max(0.0, float(open('/dev/shm/PROJECT-clocks-only').read().split()[0]) - time.time())
    except (OSError, ValueError, IndexError): return 0


def untimed_only():
    """seconds for which timed series wait outside of the queue; 0 for everything else"""
    if os.path.basename(sys.argv[0]) not in ('alt.py', 'duel.py', 'race.py', 'race12.py', 'pair12.py', 'bench.py'): return 0
    try: return max(0.0, float(open('/dev/shm/PROJECT-untimed-only').read().split()[0]) - time.time())
    except (OSError, ValueError, IndexError): return 0


def tickets():
    """name, pid, GB, state of every ticket whose process lives; the others are thrown away"""
    r = []
    for n in sorted(os.listdir(D)):
        if n == 'lock' or n.endswith('.new'): continue
        try: pid, gb, state = open(D + '/' + n).read().split()
        except (OSError, ValueError): continue
        if os.path.exists('/proc/' + pid): r.append((n, int(pid), float(gb), state))
        else:
            try: os.unlink(D + '/' + n)
            except OSError: pass
    return r


def write(name, pid, gb, state):
    open(D + '/' + name + '.new', 'w').write('%d %.2f %s' % (pid, gb, state)); os.replace(D + '/' + name + '.new', D + '/' + name)


def wait(window=None, gb=None):
    try:
        if gb is None: gb = 1 + 3 * os.stat(os.path.join(str(window), 'accounts.bin')).st_size / 1e9
        gb = min(gb, 11.0); os.makedirs(D, exist_ok=True); pid = os.getpid(); mine = '-%d-%d' % (pid, threading.get_ident())
        while clocks_only() > 0 or untimed_only() > 0:
            if not os.environ.get('RS_SAID'): os.environ['RS_SAID'] = '1'; print('memticket: only %s runs now, for another %d s: this one waits' % (('timed', clocks_only()) if clocks_only() else ('untimed', untimed_only())), file=sys.stderr, flush=True)
            time.sleep(2)
        name = '%017.6f' % time.time() + mine; t0 = time.time(); said = False
        for n in os.listdir(D):
            if n.endswith(mine): os.unlink(D + '/' + n)
        write(name, pid, gb, 'waits')
        while True:
            with open(D + '/lock', 'w') as lock:
                fcntl.flock(lock, fcntl.LOCK_EX); all_ = tickets()
                promised = sum(max(0.0, g - tree(p) - files(p)) for n, p, g, s in all_ if s == 'runs')
                first = next((n for n, p, g, s in all_ if s == 'waits'), name); free = meminfo() - promised
                if (first == name and free > gb + KEEP) or time.time() - t0 > LONGEST:
                    write(name, pid, gb, 'runs'); return time.time() - t0
            if not said and time.time() - t0 > 2:
                said = True; print('memticket: this run needs about %.1f GB, %.1f are free and %.1f promised: it waits for its turn (up to %d s)' % (gb, meminfo(), promised, LONGEST), file=sys.stderr, flush=True)
            time.sleep(1)
    except Exception as e:
        print('memticket: %r, the run starts without waiting' % e, file=sys.stderr, flush=True)


def place(disk, window, timed=False):
    """the folder in which the run makes its own folder NAME-PID. Untimed: waits for memory first"""
    if timed: return disk
    try: size = os.stat(os.path.join(str(window), 'accounts.bin')).st_size / 1e9
    except OSError: size = 1.0
    ram = not os.environ.get('DISK') and size < 3
    wait(gb=1 + 3 * size + (1.2 * size if ram else 0))
    if not ram: return disk
    try:
        os.makedirs(F, exist_ok=True); v = os.statvfs(F)
        for d in os.listdir(F):     # left behind by a run that was killed
            if not os.path.exists('/proc/' + d.rsplit('-', 1)[-1]): shutil.rmtree(F + '/' + d, ignore_errors=True)
        if v.f_bavail * v.f_frsize / 1e9 < 1.6 * size + 2: return disk
        return type(disk)(F)
    except OSError: return disk


if __name__ == '__main__':
    if len(sys.argv) > 2:
        wait(gb=float(sys.argv[1])); os.execvp(sys.argv[2], sys.argv[2:])
    print('%.1f GB free' % meminfo())
    for n, p, g, s in (tickets() if os.path.isdir(D) else []):
        print('%s  %5.1f + %.1f files, of %4.1f GB  pid %d  %s' % (s, tree(p), files(p), g, p, open('/proc/%d/cmdline' % p).read().replace('\0', ' ')[:110]))
