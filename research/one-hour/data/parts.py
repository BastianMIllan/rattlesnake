#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Checks the finished parts of a snapshot pass: files whole, the parts join without a gap, no account file twice, first and last byte of the archive.

  parts.py SNAP_DIR [PARTS] [--drop]

--drop removes the mark of a part whose files are not whole, so that the pass reads it again."""
import json, os, struct, sys

D = sys.argv[1]
PARTS = next((int(a) for a in sys.argv[2:] if a.isdigit()), 128)
have, broken = {}, []
for i in range(PARTS):
    j = "%s/part-%d.json" % (D, i)
    if not os.path.exists(j):
        continue
    try:
        x = json.load(open(j))
        b, f = "%s/part-%d.bin" % (D, i), "%s/part-%d.files" % (D, i)
        ok = x["i"] == i and os.path.getsize(b) == x["bytes"] and os.path.getsize(f) == 48 * x["files"]
        # every row: slot, length, row as stored; the number of rows is the number of accounts found
        d, at, n = open(b, "rb").read(), 0, 0
        while ok and at < len(d):
            slot, size = struct.unpack_from("<QI", d, at)
            ok = 0 < slot and size >= 136 and struct.unpack_from("<Q", d, at + 20)[0] == size - 136
            at += 12 + size
            n += 1
        ok = ok and at == len(d) and n == x["found"]
        rows = list(struct.iter_unpack("<6Q", open(f, "rb").read()))
        ok = ok and sum(r[5] for r in rows) == x["records"]
    except (ValueError, OSError, struct.error, KeyError):
        ok = False
    if ok:
        have[i] = (x, rows)
    else:
        broken.append(i)
        if "--drop" in sys.argv:
            for e in ("json", "bin", "files"):
                if os.path.exists("%s/part-%d.%s" % (D, i, e)):
                    os.remove("%s/part-%d.%s" % (D, i, e))
gaps = [i for i in have if i + 1 in have and have[i][0]["over"] != have[i + 1][0]["first"]]
names = [(r[0], r[1]) for x, rows in have.values() for r in rows]
print("parts whole", len(have), "broken", broken, "gaps behind parts", gaps)
twice = sum(x["twice_in_one_slot"] for x, _ in have.values())
ok = not broken and not gaps and not twice and len(names) == len(set(names))
print("files", len(names), "different", len(set(names)), "records", sum(x["records"] for x, _ in have.values()), "accounts kept", sum(x["found"] for x, _ in have.values()),
      "bytes", sum(x["bytes"] for x, _ in have.values()), "twice in one slot", twice)
if len(have) == PARTS:
    ends = [have[i][0]["end"] for i in range(PARTS)]
    print("first byte", have[0][0]["first"], "last part ends with:", ends[-1], "others:", sorted(set(ends[:-1])))
    ok = ok and have[0][0]["first"] == 0 and ends[-1] == "end of archive" and set(ends[:-1]) == {"handed over"}
sys.exit(not ok)
