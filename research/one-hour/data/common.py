# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""What the programs of this folder share: where the others lie, and a careful request for something small.

  BLOCKS_TOOLS=DIR   folder of collect.py and carlib.py          BIN=DIR   folder of the built programs hourtool and reread, as in setup.sh"""
import http.client, os, sys, time

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, next((d for d in (os.environ.get("BLOCKS_TOOLS"), HERE + "/../../block-race/blocks") if d and os.path.exists(d + "/carlib.py")), HERE))
BLOCKS, SNAPSHOTS = "files.old-faithful.net", "snapshots.vx.tools"


def program(name):
    return (os.environ.get("BIN") or HERE + "/../bin") + "/" + name


HOURTOOL, REREAD = program("hourtool"), program("reread")


def request(host, path, first=None, size=None, method="GET"):
    """Headers and body. The servers are free ones: when one says that it is too much (429) or stumbles, wait and ask again."""
    h = {"User-Agent": "range-reader/1"}
    if first is not None:
        h["Range"] = "bytes=%d-%d" % (first, first + size - 1)
    for n in range(8):
        try:
            c = http.client.HTTPSConnection(host, timeout=60)
            c.request(method, path, headers=h)
            r = c.getresponse()
            b = r.read()
            if r.status == (206 if size else 200) and (not size or len(b) == size):
                return {k.lower(): v for k, v in r.getheaders()}, b
            why = "HTTP %d, %d bytes" % (r.status, len(b))
            if r.status not in (206, 429, 500, 502, 503, 504, 520, 521, 522, 523, 524):
                break
        except (OSError, http.client.HTTPException) as e:
            why = str(e) or type(e).__name__
        time.sleep(3 * (n + 1))
    sys.exit("%s%s: %s" % (host, path, why))


def places(slot, count):
    """Where blocks lie in the archive of their epoch: offset and length per slot, 0 and 0 for a skipped slot."""
    import struct

    e = slot // 432000
    if (slot + count - 1) // 432000 != e:
        sys.exit("slots %d to %d do not lie in one epoch" % (slot, slot + count - 1))
    return list(struct.iter_unpack("<QI", request(BLOCKS, "/%d/epoch-%d-slot-ranges.raw" % (e, e), 12 * (slot % 432000), 12 * count)[1]))
