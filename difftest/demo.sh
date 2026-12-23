#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Real Solana token transfers, run by Agave 4.5.1 (its interpreter and its JIT, which validators
# use) and by the proved VM, side by side.
# Usage: ./demo.sh
cd "$(dirname "$0")"
. ./crates.sh
R=$(crate_dir solana-program-binaries-4.5.1)/src/programs || exit 1
AGAVE=../agave/target/release/agave-run
RUNNER=../bazel-bin/runner/runner
mkdir -p demo

echo
echo "== 1. The proof"
echo
echo "   vm/src/lib.rt is a Solana sBPF interpreter written in Rattle. Its entry point carries"
echo "   this contract, which Rattle proves, down to the x86 code it compiles to:"
echo
grep -A 10 "^pub fn run(" ../vm/src/lib.rt | grep "ensures" | sed "s/^ */      /"
echo
echo "   For every program, input and compute budget, the VM stops exactly as the spec's \`run\`"
echo "   (vm/specs/Spec.antt) says: same result, registers, memory, compute units and log."
echo
S=$(date +%s.%N)
if (cd .. && bazel build //vm:vm //vm:vm.tests //runner:runner > difftest/demo/build.txt 2>&1); then
  printf "   proof checked: bazel build //vm:vm //vm:vm.tests //runner:runner passed (%.1f s)\n" \
    "$(echo "$(date +%s.%N) - $S" | bc)"
  echo "   (Bazel re-runs the proof whenever the VM or the spec changes, and reuses it otherwise.)"
  echo "   source: lib.rt $(sha256sum ../vm/src/lib.rt | cut -c1-12), Spec.antt $(sha256sum ../vm/specs/Spec.antt | cut -c1-12)"
else
  echo "   PROOF FAILED: see difftest/demo/build.txt"
  exit 1
fi

echo
echo "== 2. The programs: the binaries that ship with Agave 4.5.1"
echo
for so in spl_p_token-1.0.0.so spl_token_2022-10.0.0.so; do
  printf "   %-28s %7d bytes  sha256 %s\n" "$so" "$(stat -c %s "$R/$so")" "$(sha256sum "$R/$so" | cut -c1-16)"
done

ok=1
for p in ptoken token2022; do
  case $p in
    ptoken) so=spl_p_token-1.0.0.so; title="p-token (the efficient rewrite of SPL Token, at the Tokenkeg address)" ;;
    token2022) so=spl_token_2022-10.0.0.so; title="Token-2022" ;;
  esac
  echo
  echo "== $([ $p = ptoken ] && echo 3 || echo 4). $title"
  echo
  python3 demo.py make "$p" "demo/$p.bin"
  "$AGAVE" show "$R/$so" "demo/$p.bin" > "demo/$p.a"
  AGAVE_JIT=1 "$AGAVE" show "$R/$so" "demo/$p.bin" > "demo/$p.j"
  "$RUNNER" show "$R/$so" "demo/$p.bin" > "demo/$p.o"
  python3 demo.py show "$p" "demo/$p.bin" "demo/$p.a" "demo/$p.j" "demo/$p.o" || ok=0
done

echo
if [ $ok = 1 ]; then
  echo "== Every scenario: the same result, compute units, logs and account bytes in all three VMs."
else
  echo "== SOME SCENARIOS DIFFER: see above."
fi
echo
