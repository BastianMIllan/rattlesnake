#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# day.sh [small|day] [STEP ...] : makes the blocks, lets Agave work out their state hashes, runs Fang on them, compares. One line at the end
#
#   ./day.sh small    the opening 60 blocks of the day with 1,050,000 swaps. Less than a minute, 5 GB of memory. The default
#   ./day.sh day      all 2,516 blocks with 44,018,916 swaps. About six minutes, half of them for Agave. 24 GB of memory, 4 GB of it for the blocks
#
# The steps, one after the other if none is named:
#   make      the blocks, from frame.tar.xz and swap.so
#   agave     Agave 4.5.1 as it is published runs them and writes down the state hash of every block. Its accounts are compared with books.txt, which the
#             generator has worked out
#   fill      the hashes go into the blocks, where a leader would have put them. Then it says whether the blocks are the same as ours, byte for byte
#   fang      Fang runs the finished blocks: every state hash and the compute units of every block have to be those of Agave, and at the end every account has to
#             hold what books.txt says
#   report    the line at the end
#   mistakes  not one of the usual steps: plants one mistake at a time, and Fang has to stop at each of them. They are a wrong signature, a changed transaction, a
#             wrong hash in the chain, two parts of a block in the wrong order, a wrong vote certificate, a wrong state hash, and an account with one lamport more
#   nocard    not one of the usual steps either: runs Fang as `fang` does, but the processor checks the signatures
#   single    nor is this: Agave and Fang with ONE_BY_ONE=1. A block is read only when the one before it is finished, so nobody can prepare anything of a later one
# `./day.sh small fang report` runs Fang once more on blocks that are there.
#
#   FILES=DIR     for the blocks, and for the accounts while a program runs (default /dev/shm/nasdaq-day: that is memory, so no disk is part of the time)
#   OUT=DIR       what the programs say (default results/mine)          BIN=DIR  the programs (default bin)
#   ROUNDS=N      so many runs of Fang in each step (3 for small, 1 for day)
#   CARD=0        the processor checks the signatures. Without this Fang looks for a graphics card of Nvidia, and takes the processor if there is none
#   THREADS=N     threads of Fang, each on a core of its own (as many as there are cores, less one; at most 15). HELPERS=N of them run no swaps, but take blocks
#                 apart, check and hash (a third)
#   AGAVE_THREADS=N   threads of Agave that run swaps (12, or three quarters of the cores if there are fewer than 16)
#   AGAVE_CHECKS=N    threads of Agave that check signatures (14, or seven eighths of the cores). With only 4 of them it takes more than twice as long
#   AWAKE=N           so many microseconds a thread of Agave waits for new work before it sleeps (200). 0: it sleeps at once, as in Agave
#   FRESH=0       leaves out tools/start.py. It lets the clock of both programs start only after the free memory has been written to once, and says why
set -euo pipefail
export LC_ALL=C
case "${1:-}" in -h|--help) sed -n '/^# day.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); BIN=${BIN:-$HERE/bin}; FILES=${FILES:-/dev/shm/nasdaq-day}; OUT=${OUT:-$HERE/results/mine}
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
name=${1:-small}; [ $# = 0 ] || shift
case $name in
  small) swaps=1050000; room=600; limit=600; ROUNDS=${ROUNDS:-3};;
  day) swaps=44018916; room=5500; limit=3600; ROUNDS=${ROUNDS:-1};;
  *) die "small or day, not $name";;
esac
[ $# -gt 0 ] || set -- make agave fill fang report
mkdir -p "$FILES" "$OUT"; W=$FILES/$name
[ -f "$HERE/../swap/swap.so" ] || die "research/swap/swap.so is missing"

# one processor of every core, in order; the first one is for the main thread
mapfile -t cores < <(lscpu -p=CPU,CORE,SOCKET | grep -v '^#' | sort -t, -k3,3n -k2,2n -k1,1n | awk -F, '!seen[$2 "," $3]++ {print $1}')
most=$((${#cores[@]} > 15 ? 15 : ${#cores[@]} - 1)); THREADS=${THREADS:-$((most > 2 ? most : 2))}; HELPERS=${HELPERS:-$((THREADS / 3))}
[ "$THREADS" -le ${#cores[@]} ] || die "THREADS=$THREADS, but there are ${#cores[@]} cores"
workers=$(IFS=,; echo "${cores[*]:1:THREADS-1}")
part=$((${#cores[@]} < 16 ? ${#cores[@]} : 16)); part=$((part > 1 ? part : 2)); AGAVE_THREADS=${AGAVE_THREADS:-$((part * 3 / 4))} AGAVE_CHECKS=${AGAVE_CHECKS:-$((part * 7 / 8))}
MEMORY=thp:always,dirty_decay_ms:-1,muzzy_decay_ms:-1      # how the memory of the program is managed, the same for both
run(){ # LOG PROGRAM ARGUMENTS : one replay. Its account files are deleted afterwards
  local log=$1 r=0 start=(python3 -B "$HERE/tools/start.py"); shift; mkdir -p "$FILES/accounts"
  [ "${FRESH:-1}" != 0 ] || start=()
  timeout $limit "${start[@]}" "$@" "--files=$FILES/accounts" "--books=$W/books.txt" > "$log" 2>&1 || r=$?
  find "${FILES:?}/accounts" -delete; return $r
}
fang(){ # LOG [options] : the settings of the race over the hour (research/one-hour/engine/README.md), and those that are new for the day (README.md)
  local log=$1 card=(); shift; [ "${CARD:-1}" = 0 ] || card=(RSX_CARD=1)
  local all; all=0-$(($(nproc --all) - 1))
  run "$log" env MALLOC_CONF=$MEMORY RS_OPT=2200255 RS_SYS=95 RS_SETUP=236 RS_SHAPE=58755 RSX_FLAT=63 RSX_PRE=3 RS_G2=115 RSX_CROSS=5679 RS_KF=25 RSX_SIG8=1 RS_GUESS=1 \
    RSX_SYSC=62 RS_CHECKED=2 RS_HUGETEXT=2 RS_LATER=2 RS_LATER_CPUS="$all,$all" RSX_FOOTER=3 RSX_VOTES=59 RSX_STREAM=524289 RSX_STREAM_CPUS="$workers/${cores[0]}" \
    "${card[@]}" RSX_STREAM_HELPERS="$HELPERS" RSX_STREAM_SOON=1 RSX_STREAM_AHEAD=1 RSX_STREAM_LOOK=16 RSX_STREAM_WIN=20000 \
    "$BIN/fang" "$W" --engine=overlap "--threads=$THREADS" "$@"
}

agave(){ # LOG [options]
  local log=$1 awake=(); shift; [ "${AWAKE:-200}" = 0 ] || awake=("LD_PRELOAD=$BIN/spin.so" "SPIN_US=${AWAKE:-200}")
  run "$log" env MALLOC_CONF=$MEMORY "${awake[@]}" "$BIN/agave" "$W" --engine=agave "--threads=$AGAVE_THREADS" "--checks=$AGAVE_CHECKS" "$@" || { tail -5 "$log"; die "Agave has not finished"; }
  said "$log"
}
said(){ # LOG : what a run says about its result, and its time
  grep -hE '^(BOOKS|RIGHT|RECORDED|the processor checks)' "$1"
  sed -n 's/^RESULT //p' "$1" | python3 -c 'import json, sys; print("%.2f seconds" % (json.load(sys.stdin)["ms"] / 1000))'
}
rounds(){ # NAME : Fang ROUNDS times, into $OUT/$name-NAME-1.txt and so on
  local i log; rm -f "${OUT:?}/${name:?}-${1:?}"-[0-9]*.txt
  for i in $(seq "$ROUNDS"); do
    echo "== Fang, $THREADS threads, run $i of $ROUNDS"; log=$OUT/$name-$1-$i.txt
    fang "$log" || { tail -5 "$log"; die "Fang has not come to the same result"; }
    said "$log"
  done
}

for step; do
  case $step in
    make)
      free=$(df -Pm "$FILES" | awk 'NR == 2 {print $4}'); [ "$free" -ge $room ] || die "$FILES has room for $free MB, $name needs $room. FILES=DIR names another place"
      echo "== the blocks"; mkdir -p "$FILES/frame"; tar -xJf "$HERE/frame.tar.xz" -C "$FILES/frame"
      "$BIN/nasdaqday" make "$FILES/frame" "$W" "--swap=$HERE/../swap/swap.so" "--swaps=$swaps";;
    agave)
      echo "== Agave, $AGAVE_THREADS threads for swaps and $AGAVE_CHECKS for signatures"; agave "$OUT/$name-agave.txt" "--record=$FILES/$name.banks" --banks-only
      python3 -B "$HERE/tools/hashes.py" "$W/slots.idx" "$FILES/$name.banks" > "$OUT/$name-hashes.txt";;
    fill)
      "$BIN/nasdaqday" fill "$W" "$FILES/$name.banks"
      if (cd "$W" && sha256sum -c --status "$HERE/results/$name.sha256"); then echo "these are our blocks, byte for byte (results/$name.sha256)"
      else echo "NOTE: the files in $W are not byte for byte ours (results/$name.sha256)"; fi;;
    fang) rounds fang;;
    nocard) echo "== without the graphics card"; CARD=0 rounds nocard;;
    single) # both programs, one block at a time. Agave compares with the hashes that are in the blocks now
      echo "== one block at a time: Agave, $AGAVE_THREADS threads for swaps and $AGAVE_CHECKS for signatures"; export ONE_BY_ONE=1; agave "$OUT/$name-single-agave.txt"; rounds single; unset ONE_BY_ONE;;
    report) python3 -B "$HERE/tools/report.py" "$OUT" "$name" "$HERE/results/hashes.txt";;
    mistakes)
      echo "== planted mistakes"
      slot=$(python3 -c 'import sys; print(int.from_bytes(open(sys.argv[1], "rb").read()[384 * 6:][:8], "little"))' "$W/slots.idx")
      for what in signature transaction entry order certificate bankhash account; do
        if fang "$OUT/$name-mistake.txt" "--plant=$what:$slot:0"; then die "$what: Fang has not noticed the mistake"; fi
        grep -h '^WRONG' "$OUT/$name-mistake.txt" | cut -c1-200 | sed "s/^/$what: /" || { tail -5 "$OUT/$name-mistake.txt"; die "$what: Fang stopped, but not because of the mistake"; }
      done;;
    *) die "no step called $step";;
  esac
done
