#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Compiles lean-svm's example programs (Lean 4 -> sBPF v3) with lean-svm's own compiler, into
# bench/lean/. Needs a checkout of lean-svm and its Lean toolchain.
# Usage: ./build-lean-programs.sh [lean-svm folder, by default ../../lean-svm]
cd "$(dirname "$0")"
OUT=$PWD/lean
mkdir -p "$OUT"
cd "${1:-../../lean-svm}" || exit 1
for m in Noop Counter CertifiedCounter Vault HashCheck Amm Lending DutchAuction BondingCurve; do
  lower=$(echo "$m" | tr 'A-Z' 'a-z')
  if lake exe lean-svm build "Examples.$m" "Examples.$m.entrypoint" -o "$OUT/$lower.so" > "$OUT/$lower.log" 2>&1; then
    echo "built $m: $(stat -c %s "$OUT/$lower.so") bytes, e_flags $(od -An -tu4 -j48 -N4 "$OUT/$lower.so" | tr -d ' ')"
  else
    echo "FAILED $m: $(tail -2 "$OUT/$lower.log" | tr '\n' ' ')"
  fi
done
