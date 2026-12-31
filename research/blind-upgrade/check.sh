#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# check.sh [all] [blind|corrected ...] : makes test blocks, lets Anza's version of SIMD-0706 and ours run them, and compares every result and every state hash
#
#   ./check.sh                 a part of the test blocks, with the version built from the text (`blind`) and then with the corrected one
#   ./check.sh all             all of them, for each of the two versions. That's the table in README.md
#   ./check.sh all blind       only that version
#
# The four kinds of test blocks:
#   off        the upgrade is switched off: our version against Agave 4.5.1 as published
#   all        deploy, upgrade, extend and call programs, many of them with calls that the upgrade forbids
#   noextend   the same without ExtendProgram
#   freeze     without ExtendProgram, but with programs that are made final, get a new authority or are closed
#
#   OUT=DIR for the blocks and results (default work/check, up to 1 GB), BIN=DIR where build.sh put the programs. SIDE=N sets at a time (default 3)
# Needs python3 with the package `cryptography`, for the signatures.
set -uo pipefail
case "${1:-}" in -h|--help) sed -n '/^# check.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
ulimit -c 0; HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); cd "$HERE"; BIN=${BIN:-$HERE/bin} S=${OUT:-$HERE/work/check} SIDE=${SIDE:-3}
off='1' all='1 2' noextend='1' freeze='21'
[ "${1:-}" != all ] || { shift; off='1 2 3 4' all=$(seq 1 12) noextend=$all freeze='21 22 23 24'; }
THEIRS=--activate=H5hLYYo9dfybeLVAyD9zBAf7CdWSqi1MFR9gYba1tWFZ OURS=--activate=Ft1oWKGJUqiM7eXqqp5R2NEyqizjvxb5MwqdENpDe1gN
versions=("$@"); [ $# -gt 0 ] || versions=(blind corrected)
for p in agave anza "${versions[@]}"; do [ -x "$BIN/$p" ] || { echo "STOP: $BIN/$p is missing. ./build.sh $p builds it"; exit 1; }; done
python3 -c 'import cryptography' 2> /dev/null || { echo 'STOP: python3 has no package `cryptography`'; exit 1; }
mkdir -p "$S"; [ -d "$S/frame" ] || { mkdir -p "$S/frame.new"; tar xJf ../nasdaq-day/frame.tar.xz -C "$S/frame.new"; mv "$S/frame.new" "$S/frame"; }
one(){ # VERSION KIND SEED
  local v=$1 d=$S/$2-$3 p=$BIN/anza on=$THEIRS on2=$OURS f=(); [ $2 != off ] || { p=$BIN/agave on= on2=; }
  if [ ! -s "$d/ref.rec" ]; then
    case $2 in noextend) f=(NO_EXTEND=1);; freeze) f=(NO_EXTEND=1 FREEZE=1);; esac
    env "${f[@]}" python3 tools/gen.py "$S/frame" "$d" $3 tools/memo1.so > "$d.log" && mkdir -p "$d/files" &&
      "$p" "$d" $on --slots=6 --engine=serial "--files=$d/files" "--record=$d/ref.new" >> "$d.log" 2>&1 && mv "$d/ref.new" "$d/ref.rec" || { echo "$2 $3: Agave stopped, see $d.log"; return; }
  fi
  rm -f "${d:?}/${v:?}.rec"
  FILES=$S tools/fang.sh "$BIN/$v" "$d" "$d/$v.rec" --slots=6 $on2 > "$d-$v.log" 2>&1 || { echo "$2 $3: $v stopped, see $d-$v.log"; return; }
  python3 tools/look.py "$d" "$d/ref.rec" "$d/$v.rec" > "$d-$v.txt"; echo "$2 $3: $(head -1 "$d-$v.txt")"; }

for v in "${versions[@]}"; do
  for kind in off all noextend freeze; do for s in ${!kind}; do one $v $kind $s & [ $(jobs -rp | wc -l) -lt $SIDE ] || wait -n; done; done > "$S/$v.txt"; wait
  python3 - "$v" "$S/$v.txt" <<'P'
import re,sys,collections
t=collections.OrderedDict((k,[0]*4) for k in ('off','all','noextend','freeze')); bad=[]
for l in open(sys.argv[2]):
    m=re.match(r'(\w+) \d+: state hashes the same: (\d+) of (\d+) \| results the same: (\d+) of (\d+)',l)
    if not m: bad.append(l.strip()); continue
    for i in range(4): t[m[1]][i]+=int(m[i+2])
print('== '+sys.argv[1])
for k,(a,b,c,d) in t.items(): print('%-9s results %7s of %7s the same, state hashes %2d of %2d'%(k,format(c,','),format(d,','),a,b))
for l in bad: print('NOT FINISHED:',l)
P
  cat $(for s in $all; do echo "$S/all-$s-$v.txt"; done) | awk '/^ / {n[$2]+=$1} END {for (k in n) print "          differences: " n[k] " " k}'
done
