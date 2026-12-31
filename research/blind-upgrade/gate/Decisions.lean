-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
import Gate.Solana
/-- What the validators do at the two moments that the text of SIMD-0706 leaves out (Anza: PR 16661, Firedancer: PR 13169). -/
def decisions : List Gate.Decision := [
  { moment := .extendProgram, rejects := false, reason := "Anza and Firedancer both let it through" },
  { moment := .coreProgramMigration, rejects := false, reason := "Anza lets it through" }]
