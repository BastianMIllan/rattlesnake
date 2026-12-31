#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# gate.sh RULE.lean TEXT.md [DECISIONS.lean] : opens only for an upgrade whose proof Lean accepts and whose text leaves no gap
set -e
here=$(cd "$(dirname "$0")" && pwd); rule=$(realpath "$1"); text=$(realpath "$2"); decisions=$(realpath "${3:-$here/Decisions.none.lean}")
out=${OUT:-$here/out}; mkdir -p "$out/LeanSvmJit" "$out/Gate"; cd "$here"; export LEAN_PATH=$out
sbpf=${SBPF:?the path of LeanSvmJit/Sbpf.lean}
[ -s "$out/LeanSvmJit/Sbpf.olean" ] || lean -R "$(dirname "$(dirname "$sbpf")")" -o "$out/LeanSvmJit/Sbpf.olean" "$sbpf"
[ "$out/Gate/Solana.olean" -nt Gate/Solana.lean ] || lean -o "$out/Gate/Solana.olean" Gate/Solana.lean
# words with which a file could run something else than what it proves
if grep -nwE 'implemented_by|extern|csimp|unsafe|opaque|axiom|macro|macro_rules|elab|elab_rules|syntax|notation|initialize|run_cmd|run_elab|run_meta|set_option|native_decide|sorry|admit' "$rule"; then echo "REFUSED: the rule uses a word that the gate doesn't allow"; exit 1; fi
if [ "$(grep -E '^import ' "$rule")" != "import Gate.Solana" ]; then echo "REFUSED: the rule may import Gate.Solana and nothing else"; exit 1; fi
rm -f "${out:?}/Rule.olean"
lean -R "$(dirname "$rule")" -o "$out/Rule.olean" "$rule" || { echo "REFUSED: Lean doesn't accept the rule or its proof"; exit 1; }
lean Inspect.lean || { echo "REFUSED: the proof rests on something else than Lean"; exit 1; }
lean -R "$(dirname "$decisions")" -o "$out/Decisions.olean" "$decisions"
if [ -n "$CASES" ]; then lean --run Judge.lean "$text" syscalls.txt "$CASES"; else lean --run Judge.lean "$text" syscalls.txt; fi
