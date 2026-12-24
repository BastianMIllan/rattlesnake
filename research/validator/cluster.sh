#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# A test cluster of Agave 4.5.1 on this machine, in a network namespace of its own that has only a loopback device. Nobody outside can be reached or can reach it.
#
#   cluster.sh new NAME NODES [option of solana-genesis ...]   keys and genesis for NODES validators with equal stake
#   cluster.sh node NAME K PROGRAM [VAR=VALUE ...] [-- option of agave-validator ...]   starts node K (0, 1, ...)
#   cluster.sh stop NAME K [SIGNAL]      sends a signal to node K (usual: TERM)
#   cluster.sh in NAME COMMAND ...       a command inside the namespace
#   cluster.sh state NAME                slot, finalized slot and vote credits, asked at every node
#   cluster.sh down NAME                 stops all nodes and the namespace
#
# Node K: gossip 8001+1000K, other ports up to 8100+1000K, RPC 8899+1000K. RUNS=folder for the runs, BIN=folder with the programs of Agave, PROGRAMS=folder with the programs on the chain.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
BASE=${BASE:-$HERE/work}
RUNS=${RUNS:-$BASE/run} BIN=${BIN:-$BASE/bin/stock} PROGRAMS=${PROGRAMS:-$BASE/programs} CPUS=${CPUS:-0-13}
what=${1:-}; name=${2:-}; shift 2 || { sed -n 4,16p "$0"; exit 1; }
D=$RUNS/$name

alive() { [ -f "$1" ] && kill -0 "$(cat "$1")" 2>/dev/null; }
space() { # the namespace, made at the first use
  alive "$D/space.pid" && return
  setsid nohup unshare -rn bash -c 'ip link set lo up; exec sleep infinity' > /dev/null 2>&1 < /dev/null &
  sleep 0.7; echo $! > "$D/space.pid"
}
inside() { nsenter --preserve-credentials -U -n -t "$(cat "$D/space.pid")" "$@"; }

case $what in
new)
  nodes=$1; shift
  [ -e "$D" ] && { echo "$D is there already"; exit 1; }
  mkdir -p "$D/keys" "$D/genesis"
  k=$BIN/solana-keygen
  $k new --no-bip39-passphrase -s -o "$D/keys/faucet.json" > /dev/null
  who=()
  for ((i = 0; i < nodes; i++)); do
    for f in id vote stake; do $k new --no-bip39-passphrase -s -o "$D/keys/$f$i.json" > /dev/null; done
    who+=(--bootstrap-validator "$D/keys/id$i.json" "$D/keys/vote$i.json" "$D/keys/stake$i.json" --bootstrap-validator-bls-pubkey "$($k bls-pubkey "$D/keys/id$i.json")")
  done
  cd "$PROGRAMS"
  $BIN/solana-genesis --ledger "$D/genesis" --cluster-type development --hashes-per-tick auto --max-genesis-archive-unpacked-size 1073741824 \
    --faucet-pubkey "$D/keys/faucet.json" --faucet-lamports 500000000000000000 \
    "${who[@]}" \
    --bootstrap-validator-lamports 1000000000000 --bootstrap-validator-stake-lamports 1000000000000 \
    $(cat core-bpf-genesis-args.sh) $(cat spl-genesis-args.sh) "$@" > "$D/genesis.log" 2>&1 || { tail -5 "$D/genesis.log"; exit 1; }
  sed -n 's/^Genesis hash: *//p' "$D/genesis.log" > "$D/genesis.hash"
  for ((i = 0; i < nodes; i++)); do echo "$i $($k pubkey "$D/keys/id$i.json") $($k pubkey "$D/keys/vote$i.json")"; done > "$D/nodes"
  cat "$D/genesis.hash" "$D/nodes"
  ;;
node)
  k=$1 program=$2; shift 2; vars=() more=()
  while [ $# -gt 0 ] && [ "$1" != -- ]; do vars+=("$1"); shift; done
  [ $# -gt 0 ] && { shift; more=("$@"); }
  mkdir -p "$D/n$k"; space
  # SNAPSHOTS=500: a full snapshot every 500 slots. With INCREMENTAL=100 between them a small one every 100 slots, which has only what has changed since the last full one
  snapshots=(--no-incremental-snapshots --snapshot-interval-slots "${SNAPSHOTS:-500}")
  [ -z "${INCREMENTAL:-}" ] || snapshots=(--full-snapshot-interval-slots "${SNAPSHOTS:-500}" --snapshot-interval-slots "$INCREMENTAL")
  alive "$D/n$k/pid" && { echo "node $k runs already"; exit 1; }
  # everybody asks the first node for the others; the first one asks nobody at its first start, the second node later
  other=$((k == 0 ? 9001 : 8001)); entry=(--entrypoint 127.0.0.1:$other)
  [ $k = 0 ] && [ ! -d "$D/n0/ledger" ] && entry=()
  [ -d "$D/n$k/ledger" ] || cp -r "$D/genesis" "$D/n$k/ledger"
  [ ${#entry[@]} = 0 ] || for i in $(seq 120); do inside bash -c "exec 3<>/dev/tcp/127.0.0.1/$other" 2>/dev/null && break; sleep 0.5; done
  cd "$D/n$k"
  echo "== $(date '+%F %T') $program ${vars[*]} ${more[*]}" >> log
  # "sh -c echo $$" writes the number of the process that becomes the validator
  setsid nohup nsenter --preserve-credentials -U -n -t "$(cat "$D/space.pid")" env RUST_LOG="${LOG:-solana=info,agave=info,solana_metrics=warn,solana_send_transaction_service=warn,fang_start=info}" "${vars[@]}" \
    prlimit --core=1:1 --nofile=1048576:1048576 nice -n 5 taskset -c "$CPUS" bash -c 'echo $$ > pid; exec "$@"' node "$program" \
    --identity "$D/keys/id$k.json" --vote-account "$D/keys/vote$k.json" --ledger ledger --log - \
    "${entry[@]}" --expected-genesis-hash "$(cat "$D/genesis.hash")" --no-genesis-fetch --no-snapshot-fetch \
    --gossip-port $((8001 + 1000 * k)) --dynamic-port-range $((8002 + 1000 * k))-$((8100 + 1000 * k)) --rpc-port $((8899 + 1000 * k)) --bind-address 127.0.0.1 \
    --full-rpc-api --allow-private-addr --no-poh-speed-test --no-os-network-limits-test --no-xdp --no-wait-for-vote-to-start-leader \
    "${snapshots[@]}" --maximum-full-snapshots-to-retain 2 \
    --tpu-max-connections-per-ipaddr-per-minute 100000 "${more[@]}" >> log 2>&1 < /dev/null &
  sleep 1; echo "node $k: process $(cat pid)"
  ;;
stop) kill -"${2:-TERM}" "$(cat "$D/n$1/pid")" ;;
in) space; exec nsenter --preserve-credentials -U -n -t "$(cat "$D/space.pid")" "$@" ;; # exec: who ends this process ends the command itself
state)
  space
  for f in "$D"/n*/pid; do
    k=$(basename "$(dirname "$f")"); k=${k#n}
    alive "$f" || { echo "node $k: does not run"; continue; }
    ask() { inside curl -s -m 5 -H 'Content-Type: application/json' -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" http://127.0.0.1:$((8899 + 1000 * k)); }
    echo "node $k: slot $(ask getSlot '[{"commitment":"processed"}]' | sed 's/.*"result":\([0-9]*\).*/\1/') finalized $(ask getSlot '[{"commitment":"finalized"}]' | sed 's/.*"result":\([0-9]*\).*/\1/')" \
      "transactions $(ask getTransactionCount '[{"commitment":"processed"}]' | sed 's/.*"result":\([0-9]*\).*/\1/') memory $(ps -o rss= -p "$(cat "$f")" | awk '{printf "%.1f GB", $1 / 1e6}')"
  done
  ;;
down)
  for f in "$D"/n*/pid; do alive "$f" && kill "$(cat "$f")"; done
  for i in $(seq 30); do sleep 1; left=0; for f in "$D"/n*/pid; do alive "$f" && left=1; done; [ $left = 0 ] && break; done
  for f in "$D"/n*/pid; do alive "$f" && kill -9 "$(cat "$f")"; done
  alive "$D/space.pid" && kill "$(cat "$D/space.pid")"
  ;;
*) sed -n 4,16p "$0" ;;
esac
