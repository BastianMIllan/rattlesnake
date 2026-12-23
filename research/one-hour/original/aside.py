#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""aside.py FOLDER [FOLDER ...] : steps aside for timed runs. While the clock of a timed run is on, it pauses the jobs of these folders (started there, or with a
program or script that lies there) and what they have started, and lets them go on right afterwards. Whoever works in a folder starts it once, for his own folders only:

  setsid nohup python3 aside.py FOLDER > /dev/null 2>&1 < /dev/null &

quiet.py says in /dev/shm/PROJECT-clock-on that a clock is on, with its process and the time at which it is over in any case. If that process dies or takes
longer, the pause is over, too. `python3 aside.py` without a folder: is a clock on, and who has stepped aside?"""
import glob, os, signal, sys, time

CLOCK = '/dev/shm/PROJECT-clock-on'
NAMES = '/dev/shm/PROJECT-aside.%d'


def clock():
    """the runner whose clock is on, or None"""
    try:
        runner, end = open(CLOCK).read().split()
    except (OSError, ValueError):
        return None
    return int(runner) if time.time() < float(end) and os.path.exists('/proc/' + runner) else None


def table():
    """{process: (parent, state)} of this user"""
    out = {}
    for p in os.listdir('/proc'):
        if p.isdigit():
            try:
                if os.stat('/proc/' + p).st_uid == os.getuid():
                    text = open('/proc/%s/stat' % p).read()
                    f = text[text.rindex(')') + 2:].split()
                    out[int(p)] = (int(f[1]), f[0])
            except (OSError, ValueError):
                pass
    return out


def parents(p, processes):
    while p in processes and p != 1:
        yield p
        p = processes[p][0]


def belongs_to(folders, p, processes):
    """does this process, or one of its parents, work in one of the folders, or is its program or script from there?"""
    for q in parents(p, processes):
        places = []
        for link in ('cwd', 'exe'):
            try:
                places.append(os.readlink('/proc/%d/%s' % (q, link)))
            except OSError:
                pass
        try:
            places += open('/proc/%d/cmdline' % q).read().split('\0')[:3]
        except OSError:
            pass
        if any(d == f or d.startswith(f + '/') for d in places for f in folders):
            return True
    return False


def pause(folders, runner, paused):
    processes = table()
    keep = set(parents(runner, processes)) | set(parents(os.getpid(), processes))
    for p, (_, state) in processes.items():
        if p in keep or p in paused or state in 'TtZX' or runner in parents(p, processes):
            continue
        if belongs_to(folders, p, processes):
            try:
                os.kill(p, signal.SIGSTOP)
                paused.append(p)
            except OSError:
                pass


def go_on(paused):
    for p in reversed(paused):
        try:
            os.kill(p, signal.SIGCONT)
        except OSError:
            pass
    paused.clear()


def main(folders):
    paused, last, n = [], None, 0
    name = NAMES % os.getpid()
    for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(s, lambda *_: sys.exit())
    try:
        open(name, 'w').write(' '.join(folders))
        while True:
            runner = clock()
            if runner:
                # looking at all processes costs a few ms: only if a new one has started (the kernel counts them), and twice per second in any case
                newest = open('/proc/loadavg').read().split()[4]
                if newest != last or n % 10 == 0:
                    last = newest
                    pause(folders, runner, paused)
                n += 1
            elif paused:
                go_on(paused)
                last, n = None, 0
            time.sleep(.05)
    finally:
        go_on(paused)
        os.unlink(name)


if __name__ == '__main__':
    if len(sys.argv) > 1:
        main([os.path.realpath(f) for f in sys.argv[1:]])
    print('a clock is on: %s' % clock())
    for f in glob.glob('/dev/shm/PROJECT-aside.*'):
        if os.path.exists('/proc/' + f.rsplit('.', 1)[1]):
            print('steps aside:', open(f).read())
