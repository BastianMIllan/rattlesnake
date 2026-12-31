-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/- The gate's look at a finished upgrade: right type, and a proof that rests on nothing but Lean's own three axioms. -/
import Lean
import Rule
open Lean Elab Command

example : Gate.Upgrade := Rule.upgrade

run_cmd do
  for name in [``Rule.upgrade, ``Gate.answered, ``Gate.verdict] do
    for a in ← liftCoreM (collectAxioms name) do
      unless [``propext, ``Classical.choice, ``Quot.sound].contains a do
        throwError "{name} rests on {a}"
