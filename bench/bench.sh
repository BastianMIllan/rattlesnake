#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Times Agave's interpreter, Agave's JIT and the proved VM on the same runs: only the time spent
# executing (no loading, no JIT compiling, no output). Best of R repeats for each. Agave is 4.3.2
# here (`cargo build --release` in ../agave/4.3), and the input of each program is one region.
# Usage: ./bench.sh [cases per program] [repeats]
cd "$(dirname "$0")"
N=${1:-3000}
R=${2:-5}
AGAVE=../agave/4.3/target/release/agave-run
RUNNER=../bazel-bin/runner/runner
. ../difftest/crates.sh
P=$(crate_dir solana-program-binaries-4.3.2)/src/programs || exit 1
mkdir -p work
declare -A SO=([ptoken]=spl_p_token-1.0.0.so [token2022]=spl_token_2022-10.0.0.so [stake]=core_bpf_stake-5.1.0.so
  [memo3]=spl_memo-3.0.0.so [ata]=spl_associated_token_account-1.1.1.so [config]=core_bpf_config-3.0.0.so)

best() { # command... -> "units ns" of the fastest repeat
  local b="" u
  for _ in $(seq "$R"); do
    set -- "$@"
    read -r _ _ _ u _ t < <("$@")
    if [ -z "$b" ] || [ "$t" -lt "$b" ]; then b=$t; fi
  done
  echo "$u $b"
}

row() { # name so cases
  read -r u o < <(best "$RUNNER" time "$2" "$3")
  read -r _ a < <(best "$AGAVE" time "$2" "$3")
  read -r _ j < <(best env AGAVE_JIT=1 "$AGAVE" time "$2" "$3")
  awk -v n="$1" -v u="$u" -v o="$o" -v a="$a" -v j="$j" 'BEGIN {
    printf "%-14s %12d %9.1f %9.1f %9.1f   %5.2fx %6.2fx\n", n, u, u/o*1000, u/a*1000, u/j*1000, o/a, o/j }'
}

printf "%-14s %12s %9s %9s %9s   %6s %7s\n" program "compute units" "ours" "agave" "jit" "vs int" "vs jit"
printf "%-14s %12s %9s %9s %9s\n" "" "" "M CU/s" "M CU/s" "M CU/s"
for name in ptoken token2022 stake memo3 ata config; do
  [ -f work/$name.bin ] || python3 ../difftest/inputs.py $name $N 1 work/$name.bin one-region
  row $name $P/${SO[$name]} work/$name.bin
done
for f in lean/counter lean/vault lean/amm lean/lending lean/dutchauction lean/bondingcurve; do
  in=$f.bin; [ -f "$in" ] || in=work/config.bin
  row "lean:$(basename $f)" $f.so $in
done
