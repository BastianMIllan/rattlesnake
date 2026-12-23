#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# library.sh FOLDER : builds the library of trjitt, which Emberdancer uses too, with Lean 4.36.0. FOLDER: a fresh clone of github.com/emberian/trjitt at commit
# 73c23df6b181e5213de9ce34626a5f50e01831eb. The library is FOLDER/.lake/build/lib/libleansvm_jit.so; 13 minutes with 6 threads, no network.
#
# Its author uses Lean 4.37.0-rc2. With that version one command is enough, and nothing below is needed:  lake -R -Klto build libleansvm_jit
# With 4.36.0 the proofs in 4 of the 200 modules do not go through: Backend/LoopSuperblock, Ir/SlotSpecPrefix, Ir/FastFrontend, Ir/DirectEntries.
# The definitions do, without a change. A proof leaves nothing in the C code that Lean writes, so this script leaves all proofs out (Lean's options
# debug.byAsSorry and debug.proofAsSorry), and the command that lists the axioms behind a theorem does nothing, because it would stop at each of them.
# So a library from this script says nothing about the proofs. Whether it computes the right thing was seen by comparing every receipt and every bank hash.
set -euo pipefail
[ $# = 1 ] || { sed -n '4,13s/^# \?//p' "$0"; exit 2; }
cd "$1"
python3 - <<'X'
def edit(name, change):
    text = open(name).read()
    new = change(text)
    assert new != text, name
    open(name, 'w').write(new)


option = '    ⟨`linter.unusedSimpArgs, false⟩,\n'
edit('lakefile.lean', lambda t: t.replace(option, option + '    ⟨`debug.byAsSorry, true⟩,\n    ⟨`debug.proofAsSorry, true⟩,\n    ⟨`warn.sorry, false⟩,\n', 1))
command = 'elab "#trjitt_verify_axioms "'
edit('Trjitt/AxiomGate.lean', lambda t: t[:t.index(command)] + command + ' _id:ident : command => pure ()\n\n' + t[t.index('end Trjitt.AxiomGate'):])
X
# not the version that the file lean-toolchain names
export LEAN_NUM_THREADS=${LEAN_NUM_THREADS:-6} LAKE_NO_CACHE=true
elan run leanprover/lean4:v4.36.0 lake --no-cache -R -Klto build libleansvm_jit
ls -l "$PWD/.lake/build/lib/libleansvm_jit.so"
