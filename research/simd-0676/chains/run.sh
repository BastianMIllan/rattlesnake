#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# run.sh NAME ... : runs all 183 chains with each of these versions, every chain in a process of its own
#
#   work/NAME/out/s001.txt ... o130.txt   what the programs print. s: the 53 chains of `stakes`, o: the 130 of `open`, in the order of CHAINS.md
#   work/NAME/out/s001.err ... o130.err   why something was refused, and what else goes to stderr
#
#   ONLY="s003 o070"   only these chains. The output of the others stays as it is
#   JOBS=N   so many chains at a time (default 6)        SNAPSHOTS=N  so many of those that save and load a snapshot (default 2)
#   LIMIT=N  seconds for one chain (default 120)         WORK=DIR     where build.sh has put the programs (default work)
#
# A chain with a snapshot locks memory (for io_uring), and there is a limit for that, often 64 MB for all programs of a user together: `ulimit -l`. If a chain
# ends with "Cannot allocate memory", that says nothing about the engine, so it runs again, alone, up to five times.
set -euo pipefail
case "${1:-}" in -h|--help|'') sed -n '/^# run.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); export WORK=${WORK:-$HERE/work} LIMIT=${LIMIT:-120} LC_ALL=C; JOBS=${JOBS:-6} SNAPSHOTS=${SNAPSHOTS:-2}
one(){ # VERSION CHAIN
  local d=$WORK/$1 p=stakes name e=0; [ "${2:0:1}" = s ] || p=open
  name=$("$d/$p" list | sed -n "$((10#${2:1}))p")
  timeout "$LIMIT" "$d/$p" "$name" > "$d/out/$2.txt" 2> "$d/out/$2.err" || e=$?
  [ $e = 0 ] || echo "  ended with $e" >> "$d/out/$2.txt"
}
export -f one
no_memory(){ (cd "$WORK/$1/out" && grep -la "Cannot allocate memory" *.err 2> /dev/null || true) | cut -d. -f1; }
for n in "$@"; do
  d=$WORK/$n; [ -x "$d/stakes" ] && [ -x "$d/open" ] || { echo "STOP: $n isn't built, see build.sh" >&2; exit 1; }
  mkdir -p "$d/out"; start=$(date +%s)
  all=$({ "$d/stakes" list | sed 's/^/s /'; "$d/open" list | sed 's/^/o /'; } | awk '{k=$1; i[k]++; sub(/^. /, ""); printf "%s%03d %s\n", k, i[k], $0}')
  [ -z "${ONLY:-}" ] && find "$d/out" -type f -delete || all=$(grep -E "^(${ONLY// /|}) " <<< "$all")
  with='snapshot|save and load|damaged'
  grep -vE "$with" <<< "$all" | cut -d' ' -f1 | xargs -r -P "$JOBS" -I{} bash -c "one $n {}" &
  grep -E "$with" <<< "$all" | cut -d' ' -f1 | xargs -r -P "$SNAPSHOTS" -I{} bash -c "one $n {}" || true
  wait
  for k in 1 2 3 4 5; do
    again=$(no_memory "$n"); [ -n "$again" ] || break
    for i in $again; do echo "$n: $i again, there was no memory to lock"; one "$n" "$i"; done; sleep 2
  done
  again=$(no_memory "$n"); [ -z "$again" ] || echo "$n: STILL NO MEMORY for" $again
  echo "$n: $(cat "$d"/out/*.txt | grep -c '^chain: ') chains in $(($(date +%s) - start)) s, out of time or killed: $(cat "$d"/out/*.txt | grep -c '^  ended with' || true)," \
    "controls that say NO: $(cat "$d"/out/*.txt | grep -c 'control: .*: NO$' || true), sha256 of everything $(cat "$d"/out/*.txt | sha256sum | cut -c1-16)"
done
