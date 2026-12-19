#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Differential test: JOBS seeds in parallel, N cases each, through Solana's VM and the proved VM.
# Usage: ./run.sh [N per seed] [jobs] [first seed]
set -e
cd "$(dirname "$0")"
N=${1:-200000}
JOBS=${2:-16}
FIRST=${3:-100}
RUNNER=../bazel-bin/runner/runner
mkdir -p runs
cargo build --release -q
seeds=$(seq "$FIRST" $((FIRST + JOBS - 1)))
for s in $seeds; do
  ( ./target/release/difftest gen "$N" "$s" "runs/c$s.bin" "runs/a$s.txt" \
    && "$RUNNER" "runs/c$s.bin" > "runs/o$s.txt" \
    && ./target/release/difftest cmp "runs/c$s.bin" "runs/a$s.txt" "runs/o$s.txt" > "runs/r$s.txt" && (grep -q "^0 mismatches" "runs/r$s.txt" && rm -f "runs/c$s.bin" "runs/a$s.txt" "runs/o$s.txt" || true) ) &
done
wait
for s in $seeds; do cat "runs/r$s.txt"; done | awk '
  /verifier verdicts compared/ { v += $1; r += $5 }
  /^runs that changed memory/ { c += $5 }
  /^runs that stopped inside a call/ { d += $7 }
  /^runs with calls that exited/ { e += $6 }
  / mismatches$/ { m += $1 }
  /^case / { print }
  END { printf "TOTAL: %d verifier verdicts, %d verified runs, %d changed memory, %d stopped inside a call, %d with calls exited, %d mismatches\n", v, r, c, d, e, m }'
for s in $seeds; do grep -h "^outcomes" "runs/r$s.txt"; done | head -2
