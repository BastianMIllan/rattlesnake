#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""One pass over a public snapshot archive in many parts; hourtool keeps the accounts of the list.

  snap.py P ARCHIVE SIZE ETAG WANT OUT [parts] [connections]

Can be started again: finished parts are left alone. A broken connection goes on at the same byte."""
import http.client, json, os, queue, subprocess, sys, threading, time

from common import HOURTOOL, SNAPSHOTS as HOST

P, NAME, SIZE, ETAG, WANT, OUT = int(sys.argv[1]), sys.argv[2], int(sys.argv[3]), sys.argv[4], sys.argv[5], sys.argv[6]
PARTS = int(sys.argv[7]) if len(sys.argv) > 7 else 128
K = min(24, int(sys.argv[8]) if len(sys.argv) > 8 else 24)
if ETAG[0] != '"':
    ETAG = '"%s"' % ETAG
os.makedirs(OUT, exist_ok=True)
lock = threading.Lock()
log = open(OUT + "/requests.jsonl", "a")
done = [0]
pause = [0.0]
stop = []
state = {}
t0 = time.monotonic()


def note(**k):
    with lock:
        log.write(json.dumps(dict(t=round(time.time(), 3), **k)) + "\n")
        log.flush()


tool = subprocess.Popen([HOURTOOL, "scan", WANT, str(P), OUT], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
print(tool.stdout.readline().strip(), "accounts on the list", flush=True)
answers = threading.Condition()


def listen():
    for l in tool.stdout:
        w = l.split(None, 2)
        with answers:
            state[int(w[1])] = l.strip()
            answers.notify_all()


threading.Thread(target=listen, daemon=True).start()
todo = queue.Queue()
ONLY = os.environ.get("ONLY")  # for tests: numbers of the parts, with commas
for i in map(int, ONLY.split(",")) if ONLY else range(PARTS):
    if not os.path.exists("%s/part-%d.json" % (OUT, i)):
        todo.put(i)
left = todo.qsize()
print("parts", PARTS, "to do", left, "connections", K, flush=True)


def work(me):
    c = r = None
    while not stop:
        try:
            i = todo.get_nowait()
        except queue.Empty:
            return
        a, b = SIZE * i // PARTS, SIZE * (i + 1) // PARTS
        pipe = "/dev/shm/hour-%d-pipe-%d" % (P, i)
        if os.path.exists(pipe):
            os.unlink(pipe)
        os.mkfifo(pipe)
        with lock:
            tool.stdin.write("%d %d %d %d %s\n" % (i, a, b, SIZE, pipe))
            tool.stdin.flush()
        f = os.open(pipe, os.O_WRONLY)
        os.unlink(pipe)
        at, fails, over = a, 0, False
        while at < SIZE and not over and not stop:
            try:
                time.sleep(pause[0])
                if c is None:
                    c = http.client.HTTPSConnection(HOST, timeout=60)
                hi = min(SIZE, max(b, at) + (48 << 20))  # what is not needed behind the end of the part is not read
                note(part=i, range=[at, hi - 1], fails=fails)
                c.request("GET", "/" + NAME, headers={"User-Agent": "range-reader/1", "Range": "bytes=%d-%d" % (at, hi - 1)})
                r = c.getresponse()
                if r.status != 206 or r.getheader("etag") != ETAG:
                    if r.status in (429, 500, 502, 503, 504, 520, 521, 522, 523, 524):
                        raise OSError("HTTP %d" % r.status)
                    stop.append("archive changed or gone: HTTP %d %s" % (r.status, r.getheader("etag")))
                    break
                while at < hi:
                    x = r.read(min(1 << 20, hi - at))
                    if not x:
                        raise OSError("connection ended")
                    with lock:
                        done[0] += len(x)
                    v = memoryview(x)
                    try:
                        while v:
                            v = v[os.write(f, v) :]
                    except BrokenPipeError:
                        over = True
                        break
                    at += len(x)
                    fails = 0
            except (OSError, http.client.HTTPException) as e:
                fails += 1
                note(part=i, failed=str(e) or type(e).__name__, at=at)
                pause[0] = min(3.0, pause[0] + 0.05)
                if fails > 60:
                    stop.append("part %d: too many broken connections" % i)
                    break
                time.sleep(min(60, 2 * fails))
                over = False
            if over or fails:
                if c:
                    c.close()
                c = None
        os.close(f)
        with answers:
            while i not in state and not stop:
                answers.wait(5)
        if not state.get(i, "").startswith("done"):
            print("PROBLEM", state.get(i), flush=True)


ts = [threading.Thread(target=work, args=(i,)) for i in range(K)]
for t in ts:
    t.start()
    time.sleep(0.2)
last = (time.monotonic(), 0)
while any(t.is_alive() for t in ts):
    time.sleep(20)
    now = (time.monotonic(), done[0])
    ready = sum(v.startswith("done") for v in state.values())
    print("%6.0f s  %7.2f GB  %5.1f MB/s  parts ready %d of %d  pause %.2f" % (now[0] - t0, now[1] / 1e9, (now[1] - last[1]) / (now[0] - last[0]) / 1e6, PARTS - left + ready, PARTS, pause[0]), flush=True)
    last = now
tool.stdin.close()
tool.wait()
print("STOPPED " + "; ".join(stop) if stop else "finished", "missing parts", [i for i in range(PARTS) if not os.path.exists("%s/part-%d.json" % (OUT, i))][:40], flush=True)
