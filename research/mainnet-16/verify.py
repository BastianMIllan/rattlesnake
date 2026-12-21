#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Check the published records offline. This program never executes a transaction or calls RPC."""

import argparse
import base64
import csv
import gzip
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parent
DATA = ROOT / "data"
TIMING = ROOT / "timing"
SLOTS = range(483398302, 483398318)
ALPHABET = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
PIN = "5ac4cfbffbf8994f8edad5e6c8f136626241e351b90bd1aa2575ed67c797122c"


def check(value, message):
    if not value:
        raise ValueError(message)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def canonical(obj):
    return json.dumps(obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()


def read(path):
    raw = path.read_bytes()
    return raw if path.suffix == ".gz" else raw.replace(b"\r\n", b"\n")


def csv_rows(path):
    with path.open(encoding="ascii", newline="") as f:
        return list(csv.DictReader(f))


def integrity():
    manifest = read(ROOT / "SHA256SUMS")
    check(sha(manifest) == PIN, "Manifest changed")
    for line in manifest.decode("ascii").splitlines():
        digest, name = line.split("  ", 1)
        check(sha(read(ROOT / name)) == digest, f"File changed: {name}")


def decode(value, width):
    n = 0
    for c in value:
        n = 58 * n + ALPHABET.index(c)
    raw = bytes(len(value) - len(value.lstrip("1"))) + n.to_bytes((n.bit_length() + 7) // 8, "big")
    check(len(raw) == width, "Wrong base58 width")
    return raw


def root_hash(signatures):
    # Each leaf uses one signature, including the additional signers.
    nodes = [hashlib.sha256(b"\x00" + s).digest() for s in signatures]
    while len(nodes) > 1:
        if len(nodes) % 2:
            nodes.append(nodes[-1])
        nodes = [hashlib.sha256(b"\x01" + left + right).digest()
                 for left, right in zip(nodes[::2], nodes[1::2])]
    return nodes[0]


def check_poh(block, entries, signed):
    slot = block["slot"]
    previous = decode(block["previous_blockhash"], 32)
    offset = 0
    for i in range(block["entry_count"]):
        e = next(entries)
        n = int(e["transactions"])
        key = (int(e["slot"]), int(e["entry"]), int(e["first_index"]))
        check(key == (slot, i, offset) and 0 <= n <= len(signed) - offset, key)
        check(int(e["num_hashes"]) == 1 and (n == 0) == (i == block["entry_count"] - 1), key)
        signatures = [s for group in signed[offset:offset+n] for s in group]
        mixin = root_hash(signatures) if signatures else b""
        previous = hashlib.sha256(previous + mixin).digest()
        check(previous == decode(e["tip"], 32), f"PoH mismatch at {slot}, entry {i}")
        offset += n
    check(offset == len(signed) and previous == decode(block["blockhash"], 32), slot)


def verify_wire(wire, version, signatures, where):
    # Corpus-specific layouts. The complete wire digest must match before reaching here.
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
    from cryptography.exceptions import InvalidSignature
    count = len(signatures)
    check(0 < count < 128, where)
    if version == 1:
        check(wire[0] == 129 and wire[-64*count:] == b"".join(signatures), where)
        msg, offset = wire[:-64*count], 42
    else:
        check(wire[0] == count and wire[1:1+64*count] == b"".join(signatures), where)
        msg = wire[1+64*count:]
        check((version == 0 and msg[0] == 128) or (version == "legacy" and msg[0] < 128), where)
        offset = 5 if version == 0 else 4
    check(msg[0 if offset == 4 else 1] == count and count <= msg[offset-1] < 128, where)
    for j, signature in enumerate(signatures):
        start = offset + 32*j
        public = Ed25519PublicKey.from_public_bytes(msg[start:start+32])
        try:
            public.verify(signature, msg)
        except InvalidSignature as error:
            raise ValueError(f"Bad signature at {where}, signer {j}") from error


def rpc_rows(folder, b):
    if not folder:
        return None
    slot = b["slot"]
    contents = json.loads((folder / f"{slot}.json").read_bytes())
    block = contents.get("result", contents)
    check(isinstance(block, dict), f"Missing RPC result for {slot}")
    check(block["parentSlot"] == b["parent_slot"] and block["blockhash"] == b["blockhash"]
          and block["previousBlockhash"] == b["previous_blockhash"], f"RPC chain mismatch at {slot}")
    check(len(block["transactions"]) == b["transactions"], f"RPC count mismatch at {slot}")
    return block["transactions"]


def compare_rpc(t, row, message, signatures, ed25519):
    where = f"{row['slot']} transaction {row['index']}"
    tx, m = t["transaction"], t["meta"]
    check(t["version"] == message["version"], where + " version")
    if isinstance(tx, dict):
        check(not ed25519, "--ed25519 needs base64 transaction data")
        check(tx["signatures"] == message["signatures"], where + " signatures")
        check(sha(canonical(tx["message"])) == message["message_json_sha256"], where + " message")
    else:
        check(len(tx) == 2 and tx[1] == "base64", where + " expected json or base64")
        wire = base64.b64decode(tx[0], validate=True)
        check(sha(wire) == message["wire_sha256"], where + " wire mismatch")
        if ed25519:
            verify_wire(wire, t["version"], signatures, where)
    check(m["err"] == row["status"] and m["computeUnitsConsumed"] == row["cu"]
          and m["fee"] == row["fee"], where + " status, CU or fee")
    check(sha(canonical(m["logMessages"])) == row["log_sha256"], where + " logs")
    check(sha(canonical(m["innerInstructions"])) == row["inner_sha256"], where + " inner instructions")
    fields = "preBalances postBalances preTokenBalances postTokenBalances loadedAddresses returnData".split()
    check(sha(canonical({k: m.get(k) for k in fields})) == message["metadata_sha256"],
          where + " balances, loaded addresses or return data")


def check_launches(digests, bank_digest, blocks):
    audits = csv_rows(DATA / "launches.csv")
    runs = csv_rows(TIMING / "runs.csv")
    check(len(audits) == 195 and len(runs) == 180, "Launch counts")
    timed = iter(runs)
    for i, audit in enumerate(audits):
        tag = "C" + str(212 + i // 39)
        num = i % 39 + 1
        check((audit["experiment"], int(audit["run"])) == (tag, num), "Launch order")
        check(audit["bank_sha256"] == bank_digest, "Bank output digest")
        check(audit["receipts_sha256"] == digests[audit["arm"]], "Receipt digest")
        check(int(audit["observer"]) == int(num <= 3), "Observer label")
        if num <= 3:
            check(audit["arm"] == "CDF"[num-1] and int(audit["changed_vote_positions"]) > 0,
                  "Observer evidence")
        else:
            run = next(timed)
            check(all(run[k] == audit[k] for k in ("experiment", "run", "arm", "cpu", "archive",
                                                    "receipts_sha256")), "Launch link")
    for row in csv_rows(TIMING / "slots.csv"):
        b = blocks[int(row["slot"])]
        check(row["bank_hash"] == b["bank_hash"] and row["block_id"] == b["block_id"]
              and int(row["txns"]) == b["transactions"] and int(row["failures"]) == b["failures"],
              "Timing data and bank record differ")


def audit(folder, ed25519):
    blocks = json.loads(read(DATA / "blocks.json"))
    check([b["slot"] for b in blocks] == list(range(SLOTS.start - 1, SLOTS.stop)), "Window")
    banks = read(DATA / "bank.jsonl")
    records = list(map(json.loads, banks.splitlines()))
    check(len(records) == 16, "Bank count")
    entries = iter(csv_rows(DATA / "entries.csv"))
    labels = iter(csv_rows(TIMING / "cohorts.csv"))
    agave, hybrid, messages = [
        gzip.decompress(read(DATA / (name + ".jsonl.gz"))) for name in ("agave", "hybrid", "messages")
    ]
    digests = {"C": sha(agave), "D": sha(hybrid), "F": sha(hybrid)}
    check_launches(digests, sha(banks), {b["slot"]: b for b in blocks[1:]})
    a, h, info = [iter(map(json.loads, data.splitlines())) for data in (agave, hybrid, messages)]
    unique = set()
    total_signatures = failures = 0
    counts = [0] * 6
    for b in blocks:
        footer = bytes.fromhex(b["footer_hex"])
        check(decode(b["bank_hash"], 32) == footer[6:38], "Footer bank hash")
    for parent, b, bank in zip(blocks, blocks[1:], records):
        slot = b["slot"]
        header = bytes.fromhex(b["header_hex"])
        check(parent["slot"] == b["parent_slot"] == int.from_bytes(header[6:14], "little"), slot)
        check(decode(parent["block_id"], 32) == header[14:], f"Previous block ID {slot}")
        check(b["previous_blockhash"] == parent["blockhash"], f"Previous blockhash {slot}")
        check(bank["slot"] == slot and b["bank_hash"] == bank["actual"] == bank["expected"]
              and b["block_id"] == bank["block_id"] and bank["match"] is True
              and bank["receipt_mismatches"] == 0, f"Bank output {slot}")
        rpc = rpc_rows(folder, b)
        signed = []
        failed = 0
        for index in range(b["transactions"]):
            key = slot, index
            x, y, msg, label = next(a), next(h), next(info), next(labels)
            check(x.pop("counts") == [0]*6, key)
            routing = y.pop("counts")
            check(len(routing) == 6 and all(type(k) is int and k >= 0 for k in routing), key)
            counts = [u+v for u, v in zip(counts, routing)]
            check(x == y and (x["slot"], x["index"]) == (msg["slot"], msg["index"]) == key, key)
            check((int(label["slot"]), int(label["index"])) == key, key)
            check(x["diff"] == {} and x["committed"] is True and x["err"] == x["status"]
                  and x["cu"] == x["expected_cu"] and x["proxy_vote_input"] is False, key)
            check(routing[1] == routing[2] + routing[3], key)
            if label["cohort"] != "pump":
                check(bool(routing[1]) == (label["cohort"] == "leaf"), key)
            failed_tx = x["status"] is not None
            check(failed_tx == bool(int(label["failed"])), key)
            check(x["signature"] == msg["signatures"][0] and x["signature"] not in unique, key)
            unique.add(x["signature"])
            sigs = [decode(value, 64) for value in msg["signatures"]]
            check(sha(b"".join(sigs)) == x["id"], key)
            signed.append(sigs)
            failed += int(failed_tx)
            if rpc is not None:
                compare_rpc(rpc[index], x, msg, sigs, ed25519)
        n = sum(map(len, signed))
        failures += failed
        total_signatures += n
        check(n == b["signatures"] == bank["sig"] and failed == b["failures"]
              and len(signed) == bank["transactions"]
              and bank["cumulative_failures"] == failures, slot)
        check_poh(b, entries, signed)
    check(all(next(it, None) is None for it in (a, h, info, labels, entries)), "Trailing records")
    check((len(unique), failures, total_signatures) == (4710, 1491, 4947), "Wrong totals")
    check(sum(b["entry_count"] for b in blocks[1:]) == 4541, "Entry count")
    check(counts == [21471, 918, 40, 878, 372497, 82781], "Loader counters")
    print("OK. 4,541 PoH links, 4,947 signature records, 4,710 ordered receipt pairs, "
          "1,491 failures and 16 archived bank-hash comparisons.")
    if folder:
        print("OK. All 16 supplied blocks match the archived messages and selected metadata.")
    if ed25519:
        print("OK. Verified 4,947 Ed25519 signatures on the supplied messages.")
    print("This audits recorded outputs. No bank was executed or restored.", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--blocks", type=Path, help="folder of <slot>.json getBlock responses")
    parser.add_argument("--ed25519", action="store_true", help="check base64 wires with cryptography")
    parser.add_argument("--splits", action="store_true", help="show timing breakdowns by CPU and order")
    args = parser.parse_args()
    if args.ed25519 and not args.blocks:
        parser.error("--ed25519 requires --blocks with base64 transactions")
    try:
        integrity()
        audit(args.blocks, args.ed25519)
        subprocess.run([sys.executable, "-IB", str(TIMING / "verify_timing.py")]
                       + (["--splits"] if args.splits else []), check=True)
    except (ValueError, IndexError, TypeError, KeyError, StopIteration, OSError, ImportError,
            subprocess.CalledProcessError) as error:
        raise SystemExit(f"Evidence check failed: {error!r}")
