#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Reads the blocks of an hour from the public block archive in ranges and hands every piece to hourtool.

  fetch.py P N OUT [connections]     slots P to P+N, pieces to OUT; can be started again, finished pieces are left alone

Nothing of the archive is kept: a piece lies in /dev/shm until hourtool has checked it and written the compact form."""
import http.client, json, os, queue, shutil, struct, subprocess, sys, threading, time

from common import BLOCKS as HOST, HERE, HOURTOOL as TOOL

P, N, OUT = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3]
K = min(24, int(sys.argv[4]) if len(sys.argv) > 4 else 20)
STEP = 32
EPOCH = P // 432000
RANGES = HERE + "/../work/slot-ranges-%d.raw" % P
BASE = P - 300
SHM = "/dev/shm/hour-%d-" % P
rows = list(struct.iter_unpack("<QI", open(RANGES, "rb").read()))
place = lambda s: rows[s - BASE]
os.makedirs(OUT, exist_ok=True)
lock = threading.Lock()
log = open(OUT + "/../requests.jsonl", "a")
cpu = threading.Semaphore(5)
stop = []
done = [0]
pause = [0.0]
t0 = time.monotonic()


def note(**k):
    with lock:
        log.write(json.dumps(dict(t=round(time.time(), 3), **k)) + "\n")
        log.flush()


def connect():
    return http.client.HTTPSConnection(HOST, timeout=60)


def head():
    c = connect()
    c.request("HEAD", "/%d/epoch-%d.car" % (EPOCH, EPOCH), headers={"User-Agent": "range-reader/1"})
    r = c.getresponse()
    r.read()
    assert r.status == 200, "HTTP %d" % r.status
    note(method="HEAD", etag=r.getheader("etag"), size=r.getheader("content-length"))
    return r.getheader("etag")


ETAG = head()
todo = queue.Queue()
total = 0
pieces = [(P, P)] + [(s, min(s + STEP - 1, P + N)) for s in range(P + 1, P + N + 1, STEP)]
for a, b in pieces:
    if not os.path.exists("%s/c%d.json" % (OUT, a)):
        todo.put((a, b))
        total += sum(place(s)[1] for s in range(a, b + 1))
print("pieces", len(pieces), "to do", todo.qsize(), "%.2f GB" % (total / 1e9), "connections", K, flush=True)


def work():
    c = None
    while not stop:
        try:
            a, b = todo.get_nowait()
        except queue.Empty:
            return
        live = [s for s in range(a, b + 1) if place(s)[1]]
        # the index gives a skipped slot no place
        lo = place(live[0])[0] if live else 0
        hi = place(live[-1])[0] + place(live[-1])[1] if live else 0
        f = SHM + "%d.car" % a
        for n in range(12):
            if stop:
                return
            if not live:
                open(f, "wb").close()
                break
            try:
                time.sleep(pause[0])
                c = c or connect()
                note(range=[lo, hi - 1], slots=[a, b], attempt=n)
                c.request("GET", "/%d/epoch-%d.car" % (EPOCH, EPOCH), headers={"User-Agent": "range-reader/1", "Range": "bytes=%d-%d" % (lo, hi - 1)})
                r = c.getresponse()
                if r.status != 206:
                    r.read(1 << 16)
                    raise OSError("HTTP %d" % r.status)
                if r.getheader("etag") != ETAG:
                    stop.append("the archive on the server changed")
                    return
                got = 0
                with open(f, "wb") as o:
                    while got < hi - lo:
                        x = r.read(min(1 << 20, hi - lo - got))
                        if not x:
                            raise OSError("connection ended")
                        o.write(x)
                        got += len(x)
                        with lock:
                            done[0] += len(x)
                break
            except (OSError, http.client.HTTPException) as e:
                note(slots=[a, b], failed=str(e) or type(e).__name__)
                if c:
                    c.close()
                c = None
                pause[0] = min(5.0, pause[0] + 0.2)  # slower for everybody after an error
                time.sleep(min(60, 3 * (n + 1)))
        else:
            stop.append("piece %d: twelve attempts failed" % a)
            return
        with cpu:
            x = subprocess.run([TOOL, "chunk", f, RANGES, str(BASE), str(a), str(b), "%s/c%d" % (OUT, a)], capture_output=True, text=True)
        if x.returncode:
            note(slots=[a, b], tool=x.returncode, out=(x.stdout + x.stderr)[-3000:])
            print("PROBLEM in piece", a, (x.stdout + x.stderr)[-600:], flush=True)
            shutil.move(f, "%s/bad-%d.car" % (OUT, a))
        else:
            os.remove(f)


ts = [threading.Thread(target=work) for _ in range(K)]
for t in ts:
    t.start()
    time.sleep(0.15)
last = (time.monotonic(), 0)
while any(t.is_alive() for t in ts):
    time.sleep(10)
    now = (time.monotonic(), done[0])
    print("%5.0f s  %6.2f of %.2f GB  %5.1f MB/s  pieces left %d  pause %.1f" % (now[0] - t0, now[1] / 1e9, total / 1e9, (now[1] - last[1]) / (now[0] - last[0]) / 1e6, todo.qsize(), pause[0]), flush=True)
    last = now
print("STOPPED " + "; ".join(stop) if stop else "finished", "missing", [a for a, b in pieces if not os.path.exists("%s/c%d.json" % (OUT, a))][:20], flush=True)
