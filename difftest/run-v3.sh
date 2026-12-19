#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# sBPF version 3 against Agave: ./run-v3.sh [N] [seed] [gen3|gen3-sys]
# Makes N random version 3 cases, runs them through Agave 4.3.2 (`agave-run v3`) and through the
# proved VM (`runner v3`), and compares the answers.
set -e
cd "$(dirname "$0")"
N=${1:-10000}
SEED=${2:-1}
MODE=${3:-gen3}
OUT=${OUT:-runs/v3-$MODE-$SEED}
mkdir -p "$OUT"
./target/release/difftest "$MODE" "$N" "$SEED" "$OUT/cases.bin"
../agave/target/release/agave-run v3 "$OUT/cases.bin" > "$OUT/agave.txt"
../bazel-bin/runner/runner v3 "$OUT/cases.bin" > "$OUT/ours.txt"
./target/release/difftest cmp "$OUT/cases.bin" "$OUT/agave.txt" "$OUT/ours.txt"
