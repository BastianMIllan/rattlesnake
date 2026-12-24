#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# run.sh NAME SECONDS : a whole run of the test cluster: keys, genesis, nodes, load, the disturbances of STEPS, comparison. Everything goes into run/NAME, the result into run/NAME/result.json. Ends with 1 if one bank hash differs.
#   NODES=4   FANG="1"             the numbers of the nodes that run Fang (empty: none)
#   VARS=FIRST                     the set of switches from fang.env      MORE_2="..."   more options for the validator of node 2
#   GENESIS="--enable-warmup-epochs"   more options for solana-genesis   SLOT=300: slots of 300 ms instead of 200
#   RATE=300  LOAD="..."           transactions per second, more options for the load
#   STEPS=FILE                     commands with the time at which they begin: "600 forks 0,2 5", see the function below; more of them, without time, may be written into run/NAME/do while it runs
#   VERIFY="1"                     the nodes whose ledgers the unchanged ledger tool replays at the end (usual: the ones with Fang)
#   STAY=1                         the nodes stay when the time is over  SNAPSHOTS=500   slots between two snapshots      INCREMENTAL=100   and between two small ones that build on them
set -u
HERE=$(cd "$(dirname "$0")" && pwd); . "$HERE/fang.env"
export BASE=${BASE:-$HERE/work}; D=$BASE/run/$1; name=$1 seconds=$2
c() { bash "$HERE/cluster.sh" "$@"; }
say() { echo "$(date +%T) $*" | tee -a "$D/steps.log"; }
is_fang() { case " ${FANG-1} " in *" $1 "*) true ;; *) false ;; esac; }
start() { # node, more options of the validator
  local k=$1 more=MORE_$1; shift
  if is_fang $k; then local set=${VARS:-FIRST}; c node $name $k "${FANGBIN:-$BASE/bin/fang/agave-validator}" ${!set} -- ${!more:-} "$@"
  else c node $name $k "$BASE/bin/stock/agave-validator" -- ${!more:-} "$@"; fi; }
finish() { # node: asks it to end and waits for that
  local p=$(cat $D/n$1/pid); c stop $name $1; for i in $(seq 80); do kill -0 $p 2>/dev/null || return 0; sleep 0.5; done; say "node $1 did not end, killed"; kill -9 $p; sleep 1; }
check() { # node, number of the part, its folder: the unchanged ledger tool replays it from where it began
  local from=$D/n$1/start-$2; [ -d $from ] || from=
  LEDGER=$3 SNAPS=$from bash "$HERE/verify.sh" $name $1 > $D/verify-part-$2.log 2>&1; say "part $2 of node $1, unchanged ledger tool: $? $(head -1 $D/verify-part-$2.log)"
  [ $3 = $D/n$1/ledger ] || find $3 $from -delete; }
step() { # one line of STEPS without its time
  say "step: $*"; local w=$1; shift
  case $w in
    pause) # node, seconds: stands still, then goes on
      kill -STOP $(cat $D/n$1/pid); sleep $2; kill -CONT $(cat $D/n$1/pid) ;;
    kill) # node: no chance to clean up
      kill -9 $(cat $D/n$1/pid) ;;
    stop) finish $1 ;;
    start) start "$@" ;;
    restart) finish $1; start $1 ;;
    fresh) # node, other node: begins with nothing but a snapshot of the other one and its own votes, which no validator may forget. The snapshot has to be newer than the last root in these votes:
      # with an older one Agave replays and votes, but never moves its root again. What the unchanged ledger tool finds in the ledger that a node with Fang had: verify-part-N.log. Then it is deleted
      local k=$1 o=$2 n s i= last root; finish $k
      root=$(tail -c 3000000 $D/n$k/log | grep -o 'new root [0-9]*' | tail -1 | tr -dc 0-9); n=$(cat $D/n$k/parts 2>/dev/null || echo 1); echo $((n + 1)) > $D/n$k/parts
      mv $D/n$k/ledger $D/n$k/part-$n; mkdir -p $D/n$k/ledger $D/n$k/start-$((n + 1)); cp $D/genesis/genesis.* $D/n$k/part-$n/vote_history-*.bin $D/n$k/ledger/
      for try in $(seq 900); do
        # the newest full snapshot, and the newest one that builds on it, if the nodes make such ones
        s=$(ls -t $D/n$o/ledger/snapshot-*.tar.zst 2>/dev/null | head -1); last=$(basename "$s" | cut -d- -f2)
        i=$(ls -t $D/n$o/ledger/incremental-snapshot-$last-*.tar.zst 2>/dev/null | head -1); [ -z "$i" ] || last=$(basename $i | cut -d- -f4)
        [ "${last:-0}" -gt "${root:-0}" ] && break; [ -e $D/stop ] && return; sleep 1; done
      cp $s $i $D/n$k/ledger/; for f in $s $i; do ln $D/n$k/ledger/$(basename $f) $D/n$k/start-$((n + 1))/; done
      say "node $k (its root: ${root:-0}) begins with $(basename -a $s $i | tr '\n' ' ')of node $o"; start $k
      if is_fang $k; then check $k $n $D/n$k/part-$n & else find $D/n$k/part-$n $D/n$k/start-* -delete 2>/dev/null; fi ;;
    forks) # node[,node], times, options of forks.py
      python3 "$HERE/forks.py" $D "$@" >> $D/forks.log 2>&1 & ;;
    swap) # node, set of switches: the same node goes on with other switches
      VARS=$2 start $1 ;;
    *) "$w" "$@" ;;
  esac; say "done: $w $*"; }
# the run ends by itself when less than FREE GB (10) are left on the disk that holds DISK (usual: the folder of the runs), or when the runs take more than MOST GB (40)
( while sleep 10; do [ -e "$D/stop" ] && exit
  free=$(df --output=avail -BG "${DISK:-$BASE}" | tail -1 | tr -dc 0-9); mine=$(du -s -BG "$BASE/run" 2>/dev/null | cut -dG -f1)
  if [ "$free" -lt "${FREE:-10}" ] || [ "${mine:-0}" -gt "${MOST:-40}" ]; then say "NO ROOM: $free GB free, $mine GB here: the run ends"; c down $name; touch "$D/stop"; exit; fi; done ) &
[ -d "$D" ] || c new $name ${NODES:-4} ${GENESIS---enable-warmup-epochs} $([ "${SLOT:-200}" = 300 ] && echo "$SLOTS300") || exit 1
rm -f "$D/stop"
for k in $(awk '{print $1}' $D/nodes); do start $k; done
begin=$(date +%s)
c in $name python3 "$HERE/watch.py" "$D" > "$D/watch.log" 2>&1 &
sleep ${WARM:-20}
rpc=$(awk '{printf "%s127.0.0.1:%d", n++ ? "," : "", 8899 + 1000 * $1}' $D/nodes)
fang=$(echo ${FANG-1} | awk '{print $1}')
c in $name nice -n 5 taskset -c ${CPUS:-0-13} $BASE/bin/load --rpc=$rpc --faucet=$D/keys/faucet.json --seconds=$((seconds - ${WARM:-20} - 20)) --rate=${RATE:-300} --out=$D/load.jsonl ${fang:+--fang=$fang} ${LOAD:-} > $D/load.log 2>&1 &
load=$!
until_then() { # waits until this second of the run; what somebody writes into the file "do" of the run meanwhile is done at once
  while [ $(($(date +%s) - begin)) -lt $1 ] && [ ! -e $D/stop ]; do
    [ -f $D/do ] && { mv $D/do $D/doing; while read -r what; do step $what < /dev/null; done < $D/doing; }; sleep 1; done; }
if [ -n "${STEPS:-}" ]; then
  while read -r at what; do
    case $at in ''|\#*) continue ;; esac
    until_then $at; [ -e $D/stop ] && break; step $what < /dev/null
  done < <(cat "$STEPS")
fi
until_then $seconds
[ -e $D/stop ] && pkill -TERM -P $load; wait $load; say "load ended: $?"
c state $name | tee -a $D/steps.log
touch $D/stop; sleep 6
[ -n "${STAY:-}" ] || { c down $name; say "all nodes stopped"; }
for k in ${VERIFY-${FANG-1}}; do [ -n "${STAY:-}" ] || check $k $(cat $D/n$k/parts 2>/dev/null || echo 1) $D/n$k/ledger; done
python3 "$HERE/compare.py" $D ${fang:+"--fang=$(echo ${FANG-1} | tr " " ,)"} > $D/result.json; same=$?; say "compared: $same"
tail -n 1 $D/load.jsonl; exit $same
