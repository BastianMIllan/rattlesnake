#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# recorded.sh WINDOW [PROGRAM] : recorded blocks of Solana's mainnet
#
#   1. PROGRAM (default twelve) with all upgrades switched off: every result and every state hash against what happened on the chain
#   2. Agave 4.5.1 and PROGRAM with all twelve switched on from the first block: every result and every state hash of one against the other
#   3. what the twelve change in these blocks: 2 against 1
#
# WINDOW is a folder with consecutive slots. research/one-hour/data/README.md says how to download or make one. With the upgrades the state differs from the real one sooner or later, and
# then a recorded block may not run any more. In our window that isn't so in the first 300 slots.
#
#   SLOTS=N  default 300         OUT=DIR for the results (default work/recorded, 3 GB while it runs)         BIN=DIR where build.sh put the programs
# Needs up to 10 GB of memory with our window of 300 slots.
set -uo pipefail
[ $# -ge 1 ] && [ -f "$1/slots.idx" ] || { sed -n '/^# recorded.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit 2; }
ulimit -c 0; ulimit -n 1048576 2> /dev/null; HERE=$(cd "$(dirname "$0")" && pwd); W=$(cd "$1" && pwd) P=${2:-twelve} BIN=${BIN:-$HERE/bin} O=${OUT:-$HERE/work/recorded} N=${SLOTS:-300}
. "$HERE/tools/upgrades.sh"; on=$(ids_of "$P"); mkdir -p "$O/files"; export FILES=$O CHOICES=${CHOICES:-31} PYTHONDONTWRITEBYTECODE=1
stop(){ echo "STOP: $1 stopped, see $2"; grep -av ^RESULT "$2" | tail -3 | cut -c1-300; exit 1; }
blocks(){ python3 -c "import struct,sys; r=open(sys.argv[1],'rb').read(384*(int(sys.argv[2])+1)); print(sum(not r[384*i+16]&1 for i in range(1,int(sys.argv[2])+1)))" "$W/slots.idx" "$N"; }
n=$(blocks)
"$HERE/tools/fang.sh" "$BIN/$P" "$W" - "--slots=$N" > "$O/$P-chain.log" 2>&1 || stop "$P" "$O/$P-chain.log"
echo "1. $P, all off, against the chain: $(python3 -c "import json,sys; r=[json.loads(l[7:]) for l in open(sys.argv[1],errors='replace') if l.startswith('RESULT ')][-1]; print('results of %d transactions and state hashes of %d blocks, all the same'%(r['judge']['receipts'],r['blocks']))" "$O/$P-chain.log")"
"$HERE/tools/fang.sh" "$BIN/$P" "$W" "$O/$P-off.rec" "--slots=$N" > "$O/$P-off.log" 2>&1 || stop "$P" "$O/$P-off.log"
if [ ! -s "$O/agave-$N.rec" ] || [ "$P" != twelve ]; then
  "$BIN/agave" "$W" "--activate=$on" "--slots=$N" --engine=agave --threads=8 --checks=4 "--files=$O/files" "--record=$O/agave.new" > "$O/agave.log" 2>&1 && all_on "$O/agave.log" "$on" || stop agave "$O/agave.log"
  mv "$O/agave.new" "$O/agave-$N.rec"; find "${O:?}/files" -mindepth 1 -delete
fi
"$HERE/tools/fang.sh" "$BIN/$P" "$W" "$O/$P-on.rec" "--slots=$N" "--activate=$on" > "$O/$P-on.log" 2>&1 && all_on "$O/$P-on.log" "$on" || stop "$P" "$O/$P-on.log"
echo "2. all on, Agave against $P: $(python3 "$HERE/tools/differ.py" "$O/agave-$N.rec" "$O/$P-on.rec" "$n")"
echo "3. Agave with all on, against $P with all off: $(python3 "$HERE/tools/differ.py" "$O/$P-off.rec" "$O/agave-$N.rec" "$n")"
