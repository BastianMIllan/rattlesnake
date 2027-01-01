#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# build.sh : compiles the rules, the proofs and the judge; refuses if a proof rests on anything else than Lean's own three axioms
. "$(dirname "$0")/limits.sh" "$@"; set -e; cd "$(dirname "$0")"; export PATH=$HOME/.elan/bin:$PATH; mkdir -p out; export LEAN_PATH=$PWD/out
if grep -nwE 'implemented_by|extern|csimp|unsafe|opaque|axiom|macro|macro_rules|elab|elab_rules|syntax|notation|initialize|run_cmd|run_elab|run_meta|set_option|native_decide|sorry|admit' \
  Rule.lean Layout.lean Judge.lean Theorems.lean Format.lean Model.lean Attacks.lean Main.lean; then echo "REFUSED: a word that is not allowed"; exit 1; fi
for m in Rule Layout Judge Theorems Format Model Attacks Main; do lean -o out/$m.olean -i out/$m.ilean -c out/$m.c $m.lean; done
lean Inspect.lean
for m in Rule Layout Judge Theorems Format Model Attacks Main; do leanc -O2 -c -o out/$m.o out/$m.c; done
leanc -o out/judge out/{Rule,Layout,Judge,Theorems,Format,Model,Attacks,Main}.o
echo "built out/judge"
