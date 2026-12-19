#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Differential test with syscalls: JOBS seeds in parallel, N cases each, through Agave 4.3.2's real
# runtime (`agave-run`: the sBPF VM with Agave's syscalls) and the proved VM.
# Usage: ./run-sys.sh [N per seed] [jobs] [first seed]
set -e
cd "$(dirname "$0")"
N=${1:-200000}
JOBS=${2:-16}
FIRST=${3:-1000}
RUNNER=../bazel-bin/runner/runner
AGAVE=../agave/target/release/agave-run
mkdir -p runs
cargo build --release -q --offline
seeds=$(seq "$FIRST" $((FIRST + JOBS - 1)))
for s in $seeds; do
  ( ./target/release/difftest gen-sys "$N" "$s" "runs/sc$s.bin" \
    && "$AGAVE" "runs/sc$s.bin" > "runs/sa$s.txt" \
    && "$RUNNER" "runs/sc$s.bin" > "runs/so$s.txt" \
    && ./target/release/difftest cmp "runs/sc$s.bin" "runs/sa$s.txt" "runs/so$s.txt" > "runs/sr$s.txt" \
    && (grep -q "^0 mismatches" "runs/sr$s.txt" && rm -f "runs/sc$s.bin" "runs/sa$s.txt" "runs/so$s.txt" || true) ) &
done
wait
for s in $seeds; do cat "runs/sr$s.txt"; done | awk '
  /verifier verdicts compared/ { v += $1; r += $5 }
  /^runs that changed memory/ { c += $5 }
  /^runs that logged/ { l += $4 }
  /^runs skipped/ { k += $10 }
  / mismatches$/ { m += $1 }
  /^case / { print }
  END { printf "TOTAL: %d verifier verdicts, %d verified runs, %d changed memory, %d logged, %d skipped (not modeled), %d mismatches\n", v, r, c, l, k, m }'
for s in $seeds; do grep -h "^outcomes" "runs/sr$s.txt"; done | head -1 | tr ',' '\n' | grep syscall
