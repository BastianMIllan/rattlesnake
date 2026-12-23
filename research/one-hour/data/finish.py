#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Writes window.json: counts, where everything comes from, SHA-256 of every file.   finish.py DIR WORK [note]"""
import hashlib, json, os, sys

D, W = sys.argv[1], sys.argv[2]


def sha(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        while b := f.read(1 << 24):
            h.update(b)
    return h.hexdigest()


b = json.load(open(W + "/blocks.json"))
a = json.load(open(W + "/accounts.json"))
p = json.load(open(D + "/parent/parent.json"))
# the archive of the blocks says what every account had before its first use; the snapshot must say the same
if a["first_balances_that_differ"]:
    sys.exit("the first balance of %d accounts is not the one of the snapshot, see %s/accounts.json" % (len(a["first_balances_that_differ"]), W))
p.pop("leaders", None)
files = {}
for r, inside, n in os.walk(D):
    # a window inside of this one has a list of its own
    inside[:] = sorted(d for d in inside if not os.path.exists(os.path.join(r, d, "window.json")))
    for x in sorted(n):
        q = os.path.relpath(os.path.join(r, x), D)
        if q not in ("window.json", "SHA256SUMS", "SEALED") and not q.endswith(".part"):
            files[q] = sha(os.path.join(r, x))
for k, v in list(b["sha256"].items()) + list(a["sha256"].items()):
    assert files[k] == v, k
w = dict(
    format=3,
    parent=p,
    # mainnet-beta since its last restart; part of every message that validators sign, so a wrong one fails with the first certificate
    shred_version=50093,
    epoch=p["epoch"],
    slots=b["slots"],
    produced=b["produced"],
    skipped=b["skipped"],
    totals={k: b[k] for k in ("transactions", "failed", "signatures", "units", "entries", "bytes_of_blocks", "leaders", "logs_cut", "transaction_versions")},
    accounts={k: a[k] for k in ("present", "absent", "bytes", "programs", "program_data_bytes")},
    sources=dict(
        blocks="files.old-faithful.net/%d/epoch-%d.car: every object has the content id it is stored under; entries, hash chain, signatures, block id and height chains checked" % (p["epoch"], p["epoch"]),
        receipts="the same archive (TransactionStatusMeta), made small as FORMAT.md says",
        accounts="snapshots.vx.tools/" + p["archive"] + ": the newest state of every account in the archive, one pass over all account files",
        parent="the first files of the same archive; schedule computed from its stakes; rank map from files.old-faithful.net",
    ),
    files=files,
)
if len(sys.argv) > 3:
    w["note"] = sys.argv[3]
t = D + "/window.json"
open(t + ".part", "w").write(json.dumps(w, indent=1) + "\n")
os.replace(t + ".part", t)
print("window.json", {k: v for k, v in w.items() if k in ("slots", "produced", "skipped", "totals", "accounts")}, len(files), "files")
