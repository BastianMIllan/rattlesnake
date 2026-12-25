#!/bin/bash
# Fetches nyk's fd-mldsa44 and builds it as bin/nyk. compare.sh then runs it too.
# Needs gcc and a processor with AVX-512 (F, DQ, BW, VL and VBMI): this checker has no other code.
set -euo pipefail
cd "$(dirname "$0")"
commit=913ea32d6a9eb1346a5e034b3940e6a384ec398f
grep -q -w avx512vbmi /proc/cpuinfo || { echo "This processor has no AVX-512 VBMI."; exit 1; }
src=${CARGO_TARGET_DIR:-target}/fd-mldsa44
[ -d "$src/.git" ] || git init -q "$src"
git -C "$src" fetch -q --depth 1 https://github.com/0xNyk/fd-mldsa44 "$commit"
git -C "$src" checkout -q --detach "$commit"
mkdir -p bin
gcc -O3 -march=native -std=c11 -I"$src/include" -I"$src/src" -o bin/nyk nyk/runner.c "$src/src/fd_mldsa44.c"
echo bin/nyk
