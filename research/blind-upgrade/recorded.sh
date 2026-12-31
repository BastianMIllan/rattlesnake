#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# recorded.sh WINDOW [blind|corrected] : real traffic of Solana with the upgrade switched on from the first block. Anza's version runs it, then ours, and every
# result and every state hash is compared
#
# WINDOW is a recorded hour. research/one-hour/data/README.md says how to download or make one. With the upgrade the state soon differs from the real one, and
# at some point a recorded block can't be run any more, because somebody in it can't pay or because it costs more than a block may now. Anza's version finds
# this block, and both versions run up to there.
#
#   SLOTS=N  only N slots         OUT=DIR for the results (default work/recorded, up to 1 GB)        BIN=DIR where build.sh put the programs
# Needs up to 16 GB of memory. One recorded hour takes 5 to 25 minutes here.
set -uo pipefail
[ $# -ge 1 ] && [ -f "$1/slots.idx" ] || { sed -n '/^# recorded.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit 2; }
ulimit -c 0; ulimit -n 1048576 2> /dev/null; HERE=$(cd "$(dirname "$0")" && pwd); W=$(cd "$1" && pwd) V=${2:-blind} BIN=${BIN:-$HERE/bin} O=${OUT:-$HERE/work/recorded}
mkdir -p "$O/files"; n=(); [ -z "${SLOTS:-}" ] || n=("--slots=$SLOTS")
theirs(){ "$BIN/anza" "$W" --activate=H5hLYYo9dfybeLVAyD9zBAf7CdWSqi1MFR9gYba1tWFZ "$@" --engine=agave --threads=8 --checks=4 "--files=$O/files" "--record=$O/anza.rec" > "$O/anza.log" 2>&1; }
if ! theirs "${n[@]}"; then
  bad=$(sed -n 's/^WRONG slot \([0-9]*\).*/\1/p' "$O/anza.log"); [ -n "$bad" ] || { tail -2 "$O/anza.log"; exit 1; }
  first=$(python3 -c "import struct,sys;print(struct.unpack('<Q',open(sys.argv[1],'rb').read(8))[0])" "$W/slots.idx")
  n=("--slots=$((bad - first - 1))"); echo "slot $bad can't be run any more: $(sed -n 's/^WRONG slot [0-9]*: //p' "$O/anza.log"). Both run the ${n[0]#*=} slots before it"
  theirs "${n[@]}" || { tail -2 "$O/anza.log"; exit 1; }
fi
FILES=$O "$HERE/tools/fang.sh" "$BIN/$V" "$W" "$O/$V.rec" --activate=Ft1oWKGJUqiM7eXqqp5R2NEyqizjvxb5MwqdENpDe1gN "${n[@]}" > "$O/$V.log" 2>&1 || { grep -v ^RESULT "$O/$V.log" | tail -3; exit 1; }
if cmp "$O/anza.rec" "$O/$V.rec"; then echo "$V: the same as Anza's version, byte for byte: $(grep -h ^RECORDED "$O/$V.log" | sed 's/^RECORDED //; s/bank hashes/state hashes/; s/receipts/results/')"
else echo "$V: DIFFERENT"; s=${n[0]:-=16384}; python3 "$HERE/tools/compare.py" "$W" "${s#*=}" "$O/anza.rec" "$O/$V.rec" | head -20; exit 1; fi
