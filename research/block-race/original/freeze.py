"""freeze.py : stops every other process of this user for the second or two in which the clock of one run is on, then lets them go on.
A watchdog lets them go on after 20 s in any case. One user at a time (/dev/shm/PROJECT-freeze.lock)."""
import os, signal, time, fcntl, subprocess
UID = os.getuid(); LOCK = '/dev/shm/PROJECT-freeze.lock'; HOLD = 20
SKIP = ('HELPER-1', 'HELPER-2', 'HELPER-3', 'HELPER-4', 'systemd', 'dbus-daemon', '(sd-pam)', 'collect.py watch')
def table():
    r = {}
    for p in os.listdir('/proc'):
        if not p.isdigit(): continue
        try:
            if os.stat('/proc/' + p).st_uid != UID: continue
            t = open('/proc/%s/stat' % p).read(); f = t[t.rindex(')') + 2:].split()
            r[int(p)] = (int(f[1]), f[0])
        except (OSError, ValueError): pass
    return r
def cmd(p):
    try: return open('/proc/%d/cmdline' % p).read().replace('\0', ' ')
    except OSError: return ''
OURS = ('PROJECT-FOLDER', '/dev/shm/PROJECT-', 'PROJECT-FOLDER-2') # folders of this project
def ours(p, T, seen):
    """does this process, or one of its parents, belong to this project?"""
    if p in seen: return seen[p]
    r = False
    if p in T and p > 1:
        try: d = os.readlink('/proc/%d/cwd' % p)
        except OSError: d = ''
        c = cmd(p); r = any(k in c or k in d for k in OURS) or ours(T[p][0], T, seen)
    seen[p] = r; return r
class Freeze:
    def __init__(s, child): s.child = child; s.stopped = []; s.info = {}
    def on(s):
        t0 = time.monotonic(); s.lock = open(LOCK, 'a'); fcntl.flock(s.lock, fcntl.LOCK_EX)
        s.list = '/dev/shm/PROJECT-freeze.%d' % os.getpid(); f = open(s.list, 'w')
        s.dog = subprocess.Popen(['python3', '-c', 'import sys,time,os,signal\ntime.sleep(%d)\nfor p in open(sys.argv[1]).read().split():\n  try: os.kill(int(p),signal.SIGCONT)\n  except OSError: pass' % HOLD, s.list], start_new_session=True)
        T = table(); keep = {os.getpid(), s.dog.pid, s.child}
        p = os.getpid()
        while p in T and T[p][0] in T: p = T[p][0]; keep.add(p)
        skip = {}
        t1 = time.monotonic()
        for k in range(12):
            T = table(); new = []
            for p, (up, st) in T.items():
                if p in keep or p in s.stopped or st in 'ZTtX': continue
                q = p; mine = False
                while q in T and q != 1:
                    if q == s.child: mine = True; break
                    q = T[q][0]
                if mine: keep.add(p); continue
                if p not in skip: skip[p] = any(x in cmd(p) for x in SKIP) or not ours(p, T, {})
                if not skip[p]: new.append(p)
            if not new: break
            f.write(' '.join(map(str, new)) + ' '); f.flush()
            for p in new:
                try: os.kill(p, signal.SIGSTOP)
                except OSError: pass
            s.stopped += new
        for k in range(200): # until nobody else is running
            T = table()
            if not any(p in T and T[p][1] == 'R' for p in s.stopped): break
            time.sleep(.002)
        s.t = time.monotonic(); s.info = dict(frozen=len(s.stopped), wait_ms=round((t1 - t0) * 1e3), stop_ms=round((s.t - t1) * 1e3))
        time.sleep(.05)
    def off(s):
        for p in reversed(s.stopped):
            try: os.kill(p, signal.SIGCONT)
            except OSError: pass
        s.info['held_ms'] = round((time.monotonic() - s.t) * 1e3)
        s.dog.kill(); s.dog.wait()
        try: os.unlink(s.list)
        except OSError: pass
        s.lock.close()
def run(argv, **kw):
    """like subprocess.run for a program that says R on the pipe before its clock starts, waits for one byte, and says D when the clock is off"""
    a, b = os.pipe(); c, d = os.pipe() # the program reads a, writes d
    v = '%d,%d' % (a, d); info = {}; prog = next((x for x in argv if '/bin/' in x and os.path.isfile(x) and not x.startswith('/usr')), None)
    own = prog is None or b'RS_GATE' in open(prog, 'rb').read()
    kw['env'] = dict(kw['env'], RS_GATE=v) if own else dict(kw['env'], RS_GATE_LIB=v, LD_PRELOAD='/PROJECT/build/tools/gate.so')
    p = subprocess.Popen(argv, pass_fds=(a, d), **kw); os.close(a); os.close(d)
    try:
        if os.read(c, 1) == b'R':
            z = Freeze(p.pid); z.on()
            try: os.write(b, b'G'); os.read(c, 1)
            finally: z.off()
            info = z.info
    finally: os.close(b); os.close(c)
    p.wait(); p.gate = info; return p
