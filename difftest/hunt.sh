#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Bug hunt: every case runs on Agave 4.5.1's interpreter, on Agave's JIT (what validators run) and
# on the proved VM, and `hunt.py` saves each disagreement to finds/ as a case that can be
# run again on its own. Each round runs JOBS seeds of generated programs with syscalls, JOBS seeds
# of generated programs with calls and memory, the same cases once more with their input split into
# regions (`split.py`), and generated inputs for 10 real mainnet programs.
# With V3=1 the generated programs are sBPF version 3 ones (32-bit jumps, relative calls, static
# syscalls, callx on dst), run by `agave-run v3` and `runner v3`, and the real programs are left out.
# Runs that reach a syscall the spec does not model are compared up to it (`unmodeled.py`).
# Usage: [V3=1] ./hunt.sh [rounds] [cases per job] [jobs] [first seed]
cd "$(dirname "$0")"
ROUNDS=${1:-1}
N=${2:-100000}
JOBS=${3:-8}
FIRST=${4:-20000}
AGAVE=../agave/target/release/agave-run
RUNNER=../bazel-bin/runner/runner
. ./crates.sh
R=$(crate_dir solana-program-binaries-4.5.1)/src/programs || exit 1
V3ARG=""; GEN=gen; KIND=cases
[ "${V3:-0}" = 1 ] && { V3ARG=v3; GEN=gen3; KIND=cases3; }
declare -A SO=(
  [memo1]=spl_memo-1.0.0.so [memo3]=spl_memo-3.0.0.so [memo4]=spl_memo-4.0.0.so
  [ptoken]=spl_p_token-1.0.0.so [token2022]=spl_token_2022-10.0.0.so [config]=core_bpf_config-3.0.0.so
  [stake]=core_bpf_stake-5.1.0.so [alt]=core_bpf_address_lookup_table-3.0.0.so
  [feature]=core_bpf_feature_gate-0.0.1.so [ata]=spl_associated_token_account-1.1.1.so
)
mkdir -p hunt finds
cargo build --release -q --offline || exit 1

three() {  # mode label cases [program]: the three answers, then the comparison
  local mode=$1 label=$2 c=$3 so=$4
  if [ "$mode" = exec ]; then
    "$AGAVE" exec "$so" "$c" > "hunt/$label.a" && AGAVE_JIT=1 "$AGAVE" exec "$so" "$c" > "hunt/$label.j" 2> /dev/null \
      && "$RUNNER" exec "$so" "$c" > "hunt/$label.o"
  else
    "$AGAVE" $V3ARG "$c" > "hunt/$label.a" && AGAVE_JIT=1 "$AGAVE" $V3ARG "$c" > "hunt/$label.j" 2> /dev/null \
      && "$RUNNER" $V3ARG "$c" > "hunt/$label.o"
  fi || { echo "$label BROKEN: a VM failed"; return; }
  python3 hunt.py "$mode" "$label" "$c" "hunt/$label.a" "hunt/$label.j" "hunt/$label.o" finds "$so"
  python3 unmodeled.py "$mode" "$label" "$c" "hunt/$label.o" "$AGAVE" "$RUNNER" $so || echo "$label BROKEN: unmodeled.py"
  rm -f "$c" "hunt/$label".[ajo]
}

S=$(date +%s)
for round in $(seq 0 $((ROUNDS - 1))); do
  base=$((FIRST + round * 1000))
  for s in $(seq "$base" $((base + JOBS - 1))); do
    ( ./target/release/difftest $GEN-sys "$N" "$s" "hunt/s$s.bin" && python3 split.py "hunt/s$s.bin" "hunt/ss$s.bin" "$s" \
      && three $KIND "$GEN-sys-$s" "hunt/s$s.bin" && three $KIND "split-$GEN-sys-$s" "hunt/ss$s.bin" ) &
    ( ./target/release/difftest $GEN "$N" "$s" "hunt/g$s.bin" "hunt/g$s.ref" && rm -f "hunt/g$s.ref" \
      && python3 split.py "hunt/g$s.bin" "hunt/gs$s.bin" "$s" \
      && three $KIND "$GEN-$s" "hunt/g$s.bin" && three $KIND "split-$GEN-$s" "hunt/gs$s.bin" ) &
  done
  [ -n "$V3ARG" ] && { wait; continue; }
  for p in "${!SO[@]}"; do
    ( python3 inputs.py "$p" $((N / 5)) "$base" "hunt/$p$base.bin" && three exec "$p-$base" "hunt/$p$base.bin" "$R/${SO[$p]}" ) &
  done
  wait
done > hunt/log.txt
awk '/BROKEN/ { print; broken++ }
     / runs / || / unmodeled / { for (i = 2; i < NF; i += 2) t[$i] += $(i + 1) }
     END { printf "HUNT: %d runs; JIT vs interpreter: %d same, %d differ only in memory after running out of budget, %d DIFFER, %d set aside (a function past the end, which no real loader makes); proved VM vs interpreter: %d same, %d DIFFER, %d reached an unmodeled syscall (up to it: %d same, %d DIFFER); %d broken\n",
             t["runs"], t["jit-same"], t["jit-budget-memory"], t["jit-diff"], t["jit-outside"], t["ours-same"], t["ours-diff"], t["ours-nm"], t["upto-same"], t["upto-diff"], broken }' hunt/log.txt
ls finds | grep -c "\.txt$" | sed "s/^/saved reproducers in finds\/: /"
echo "seconds $(( $(date +%s) - S ))"
