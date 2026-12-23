#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# lean-svm's compiled programs (sBPF v3) on Agave's interpreter, Agave's JIT and the proved VM.
# Usage: ./lean-check.sh [inputs per program] [seed]
cd "$(dirname "$0")"
N=${1:-2000}
SEED=${2:-1}
AGAVE=../agave/target/release/agave-run
RUNNER=../bazel-bin/runner/runner
D=lean
python3 ../difftest/elfs.py pack $D/all.bin $D/*.so
paste -d'|' <(ls $D/*.so | xargs -n1 basename) <($AGAVE load $D/all.bin | sed "s/ #.*//") <($RUNNER load $D/all.bin | sed "s/ #.*//") \
  | awk -F'|' '{ printf "  %-6s %-22s %s\n", ($2 == $3 ? "same" : "DIFFER"), $1, $2 }'
python3 ../difftest/inputs.py config $N $SEED $D/in.bin
for f in $D/*.so; do
  [ -f "$D/$(basename $f .so).bin" ] && in=$D/$(basename $f .so).bin || in=$D/in.bin
  $AGAVE exec $f $in > $D/ea.txt &
  AGAVE_JIT=1 $AGAVE exec $f $in > $D/ej.txt 2> /dev/null &
  $RUNNER exec $f $in > $D/eo.txt
  wait
  python3 ../difftest/v3cmp.py "$(basename $f .so)" $D/ea.txt $D/ej.txt $D/eo.txt
  # The runs that reach a syscall that the spec doesn't model, up to that syscall.
  python3 ../difftest/unmodeled.py exec "$(basename $f .so)" $in $D/eo.txt $AGAVE $RUNNER $f | grep -v "unmodeled 0 " | sed 's/^/      /'
  tail -n +2 $D/eo.txt | awk '{ print $2, $3 }' | sort | uniq -c | sort -rn | head -3 | sed 's/^/      /'
done
