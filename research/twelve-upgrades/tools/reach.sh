#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# reach.sh : do the test blocks reach the upgrades at all? Runs Agave on the blocks that `check.sh all` has made, with each upgrade alone, and counts the transactions that change.
# The sets 21 to 26 of `runtime` have transactions with more than 64 accounts. Without 0596 a block with such a transaction is refused as a whole, so those are only counted.
# The sets 1 to 12 of `invoke` are left out for a reason of that kind: without 0670 their calls fail later and cost more units than fit into a block. 101 to 104 are smaller.
# 0688 and 0690 aren't in the list: they act only at the change of an epoch (epochs.sh). Same settings as check.sh
set -uo pipefail
ulimit -c 0; HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd); cd "$HERE"; BIN=${BIN:-$HERE/bin} S=${OUT:-$HERE/work/check}; . tools/upgrades.sh; export PYTHONDONTWRITEBYTECODE=1
run(){ # BLOCKS IDS RECORD
  local on=(); [ -z "$2" ] || on=("--activate=$2"); [ -s "$3" ] && return; mkdir -p "$1/files-reach"
  "$BIN/agave" "$1" "${on[@]}" --slots=6 --engine=serial "--files=$1/files-reach" "--record=$3.new" > "$3.log" 2>&1 && all_on "$3.log" "$2" && mv "$3.new" "$3" && find "${1:?}/files-reach" -delete || { echo "Agave stopped, see $3.log"; exit 1; }
}
one(){ # UPGRADE SETS
  local d a=0 b=0 h=0 k=0 x
  for d in "$S"/$2; do [ -s "$d/names.txt" ] || continue
    run "$d" '' "$d/agave-off.rec"; run "$d" "${ID[$1]}" "$d/agave-$1.rec"; x=$(python3 tools/differ.py "$d" "$d/agave-off.rec" "$d/agave-$1.rec" | head -1)
    [[ $x =~ results\ ([0-9]+)\ of\ ([0-9]+)\ the\ same,\ state\ hashes\ ([0-9]+)\ of\ ([0-9]+) ]] || { echo "$d: $x"; exit 1; }
    a=$((a + BASH_REMATCH[2] - BASH_REMATCH[1])) b=$((b + BASH_REMATCH[2])) h=$((h + BASH_REMATCH[4] - BASH_REMATCH[3])) k=$((k + BASH_REMATCH[4]))
  done; printf '%s changes %6d of %6d transactions and %3d of %3d state hashes in the sets %s\n' $1 $a $b $h $k "$2"; }
refused=0 sets=0 wide=0
for d in "$S"/runtime-2?; do
  [ -s "$d/names.txt" ] || continue; sets=$((sets + 1)) wide=$((wide + $(awk '$2 == "wide" && $3 > 64' "$d/names.txt" | wc -l))); mkdir -p "$d/files-reach"
  "$BIN/agave" "$d" --slots=6 --engine=serial "--files=$d/files-reach" "--record=$d/refused.rec" > "$d/refused.log" 2>&1 || refused=$((refused + 1)); find "${d:?}/files-reach" -delete
done; echo "0596: $wide transactions with 65 to 96 accounts in $sets sets. Without the upgrade Agave refuses a block in $refused of them"
for x in 0268 0582 0683; do one $x 'runtime-[1-6]'; done; for x in 0529 0565; do one $x 'math-*'; done; for x in 0648 0684 0685; do one $x 'loader-*'; done; one 0670 'invoke-1??'
