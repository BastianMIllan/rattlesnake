#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Makes one window: the N slots behind a public full snapshot, with every receipt and with every account that they can touch.

  hour.py ARCHIVE N OUT [WORK] [--closed] [--keep] [--until=STEP]
  hour.py compare OUT LIST

ARCHIVE   name of a full snapshot on snapshots.vx.tools, snapshot-SLOT-HASH.tar.zst (the newest ones: https://snapshots.vx.tools/v1/status)
N         number of slots, 16384 for an hour; the whole window must lie in one epoch whose block archive is complete on files.old-faithful.net
OUT       folder of the result, described in FORMAT.md
WORK      folder for everything in between, default OUT.work; its *.log hold what the steps say
--closed  the window is for a later test: it gets a file SEALED at the start, and no program here says anything about its content
--keep    keep the pieces (WORK/chunks, WORK/snap); without it they are deleted when the finished window has been checked
compare   compares the files of OUT with a published list in the form of sha256sum; all but window.json and parent/metadata-only, which depend on the
          version of zstd

Steps: index head parent blocks assemble want snapshot accounts window check sums clean. A step whose result is there is left out, so the same
command goes on after a stop. At the end OUT has SHA256SUMS and is read-only. Everything comes from free public servers, no key is needed."""
import glob, hashlib, json, os, re, shutil, struct, subprocess, sys, time

from common import HERE, HOURTOOL, REREAD, places

opt = [a for a in sys.argv[1:] if a.startswith("--")]
arg = [a for a in sys.argv[1:] if not a.startswith("--")]
PARTS = 128


def sha(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        while b := f.read(1 << 24):
            h.update(b)
    return h.hexdigest()


def compare(out, listing):
    """Two files are left out. The archive in parent/metadata-only is packed here, and another version of zstd gives other bytes; what it holds stands in
    parent/ as well. window.json has the sum of that archive in it; everything else in it is counted from the files that are compared."""
    bad = n = 0
    for l in open(listing):
        want, name = l.rstrip("\n").split("  ", 1)
        name = os.path.normpath(name)
        f = os.path.join(out, name)
        if "metadata-only" in name or name == "window.json":
            continue
        n += 1
        if not os.path.exists(f) or sha(f) != want:
            bad += 1
            print("missing  " if not os.path.exists(f) else "DIFFERENT", name)
    print("files compared", n, "different or missing", bad, "(window.json and parent/metadata-only are not compared)")
    return bad


if len(arg) == 3 and arg[0] == "compare":
    sys.exit(compare(arg[1], arg[2]) > 0)
if len(arg) not in (3, 4):
    sys.exit(__doc__)
ARCHIVE, N, OUT = arg[0], int(arg[1]), os.path.abspath(arg[2])
WORK = os.path.abspath(arg[3]) if len(arg) > 3 else OUT + ".work"
m = re.fullmatch(r"snapshot-(\d+)-[1-9A-HJ-NP-Za-km-z]{43,44}\.tar\.zst", ARCHIVE)
if not m:
    sys.exit("not the name of a full snapshot: " + ARCHIVE)
P = int(m[1])
EPOCH = P // 432000
if P % 432000 < 300 or (P + N) // 432000 != EPOCH:
    sys.exit("the 300 slots before the snapshot and the %d slots behind it must lie in one epoch" % N)
if os.path.exists(OUT + "/SHA256SUMS"):
    sys.exit("this window is finished")
UNTIL = next((o.split("=", 1)[1] for o in opt if o.startswith("--until=")), None)


def say(*a):
    print(time.strftime("%H:%M:%S"), *a, flush=True)


def there(*names):
    return all(os.path.exists(n) for n in names)


def run(log, *cmd, ok=(0,)):
    """Runs a step; what it says goes into WORK/LOG.log."""
    with open("%s/%s.log" % (WORK, log), "a") as f:
        r = subprocess.run([str(c) for c in cmd], stdout=f, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    if r.returncode not in ok:
        sys.exit("%s: exit %d, see %s/%s.log" % (log, r.returncode, WORK, log))


def script(name, *a):
    return [sys.executable, "-B", HERE + "/" + name, *a]


def again(log, name, finished, *cmd):
    """A long transfer is started again until everything is there: the servers and the line may break it off."""
    for n in range(20):
        if finished():
            return
        # Linux in a virtual machine: its disk grows inside of the one of the host
        for d in (OUT, WORK):
            if shutil.disk_usage(d).free < 20 << 30:
                sys.exit("less than 20 GB free on %s: stopped" % d)
        say(name, "start %d" % (n + 1))
        run(log, *cmd, ok=range(-64, 256))
        time.sleep(5)
    sys.exit("%s: twenty starts and still not finished, see %s/%s.log" % (name, WORK, log))


def index():
    """Where every block lies in the archive, from 300 slots before the snapshot on."""
    f = HERE + "/../work/slot-ranges-%d.raw" % P
    if not there(f) or os.path.getsize(f) < 12 * (300 + N + 1):
        os.makedirs(HERE + "/../work", exist_ok=True)
        with open(f + ".part", "wb") as o:
            for x in places(P - 300, 300 + N + 1):
                o.write(struct.pack("<QI", *x))
        os.replace(f + ".part", f)
    rows = list(struct.iter_unpack("<QI", open(f, "rb").read()))[300 : 300 + N + 1]
    if rows[0][1] == 0:
        sys.exit("the archive has no block for the slot of the snapshot")
    size = sum(x[1] for x in rows) / 1e9
    say("to download: %.1f GB of blocks and the snapshot (about 127 GB, read once, not stored)" % size)
    say("room needed: about %.0f GB while it runs, about %.0f GB for the result" % (6 + 0.7 * size, 2 + 0.2 * size))


def head():
    """Bank fields, status cache and leader schedule: the first files of the snapshot archive."""
    if not there(OUT + "/parent/parent.json"):
        import carlib

        run("head", sys.executable, "-B", os.path.dirname(carlib.__file__) + "/collect.py", "head", "-p", P, "--name", ARCHIVE, "--out", WORK + "/head", "--go")
        shutil.rmtree(OUT + "/parent.new", ignore_errors=True)
        shutil.copytree(WORK + "/head/%d/parent" % P, OUT + "/parent.new")
        os.rename(OUT + "/parent.new", OUT + "/parent")
    if not there(OUT + "/parent/mainnet-rank-map-%d.json" % EPOCH):
        run("head", *script("rankmap.py", OUT, EPOCH))


def parent():
    run("parent", *script("parenthash.py", OUT + "/parent"))


def blocks():
    if not there(WORK + "/blocks.json"):
        os.makedirs(WORK + "/chunks", exist_ok=True)
        pieces = ["%s/chunks/c%d.json" % (WORK, s) for s in [P] + list(range(P + 1, P + N + 1, 32))]
        again("fetch", "blocks", lambda: there(*pieces), *script("fetch.py", P, N, WORK + "/chunks", 14))


def assemble():
    if not there(WORK + "/blocks.json", OUT + "/slots.idx", OUT + "/blocks.bin", OUT + "/receipts.bin"):
        run("assemble", HOURTOOL, "assemble", OUT, WORK + "/chunks", P, N)


def want():
    """The accounts to look for: every address of the blocks and receipts, the ProgramData address of each, and what a bank uses on its own."""
    if not there(WORK + "/want.bin"):
        run("want", *script("fixed.py", OUT + "/parent", EPOCH, WORK + "/fixed.json"))
        run("want", HOURTOOL, "want", WORK + "/uses.bin", WORK + "/fixed.json", WORK + "/want.bin")


def snapshot():
    if there(WORK + "/accounts.json"):
        return
    p = json.load(open(OUT + "/parent/parent.json"))
    parts = ["%s/snap/part-%d.json" % (WORK, i) for i in range(PARTS)]
    again("snap", "snapshot", lambda: there(*parts), *script("snap.py", P, ARCHIVE, p["archive_size"], p["archive_etag"], WORK + "/want.bin", WORK + "/snap", PARTS, 24))
    run("parts", *script("parts.py", WORK + "/snap", PARTS))


def accounts():
    if not there(WORK + "/accounts.json", OUT + "/accounts.idx", OUT + "/accounts.bin"):
        run("accounts", HOURTOOL, "accounts", OUT, WORK + "/want.bin", WORK + "/uses.bin", P, P + N, *["%s/snap/part-%d.bin" % (WORK, i) for i in range(PARTS)])


def window():
    if not there(OUT + "/window.json"):
        run("finish", *script("finish.py", OUT, WORK))


def check():
    """The second reader: a program of its own, which reads the window as FORMAT.md describes it, and the accounts from the pieces once more."""
    for name, *a in (("reread", "check", OUT, "threads=6", "loaders=" + WORK + "/loaders.jsonl"), ("pieces", "pieces", OUT, WORK + "/snap", "parts=%d" % PARTS, "want=" + WORK + "/want.bin")):
        with open("%s/%s.log" % (WORK, name), "w") as f, open("%s/%s.err" % (WORK, name), "w") as e:
            r = subprocess.run([REREAD, *a], stdout=f, stderr=e)
        if r.returncode:
            sys.exit("the second reader is not content, see %s/%s.log" % (WORK, name))


def sums():
    names = sorted(os.path.relpath(os.path.join(r, x), OUT) for r, _, n in os.walk(OUT) for x in n if x != "SEALED")
    open(OUT + "/SHA256SUMS", "w").write("".join("%s  %s\n" % (sha(OUT + "/" + x), x) for x in names))
    for r, _, n in os.walk(OUT, topdown=False):
        for x in n + ["."]:
            q = os.path.join(r, x)
            os.chmod(q, os.stat(q).st_mode & ~0o222)


def clean():
    if "--keep" in opt:
        return
    for d, kinds in ((WORK + "/chunks", "*"), (WORK + "/snap", "part-*.bin"), (WORK + "/snap", "part-*.files")):
        # a link leads to pieces that belong to somebody else
        for f in [] if os.path.islink(d) else glob.glob(d + "/" + kinds):
            os.remove(f)


os.makedirs(OUT, exist_ok=True)
os.makedirs(WORK, exist_ok=True)
if "--closed" in opt:
    for d in (OUT, WORK):
        open(d + "/SEALED", "w").write("This window is for a later test. Nobody replays it or looks at its content before that.\n")
for step in (index, head, parent, blocks, assemble, want, snapshot, accounts, window, check, sums, clean):
    t = time.monotonic()
    step()
    say(step.__name__, "done, %.0f s" % (time.monotonic() - t))
    if step.__name__ == UNTIL:
        break
