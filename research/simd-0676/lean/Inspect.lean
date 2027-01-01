-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/- What was proved, and what the proofs rest on. Fails if it is more than Lean's own three axioms. -/
import Lean
import Theorems
open Lean Elab Command EpochStakes

#check @judge_iff
#print axioms judge_iff
#print axioms decode_iff
#print axioms decode_encode
#print axioms one_encoding
#print axioms entry_offsets
#print axioms header_offsets
#print axioms encode_length
#print axioms at_most_eight
#print axioms immutable
#print axioms one_snapshot
#print axioms one_result
#print axioms says_what_consensus_uses
#print axioms minted_le
#print axioms minted_most
#print axioms as_without
#print axioms nothing_lost

run_cmd do
  for name in [``judge_iff, ``decode_iff, ``decode_encode, ``one_encoding, ``entry_offsets, ``header_offsets, ``encode_length, ``at_most_eight,
      ``immutable, ``one_snapshot, ``one_result, ``says_what_consensus_uses, ``minted_le, ``minted_most, ``as_without, ``nothing_lost] do
    for a in ← liftCoreM (collectAxioms name) do
      unless [``propext, ``Classical.choice, ``Quot.sound].contains a do
        throwError "{name} rests on {a}"
