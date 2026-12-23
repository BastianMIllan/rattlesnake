#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# final.sh WINDOW NAME=ARM ... [-- NAME=ARM ...] : the race over a window that is still closed, in one piece, by HOUR-RULES.md. Nobody has to look at a time or
# to decide anything between its steps:
#   1 opens the window and compares it with the sums that were written down when it was closed; writes its accounts in the form of Emberdancer
#   2 three rounds of the contestants in front of --; for every round that does not count one more, two at most. A round counts if every contestant has an
#     undisturbed run in it (or a wrong one, which nothing replaces)
#   3 one run of each contestant behind --
# If unchanged Agave is wrong it ends at once. Rows: log/alt-WINDOW.jsonl and log/alt-WINDOW-single.jsonl
set -e
cd "$(dirname "$0")/.."
window=$1; shift
rounds=() single=() to=rounds
for a in "$@"; do
  if [ "$a" = -- ]; then to=single; elif [ $to = rounds ]; then rounds+=("$a"); else single+=("$a"); fi
done
say() { echo "$(date '+%d %H:%M:%S') $*"; }

say "opens $window"
OPEN=yes tools/race.sh check "$window"
if [ -e bin/ember ]; then
  packs=$(grep -om1 'EMBER_PACKS=[^ ]*' arms/ember.switches | cut -d= -f2)
  [ -e "$packs/$window/index.bin" ] || taskset -c 28-31 python3 ember/convert.py "$(realpath "${WINDOWS:-../../windows}")/$window" ember "$packs/$window"
fi
say "three rounds: ${rounds[*]}"
tools/race.sh run 3 "$window" "$window" "${rounds[@]}"
for more in 1 2; do
  counted=$(python3 tools/alt.py rounds "$window" | wc -w)
  [ "$counted" -lt 3 ] || break
  say "$counted rounds count: one more"
  tools/race.sh run 1 "$window" "$window" "${rounds[@]}"
done
say "rounds that count: $(python3 tools/alt.py rounds "$window")"
if [ ${#single[@]} -gt 0 ]; then
  say "one run each: ${single[*]}"
  tools/race.sh run 1 "$window-single" "$window" "${single[@]}"
fi
say "through"
