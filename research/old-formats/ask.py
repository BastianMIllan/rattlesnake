#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""ask.py RESULTS_DIR : what is in the lookup tables of RESULTS_DIR/missing.txt, from Solana's public server, 100 tables a request. Writes RESULTS_DIR/tables.tsv"""
import base64, json, sys, time, urllib.request

SERVER = "https://api.mainnet-beta.solana.com"


def text(key):
    n, out = int.from_bytes(key, "big"), ""
    while n:
        n, r = divmod(n, 58)
        out = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"[r] + out
    return "1" * (len(key) - len(key.lstrip(b"\0"))) + out


folder = sys.argv[1]
names, there = open(folder + "/missing.txt").read().split(), 0
with open(folder + "/tables.tsv", "w") as f:
    for i in range(0, len(names), 100):
        part = names[i : i + 100]
        ask = {"jsonrpc": "2.0", "id": 1, "method": "getMultipleAccounts", "params": [[text(bytes.fromhex(t)) for t in part], {"encoding": "base64", "commitment": "finalized"}]}
        for attempt in range(6):
            try:
                request = urllib.request.Request(SERVER, json.dumps(ask).encode(), {"content-type": "application/json"})
                accounts = json.load(urllib.request.urlopen(request, timeout=40))["result"]["value"]
                break
            except Exception as error:
                print(repr(error)[:200], "- once more")
                time.sleep(2 + 3 * attempt)
        else:
            sys.exit("the server does not answer")
        for table, account in zip(part, accounts):
            content = base64.b64decode(account["data"][0])[56:] if account else b""
            there += bool(account)
            if content:
                print(table, content.hex(), file=f)
        time.sleep(0.5)
print(f"{len(names)} tables asked for, {there} are still there")
