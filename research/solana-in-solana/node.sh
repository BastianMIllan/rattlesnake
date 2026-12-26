#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# node.sh: starts a Solana node of its own on this machine (Agave 4.5.1, in a network namespace that has no way out), with our VM as a
# program on its chain, and sends it three transactions:
#
#   1. a whole program in the transaction itself. Nobody ever deployed it. It logs 32 Fibonacci numbers
#   2. a token transfer with Solana's token program, whose code and accounts are in one account of the chain
#   3. the VM inside the VM: an account has the VM itself, with a program inside that logs 7 Fibonacci numbers
#
# ../validator/setup.sh makes the folders BIN (Agave's programs) and PROGRAMS (what a new chain starts with).
cd "$(dirname "$0")" || exit 1
HERE=$PWD WORK=$(realpath -m "${WORK:-work}") HOST=$(realpath "${HOST:-host/target/release/host}") SEND=$(realpath "${SEND:-send/target/release/send}") VM=$(realpath "${VM:-rattlesnake.so}")
export RUNS=${RUNS:-$WORK/run} BIN=${BIN:-$HERE/../validator/work/bin/stock} PROGRAMS=${PROGRAMS:-$HERE/../validator/work/programs}
export SNAPSHOTS=100000 LOG=${LOG:-solana=warn,agave=warn}
mkdir -p "$WORK" && cd "$WORK" || exit 1
python3 "$HERE/fib.py" 32 fib32.so > /dev/null && "$HOST" nest "$VM" fib32.so fib32 || exit 1
python3 "$HERE/fib.py" 7 fib7.so > /dev/null && "$HOST" nest "$VM" fib7.so fib7 || exit 1
python3 "$HERE/../../difftest/demo.py" make ptoken transfer.bin && "$HOST" job "$PROGRAMS/spl-p-token-1.0.0.so" transfer.bin 0 12288 transfer.job transfer.after || exit 1
key() { python3 -c '
import hashlib, sys
n, s = int.from_bytes(hashlib.sha256(sys.argv[1].encode()).digest(), "big"), ""
while n: n, r = divmod(n, 58); s = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"[r] + s
print(s)' "$1"; }
P=$(key "rattlesnake") T=$(key "the job of a transfer") S=$(key "the job of the VM")
for x in "$T transfer.job" "$S fib7-2.job"; do set -- $x; printf '%s:\n  balance: 5000000000\n  owner: %s\n  data: %s\n  executable: false\n' "$1" "$P" "$(base64 -w0 "$2")"; done > accounts.yaml
C=$HERE/../validator/cluster.sh NAME=inside$$
trap '"$C" down $NAME > /dev/null 2>&1; rm -rf "${RUNS:?}/$NAME"' EXIT
"$C" new $NAME 1 --primordial-accounts-file "$WORK/accounts.yaml" --upgradeable-program "$P" BPFLoaderUpgradeab1e11111111111111111111111 "$VM" none > new.txt || { cat new.txt; exit 1; }
"$C" node $NAME 0 "$BIN/agave-validator" -- --enable-rpc-transaction-history --enable-extended-tx-metadata-storage > node.txt 2>&1
for _ in $(seq 120); do
  "$C" in $NAME curl -s -m 2 -H 'Content-Type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getBlockHeight","params":[{"commitment":"confirmed"}]}' http://127.0.0.1:8899 2> /dev/null | grep -q '"result":[1-9]' && break
  sleep 0.5
done
"$C" in $NAME "$SEND" 127.0.0.1:8899 "$RUNS/$NAME/keys/faucet.json" "$P" "1. a program in a transaction"=fib32-1.job "2. a token transfer"="$T"=transfer.after "3. the VM inside the VM"="$S"=fib7-2.job || tail -5 "$RUNS/$NAME/n0/log" | cut -c1-300
