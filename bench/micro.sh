#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Each micro-benchmark loop on the proved VM, Agave 4.3.2's interpreter and its JIT: millions of
# instructions a second, best of 3 whole-process runs (each loop runs about 12M instructions).
cd "$(dirname "$0")"
python3 micro.py micro > /dev/null
R=${RUNNER:-../bazel-bin/runner/runner}
A=../agave/4.3/target/release/agave-run
ms() { # command... -> best wall time in ms
  local b=999999
  for _ in 1 2 3; do
    local s=$(date +%s%N); "$@" > /dev/null; local e=$(date +%s%N)
    local t=$(( (e - s) / 1000000 )); [ $t -lt $b ] && b=$t
  done
  echo $b
}
printf "%-8s %10s %8s %8s %8s   %s\n" loop insns ours agave jit "(M insns/s)"
for m in alu alu32 mem branch; do
  u=$($R micro/$m.bin | awk '{ print $4 }')
  o=$(ms $R micro/$m.bin); a=$(ms $A micro/$m.bin); j=$(ms env AGAVE_JIT=1 $A micro/$m.bin)
  awk -v m=$m -v u=$u -v o=$o -v a=$a -v j=$j 'BEGIN {
    printf "%-8s %10d %8.0f %8.0f %8.0f   ours in %.2fx the time of the interpreter\n", m, u, u/o/1000, u/a/1000, u/j/1000, o/a }'
done
