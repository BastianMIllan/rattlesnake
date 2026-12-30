#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""start.py PROGRAM ARGUMENTS : lets a replay load everything, writes once to the free memory of the system, and only then lets the clock start

Under WSL Linux gives memory that nobody uses back to Windows. When a program needs it again, Windows has to find it, and that took up to 30 % of the speed in the
first ten seconds of our runs. So the replay waits at the start (RS_GATE), eight processes write to every page of the free memory, at most 16 GB, and end. Then
the clock starts. It's done for both programs, and on a system without WSL it changes nothing."""
import mmap, os, subprocess, sys

wait, go = os.pipe()
ready, done = os.pipe()
program = subprocess.Popen(sys.argv[1:], pass_fds=(wait, done), env=dict(os.environ, RS_GATE=f'{wait},{done}'))
os.close(wait)
os.close(done)
if os.read(ready, 1) == b'R':
    free = next(int(line.split()[1]) for line in open('/proc/meminfo') if line.startswith('MemFree')) << 10
    part = max(min(free - (3 << 30), 16 << 30), 0) // 8 & -(2 << 20)
    children = []
    for _ in range(8 if part else 0):
        if not (child := os.fork()):
            memory = mmap.mmap(-1, part)
            memory.madvise(mmap.MADV_HUGEPAGE)
            memory[::4096] = bytes(part // 4096)
            os._exit(0)
        children.append(child)
    for child in children:
        os.waitpid(child, 0)
    print(f'start: {8 * part >> 20} MB of memory are there, the clock starts', flush=True)
    os.write(go, b'G')
sys.exit(program.wait())
