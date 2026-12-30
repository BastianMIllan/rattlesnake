#!/usr/bin/env python3
"""Makes shots/: a picture of every screen (640x576, every dot four times, no smoothing), and shots/run/: one whole run, picture by picture.
Two screens can only come up when something is broken inside; for them a sabotaged copy of the ROM is made here, and it is checked
that the device stops and gives no signature."""
import json, os, shutil, subprocess, sys, tempfile
R = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); W = R + "/build"
sys.path[:0] = [R + "/check", W + "/ui", W + "/lean/test"]
import screen, demos, link, joined
from damage import load
from sol import *
ROM, GB = R + "/signer.gbc", W + "/tools/gb"; OUT = R + "/shots"
sym = {}
for l in open(R + "/signer.sym"):
    p = l.split()
    if len(p) >= 2 and ":" in p[0]: b, a = p[0].split(":"); sym[p[1]] = (int(b, 16), int(a, 16))
at = lambda n: sym[n][1] if sym[n][1] < 0x4000 else sym[n][0] * 0x4000 + sym[n][1] - 0x4000
T = tempfile.mkdtemp(dir="/dev/shm" if os.path.isdir("/dev/shm") else None); done = []

def run(keys, shots, frames, msg=None, raw=None, rom=ROM):
    """shots: (frame, name, words that must be on it)"""
    a = [GB, rom, "--sym", R + "/signer.sym", "--frames", str(frames), "--keys", ",".join(["60:START:5"] + keys), "--serial-out", T + "/so"]
    f = raw if raw is not None else link.frame(msg) if msg is not None else None
    if f is not None: open(T + "/si", "wb").write(bytes(joined.IDLE) + f + bytes(frames * 40)); a += ["--serial-in", T + "/si"]
    for n, name, _ in shots: a += ["--png", "%d:%s/%s.png" % (n, T, name)]
    r = subprocess.run(a, capture_output=True, text=True); assert r.returncode == 0 and "HW-WARNING" not in r.stderr, r.stderr
    for n, name, words in shots:
        t = [x[0] for x in screen.read(T + "/%s.png" % name)]; w = " ".join(" ".join(t).split())
        assert words in w, (name, words, t)
        screen.to_png(screen.pixels(T + "/%s.png" % name), 4, OUT + "/%s.png" % name); done.append((name, screen.pixels(T + "/%s.png" % name)))
    return open(T + "/so", "rb").read()

def main():
    shutil.rmtree(OUT, ignore_errors=True); os.makedirs(OUT)
    after = lambda f: 150 + (joined.IDLE + len(f)) // 34
    run([], [(50, "01-title", "TEST KEY PRESS START"), (100, "02-choose", "CHOOSE")], 101)
    m = demos.sol; big = open(W + "/ui/demos/big.bin", "rb").read() if os.path.exists(W + "/ui/demos/big.bin") else demos.build(None, [demos.transfer("friend", 7), (demos.MEMO, [], bytes(33 + i % 90 for i in range(3000)))])
    run([], [(215, "03-link-receiving", "RECEIVING")], 216, msg=big)
    f = bytearray(link.frame(m)); f[60] ^= 4
    run([], [(after(f) + 60, "04-link-error-checksum", "LINK ERROR")], after(f) + 61, raw=bytes(f))
    run([], [(after(b"") + 60, "05-link-error-length", "THE LENGTH MUST BE")], after(b"") + 61, raw=b"RTX1\x00\x00")
    run(["100:A:5"], [(104, "06-reading", "ONE MOMENT")], 105)
    for i, (name, m) in enumerate(demos.DEMOS[:5]):            # every page of every demo
        d = T + "/x"; os.makedirs(d, exist_ok=True); rows = joined.lean(m, d)[1]; pages = max(0, -(-(len(rows) - 15) // 14)) + 1; t0 = 220 + 12*i
        run(["%d:DOWN:4" % (90 + 12*k) for k in range(i)] + ["%d:A:5" % (100 + 12*i)] + ["%d:RIGHT:4" % (t0 + 60*p) for p in range(pages - 1)],
            [(t0 - 2 + 60*p, "1%d-demo%d-page%d" % (i + 1, i + 1, p + 1), "TEST KEY") for p in range(pages)], t0 + 60*pages)
        if i == 0:
            e = t0 + 60*pages; k = ["100:A:5"] + ["%d:RIGHT:4" % (t0 + 60*p) for p in range(pages - 1)]
            run(k + ["%d:A:130" % e], [(e + 70, "20-hold-a", "READ ALL"), (e + 125 + 90, "21-signing-1", "SIGNING"), (e + 125 + 200, "21-signing-2", "SIGNING"), (e + 700, "22-signed", "SIGNED.")], e + 701)
            run(k + ["%d:B:5" % e], [(e + 20, "23-refused-by-the-person", "YOU SAID NO.")], e + 21)
    run(["%d:DOWN:4" % (90 + 12*k) for k in range(5)] + ["160:A:5"], [(230, "30-demo6-broken-message", "MORE BYTES STAND")], 231)
    # every reason for a refusal, each with a message that has just this fault
    bh = bytes(range(32)); k = [bytes([i]) * 32 for i in range(1, 9)]; hd = lambda a, b, c, *ks: bytes([a, b, c, len(ks)]) + b"".join(ks) + bh
    v1 = lambda mask: b"\x81\x01\x00\x01" + mask.to_bytes(4, "little") + bh + bytes([1, 2]) + k[0] + k[1] + bytes([1, 0, 0, 0])
    tab = lambda w, r: k[5] + cu16(w) + bytes(w) + cu16(r) + bytes(r)
    faults = {1: demos.sol[:-3], 2: bytes([1, 0, 1]) + b"\x82\x00" + demos.sol[4:], 3: b"\x82" + demos.sol, 4: demos.sol + b"\0", 5: b"\x01\x01" + demos.sol[2:],
              6: hd(1, 0, 1, k[0], k[1]) + bytes([1, 7, 0, 0]), 7: hd(1, 0, 1, k[0], k[1]) + bytes([1, 1, 1, 9, 0]), 8: v1(64), 10: b"\x80" + hd(1, 0, 1, k[0], k[1]) + b"\0\x01" + tab(0, 0),
              11: b"\x80" + hd(1, 0, 1, k[0], k[1]) + b"\0\x01" + tab(200, 60)}
    for c, x in faults.items():
        so = run([], [(after(link.frame(x)) + 300, "31-refused-code%02d" % c, "CODE %d" % c)], after(link.frame(x)) + 500, msg=x); assert link.answer(so) == (2, c, TEST_PUB, bytes(64)), c
    other = load(R + "/check/real90.bin")[3]; d = T + "/x"; n = len(joined.lean(other, d)[1]); e = after(other) + 300
    run(["%d:RIGHT:%d" % (e, 900)], [(e + 1000, "32-not-a-signer", "NOT A SIGNER")], e + 1001, msg=other)
    # sabotage: the signer's key is not the one that the screen promises; the message changes after it was shown
    other = bytes([TEST_PUB[0] ^ 1]) + TEST_PUB[1:]; r = bytearray(open(ROM, "rb").read()); p = at("TestPublicKey"); assert r[p:p+32] == TEST_PUB; r[p:p+32] = other; open(T + "/bad.gbc", "wb").write(r)
    m = demos.sol.replace(TEST_PUB, other); t0 = after(link.frame(m)) + 300; k = ["%d:RIGHT:60" % t0, "%d:A:130" % (t0 + 100)]
    so = run(k, [(t0 + 900, "40-stopped-wrong-key", "SIGNATURE DROPPED.")], t0 + 1200, msg=m, rom=T + "/bad.gbc"); assert link.answer(so) == (2, 253, other, bytes(64)), link.answer(so)
    m = demos.sol
    r = bytearray(open(ROM, "rb").read()); s = at("SignIt"); free = 9 * 0x4000 - 64; assert r[s] == 0xCD and not any(r[free:free+64])
    cls = r[s+1:s+3]; code = bytes([0x3E, 1, 0xE0, 0x70, 0x21, 0x40, 0xD0, 0x34, 0x3E, 5, 0xE0, 0x70, 0xC3]) + cls; r[free:free+len(code)] = code; r[s+1:s+3] = (0x8000 - 64).to_bytes(2, "little"); open(T + "/bad.gbc", "wb").write(r)
    so = run(k, [(t0 + 900, "41-stopped-message-changed", "THE ONE THAT WAS SHOWN. NOT SIGNED.")], t0 + 1200, msg=m, rom=T + "/bad.gbc"); assert link.answer(so) == (2, 254, TEST_PUB, bytes(64)), link.answer(so)
    # one whole run, demo 1, every picture from the title to the signature
    d = T + "/run"; os.makedirs(d); os.makedirs(OUT + "/run"); rows = joined.lean(demos.sol, T)[1]; pages = max(0, -(-(len(rows) - 15) // 14)) + 1
    K = [(150, "START", 6), (270, "A", 6)] + [(450 + 170*p, "RIGHT", 6) for p in range(pages - 1)]; hold = 450 + 170*(pages - 1); K.append((hold, "A", 126)); end = hold + 125 + 290 + 300
    subprocess.run([GB, ROM, "--frames", str(end), "--keys", ",".join("%d:%s:%d" % x for x in K), "--png-every", "1:" + d + "/f"], check=True, capture_output=True)
    first = next(i for i in range(1, end) if screen.read(d + "/f%06d.png" % i)[17][0] == "TEST KEY PRESS START"); n = 0
    for i in range(first, end + 1): n += 1; screen.to_png(screen.pixels(d + "/f%06d.png" % i), 4, OUT + "/run/%04d.png" % n)
    json.dump({"what": "one whole run of signer.gbc, demo 1 (SEND 1.5 SOL), from the title to the signature", "pictures": n, "pictures per second": 59.7275, "size": "640x576, every dot 4x4",
        "buttons": [{"picture": f - first + 1, "button": b, "held for pictures": l} for f, b, l in K]}, open(OUT + "/run/buttons.json", "w"), indent=1)
    # overview: all screens, every dot once... twice
    cols = 6; lines = []; P = [p for _, p in done]; gap = bytes(3 * 6)
    for i in range(0, len(P), cols):
        for y in range(144): lines.append(gap.join(P[i+j][y] if i + j < len(P) else bytes(480) for j in range(cols)))
        lines += [bytes(len(lines[0]))] * 6
    import struct, zlib
    ch = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    open(OUT + "/overview.png", "wb").write(b"\x89PNG\r\n\x1a\n" + ch(b"IHDR", struct.pack(">IIBBBBB", len(lines[0]) // 3, len(lines), 8, 2, 0, 0, 0)) + ch(b"IDAT", zlib.compress(b"".join(b"\0" + l for l in lines), 9)) + ch(b"IEND", b""))
    shutil.rmtree(T); print(len(done), "screens and a run of", n, "pictures in", OUT); print(" ".join(x for x, _ in done))
main()
