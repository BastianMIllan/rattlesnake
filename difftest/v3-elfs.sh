#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# sBPF version 3 ELFs against Agave 4.3.2: every version 3 test program of solana-sbpf 0.21.1,
# 0.23.0, 0.26.0 and 0.32.0, (1) loaded as is, (2) run on random inputs by Agave's interpreter,
# Agave's JIT and the proved VM, and (3) damaged copies of each, loaded by both loaders.
# Usage: ./v3-elfs.sh [inputs per program] [damaged copies per program] [seed]
cd "$(dirname "$0")"
N=${1:-2000}
M=${2:-4000}
SEED=${3:-1}
. ./crates.sh
ELFS=""
for v in 0.21.1 0.23.0 0.26.0 0.32.0; do
  ELFS="$ELFS $(crate_dir solana-sbpf-$v)/tests/elfs/*.so" || exit 1
done
AGAVE=../agave/target/release/agave-run
RUNNER=../bazel-bin/runner/runner
D=elfs3
mkdir -p $D
rm -f $D/*.so
for f in $ELFS; do
  [ "$(od -An -tu4 -j48 -N4 "$f" | tr -d ' ')" = 3 ] || continue
  h=$(sha256sum "$f" | cut -c1-8)
  v=$(echo "$f" | sed 's/.*solana-sbpf-\([0-9.]*\)\/.*/\1/')
  ls $D/*-$h.so > /dev/null 2>&1 || cp "$f" "$D/$(basename "$f" .so)-$v-$h.so"
done
FILES=$(ls $D/*.so)
echo "== $(echo $FILES | wc -w) distinct version 3 ELFs"

echo "== 1. loaded as is"
python3 elfs.py pack $D/all.bin $FILES
$AGAVE load $D/all.bin | sed "s/ #.*//" > $D/la.txt
$RUNNER load $D/all.bin | sed "s/ #.*//" > $D/lo.txt
paste -d'|' <(echo "$FILES" | xargs -n1 basename) $D/la.txt $D/lo.txt | awk -F'|' '
  { if ($2 == $3) { s++; printf "  same   %-40s %s\n", $1, $2 } else { b++; printf "  DIFFER %-40s agave `%s` ours `%s`\n", $1, $2, $3 } }
  END { printf "LOAD: %d same, %d differ\n", s, b }'

echo "== 2. run on $N inputs each"
bad=0
python3 inputs.py config $N $SEED $D/in.bin
for f in $FILES; do
  $AGAVE exec $f $D/in.bin > $D/ea.txt &
  AGAVE_JIT=1 $AGAVE exec $f $D/in.bin > $D/ej.txt 2> /dev/null &
  $RUNNER exec $f $D/in.bin > $D/eo.txt
  wait
  python3 v3cmp.py "$(basename $f .so)" $D/ea.txt $D/ej.txt $D/eo.txt || bad=$((bad + 1))
done
echo "RUN: $bad programs with a difference"

echo "== 3. $M damaged copies each"
total=0; same=0; other=0; diff=0; loaded=0
for f in $FILES; do
  python3 elfs.py mutate $D/m.bin "$SEED" "$M" "$f"
  $AGAVE load $D/m.bin > $D/ma.txt &
  $RUNNER load $D/m.bin > $D/mo.txt
  wait
  sed "s/ #.*//" $D/ma.txt > $D/ma2.txt
  sed "s/ #.*//" $D/mo.txt > $D/mo2.txt
  read t s k b a < <(paste -d'|' $D/ma2.txt $D/mo2.txt $D/mo.txt | awk -F'|' -v name="$(basename $f .so)" '
    { t++
      if ($1 == $2) { s++; if ($1 ~ /^1/) acc++ }
      else if ($3 ~ /unsupported sBPF version/) k++
      else { b++; if (b <= 3) print "  DIFF " name " #" NR ": agave `" $1 "` ours `" $2 "`" > "/dev/stderr" } }
    END { print t+0, s+0, k+0, b+0, acc+0 }')
  printf "  %-40s %5d copies: %5d same (%d loaded), %4d other version, %d differ\n" "$(basename $f .so)" $t $s $a $k $b
  total=$((total + t)); same=$((same + s)); other=$((other + k)); diff=$((diff + b)); loaded=$((loaded + a))
done
echo "DAMAGED: $total ELFs, $same loaded or refused alike ($loaded of them loaded), $other other versions, $diff differ"
