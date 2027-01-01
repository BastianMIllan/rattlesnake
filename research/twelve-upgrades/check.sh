#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# check.sh [all] [PROGRAM ...] : makes test blocks, lets Agave 4.5.1 and our engine run them with the upgrades switched on, and compares every result and every state hash
#
#   ./check.sh                 a part of the test blocks, for the program twelve
#   ./check.sh all             all of them. That's the table in README.md
#   ./check.sh all choices     with five choices of Anza switched on (CHOICES=N for some of them, see engine/choices.patch; default 31, all)
#   ./check.sh all ai-loader   what one AI handed in, with its own upgrades and its own test blocks. Also ai-0670, ai-runtime, ai-last
#
# The kinds of test blocks. Each set has 6 blocks, and comes from a number, so it is the same everywhere:
#   off      the four kinds below with all upgrades switched off
#   runtime  programs that call programs: to nine levels, around 64 instructions, with up to 96 accounts, and what stands in the registers (0268, 0582, 0596, 0683)
#   math     calls of the two kinds of arithmetic, good and bad (0529, 0565)
#   loader   deploy, upgrade, extend, close and freeze programs, from outside and from inside a program (0648, 0684, 0685)
#   invoke   the new call from one program to another, good and bad (0670)
#   price    1 to 60 accounts handed on with the old call and with the new one (0670)
# 0688 and 0690 act only at the change of an epoch: epochs.sh
#
#   KINDS="invoke price"  only these kinds
#   OUT=DIR for the blocks and results (default work/check, up to 1 GB), BIN=DIR where build.sh put the programs. SIDE=N sets at a time (default 3, about 500 MB of memory each)
# Needs python3 with the package `cryptography`, for the signatures, and libzstd.
set -uo pipefail
case "${1:-}" in -h|--help) sed -n '/^# check.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
ulimit -c 0; HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); ROOT=$HERE; until [ -f "$ROOT/MODULE.bazel" ] || [ "$ROOT" = / ]; do ROOT=$(dirname "$ROOT"); done
cd "$HERE"; BIN=${BIN:-$HERE/bin} S=${OUT:-$HERE/work/check} SIDE=${SIDE:-3}; . tools/upgrades.sh
off='runtime-1 math-1 loader-1 invoke-101' runtime='1 21' math='1' loader='1 2' invoke='101' price='1'
[ "${1:-}" != all ] || { shift; off='runtime-1 runtime-2 runtime-3 math-1 math-2 math-3 loader-1 loader-2 loader-3 invoke-101 invoke-102 invoke-103 invoke-104'
  runtime='1 2 3 4 5 6 21 22 23 24 25 26' math='1 2 3 4 5 6' loader=$(seq 1 12) invoke=$(seq 1 12); }
[ $# -gt 0 ] || set -- twelve
for p in agave "$@"; do [ -x "$BIN/$p" ] || { echo "STOP: $BIN/$p is missing. ./build.sh $p builds it"; exit 1; }; done
python3 -c 'import cryptography' 2> /dev/null || { echo 'STOP: python3 has no package `cryptography`'; exit 1; }
mkdir -p "$S"; [ -d "$S/frame" ] || { mkdir -p "$S/frame.new"; tar xJf "$ROOT/research/nasdaq-day/frame.tar.xz" -C "$S/frame.new"; mv "$S/frame.new" "$S/frame"; }
blocks(){ # KIND NUMBER : makes the test blocks
  local d=$S/$1-$2 a=() v=(); [ ! -s "$d/names.txt" ] || return 0
  case $1 in
    runtime) a=(genrun.py "$S/frame" "$d" $2 programs/nest_v0.so programs/nest_v3.so); [ $2 -lt 20 ] || v=(WIDE=1);;
    math) a=(genmath.py "$S/frame" "$d" $2);;
    loader) a=(genload.py "$S/frame" "$d" $2 programs/forward.so);;
    invoke) a=(gen670.py "$S/frame" "$d" $2); [ $2 -lt 100 ] || v=(MANY=100);;
    price) a=(gen670b.py "$S/frame" "$d" programs/forward.so programs/new.so programs/fixed.so programs/callee.so);;
  esac
  env "${v[@]}" PYTHONDONTWRITEBYTECODE=1 python3 "tools/${a[0]}" "${a[@]:1}" > "$d.log" 2>&1 || { rm -f "$d/names.txt"; return 1; }
}
agave(){ # KIND NUMBER SET IDS : what Agave makes of them, once for each set of upgrades
  local d=$S/$1-$2 on=(); [ ! -s "$d/agave-$3.rec" ] || return 0; [ -z "$4" ] || on=("--activate=$4"); mkdir -p "$d/files-$3"
  "$BIN/agave" "$d" "${on[@]}" --slots=6 --engine=serial "--files=$d/files-$3" "--record=$d/agave-$3.new" > "$d-agave-$3.log" 2>&1 && all_on "$d-agave-$3.log" "$4" && mv "$d/agave-$3.new" "$d/agave-$3.rec" && find "${d:?}/files-$3" -delete
}
one(){ # PROGRAM SHOWN KIND NUMBER
  local d=$S/$3-$4 ids='' set=off on=(); if [ $2 != off ]; then ids=$(ids_of $1) set=$(case $1 in ai-*) echo $1;; *) echo twelve;; esac); on=("--activate=$ids"); fi; local r=$d/$1-$set.rec
  ( flock 8; blocks $3 $4 || { echo "$2 $3 $4: the blocks couldn't be made, see $d.log"; exit 1; }; agave $3 $4 $set "$ids" || { echo "$2 $3 $4: Agave stopped, see $d-agave-$set.log"; exit 1; } ) 8> "$d.lock" || return
  rm -f "$r"; FILES=$S CHOICES=${CHOICES:-31} tools/fang.sh "$BIN/$1" "$d" "$r" --slots=6 "${on[@]}" > "$d-$1-$set.log" 2>&1 && all_on "$d-$1-$set.log" "$ids" || { echo "$2 $3 $4: $1 stopped, see $d-$1-$set.log"; return; }
  echo "$2 $3 $4: $(PYTHONDONTWRITEBYTECODE=1 python3 tools/differ.py "$d" "$d/agave-$set.rec" "$r" "$d-$1-$set.txt")"; }

bad=0
for p in "$@"; do
  case $p in ai-0670) kinds='invoke price' o=invoke;; ai-loader) kinds=loader o=loader;; ai-runtime) kinds=runtime o=runtime;; ai-last) kinds=math o=math;; *) kinds='runtime math loader invoke price' o=;; esac
  kinds=${KINDS:-$kinds}; rm -f "$S/$p.txt"; n(){ [ $(jobs -rp | wc -l) -lt $SIDE ] || wait -n; }
  { for x in $off; do [[ -z ${KINDS:-} && $x == $o* ]] && { one $p off ${x%-*} ${x#*-} & n; }; done; for k in $kinds; do for s in ${!k}; do one $p $k $k $s & n; done; done; wait; } > "$S/$p.txt"
  python3 - "$p" "$S" "$(case $p in ai-*) echo $p;; *) echo twelve;; esac)" <<'P' || bad=1
import collections, re, sys
p, s, on = sys.argv[1:]; t = collections.OrderedDict((k, [0] * 4) for k in ('off', 'runtime', 'math', 'loader', 'invoke', 'price')); why = collections.defaultdict(collections.Counter); stopped = []
for l in open('%s/%s.txt' % (s, p)):
    m = re.match(r'(\w+) (\w+) (\d+): results (\d+) of (\d+) the same, state hashes (\d+) of (\d+)', l)
    if not m: stopped.append(l.strip()); continue
    for i in range(4): t[m[1]][i] += int(m[i + 4])
    for x in open('%s/%s-%s-%s-%s.txt' % (s, m[2], m[3], p, 'off' if m[1] == 'off' else on)): why[m[1]][x.split('\t')[1]] += 1
print('== ' + p)
for k, (a, b, c, d) in t.items():
    if b: print('%-8s results %6s of %6s the same, state hashes %2d of %2d' % (k, format(a, ','), format(b, ','), c, d))
    for x, n in why[k].most_common(12): print('           %6d  %s' % (n, x))
for l in stopped: print('NOT FINISHED: ' + l)
sys.exit(bool(stopped))
P
done
exit $bad
