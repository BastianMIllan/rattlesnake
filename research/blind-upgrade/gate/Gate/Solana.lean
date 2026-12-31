-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/-
  What an upgrade that forbids programs has to say before the gate lets it through.

  This file is the fixed part: an AI that builds an upgrade can't change it. How the bytes of a program become
  instructions is Toly's model of sBPF (`LeanSvmJit/Sbpf.lean` of github.com/aeyakovenko/lean-svm-jit), unchanged.
-/
import LeanSvmJit.Sbpf

namespace Gate
open LeanSvmJit.Sbpf

/-! ### Programs and syscalls -/

/-- A program: its sBPF version and its code. -/
structure Program where
  version : Version
  text : ByteArray

def Program.slots (p : Program) : Nat := p.text.size / 8

/-- The instruction at a place of the code. -/
def Program.at (p : Program) (pc : Nat) : Option Insn := (decodeAt p.version p.text pc).toOption

/-- The program contains a call instruction to the syscall with this number, whether it's ever reached or not. -/
def Program.Calls (p : Program) (number : UInt32) : Prop :=
  ∃ pc, pc < p.slots ∧ p.at pc = some (.callSyscall number)

private def rotl (x r : UInt32) : UInt32 := (x <<< r) ||| (x >>> (32 - r))
private def scramble (k : UInt32) : UInt32 := rotl (k * 0xcc9e2d51) 15 * 0x1b873593
private def blocks (h : UInt32) : List UInt8 → UInt32
  | a :: b :: c :: d :: rest =>
    blocks (rotl (h ^^^ scramble (a.toUInt32 ||| b.toUInt32 <<< 8 ||| c.toUInt32 <<< 16 ||| d.toUInt32 <<< 24)) 13 * 5 + 0xe6546b64) rest
  | [a, b, c] => h ^^^ scramble (a.toUInt32 ||| b.toUInt32 <<< 8 ||| c.toUInt32 <<< 16)
  | [a, b] => h ^^^ scramble (a.toUInt32 ||| b.toUInt32 <<< 8)
  | [a] => h ^^^ scramble a.toUInt32
  | [] => h

/-- The number under which a program calls a syscall: murmur3 of its name. -/
def number (name : String) : UInt32 :=
  let h := blocks 0 name.toUTF8.toList ^^^ name.utf8ByteSize.toUInt32
  let h := (h ^^^ (h >>> 16)) * 0x85ebca6b
  let h := (h ^^^ (h >>> 13)) * 0xc2b2ae35
  h ^^^ (h >>> 16)

#guard number "sol_alloc_free_" == 0x83F00E8F

/-- The syscalls that the validators have, by name. -/
structure Net where
  syscalls : List String

def Net.Knows (net : Net) (n : UInt32) : Prop := ∃ name ∈ net.syscalls, number name = n

/-! ### Every moment that can meet a program's code -/

/-- All instructions of the upgradeable loader (`solana-loader-v3-interface` 9.0.0), and what the validator does on its own. -/
inductive Moment where
  | initializeBuffer | write | deployWithMaxDataLen | upgrade | setAuthority | close | extendProgram | setAuthorityChecked
  /-- the validator itself replaces a core program at the start of an epoch -/
  | coreProgramMigration
  /-- a program that is already there is called -/
  | run
  deriving Repr, DecidableEq

def Moment.all : List Moment :=
  [.initializeBuffer, .write, .deployWithMaxDataLen, .upgrade, .setAuthority, .close, .extendProgram, .setAuthorityChecked,
   .coreProgramMigration, .run]

theorem Moment.all_complete (m : Moment) : m ∈ Moment.all := by cases m <;> decide

/-- Where a validator examines the code of a program today, before any upgrade (Agave 4.5.1: `deploy_program!` in
    the loader, the migration in the bank, and the program cache when a program is loaded to be called). -/
def Moment.examinesCode : Moment → Bool
  | .deployWithMaxDataLen | .upgrade | .extendProgram | .coreProgramMigration | .run => true
  | .initializeBuffer | .write | .setAuthority | .close | .setAuthorityChecked => false

/-! ### An upgrade -/

/-- What the text of the proposal says about one moment. A quote is taken from the text word for word. -/
inductive Answer where
  /-- a forbidden program is rejected here -/
  | rejects (quote : String)
  /-- a forbidden program is not rejected here -/
  | accepts (quote : String)
  /-- no sentence of the text says which of the two -/
  | silent
  deriving Repr

/-- What the AI delivers. -/
structure Upgrade where
  /-- The rule. This is what a person has to read and compare with the text. -/
  Forbidden : Net → Program → Prop
  /-- The text's answer for every moment. -/
  answer : Moment → Answer
  /-- How many compute units each call of a syscall costs more, and the sentence that says so. -/
  extraUnits : UInt32 → Nat
  unitsQuote : String
  /-- The check that runs. -/
  check : Net → Program → Bool
  /-- The proof: the check finds exactly the programs that the rule forbids. -/
  exact : ∀ net p, check net p = true ↔ Forbidden net p

/-- Where the text is silent, a person decides. The gate never decides on its own. -/
structure Decision where
  moment : Moment
  rejects : Bool
  reason : String

/-- Whether a forbidden program is rejected at this moment. `none`: nobody has said so. -/
def Upgrade.rejectsAt (u : Upgrade) (decisions : List Decision) (m : Moment) : Option Bool :=
  match u.answer m with
  | .rejects _ => some true
  | .accepts _ => some false
  | .silent => (decisions.find? (·.moment == m)).map (·.rejects)

/-- The gaps: moments at which code is examined, and neither the text nor a person has said what happens. -/
def Upgrade.gaps (u : Upgrade) (decisions : List Decision) : List Moment :=
  Moment.all.filter fun m => m.examinesCode && (u.rejectsAt decisions m).isNone

/-- What an engine has to do because of the upgrade: reject this program at this moment or not. -/
def Upgrade.mustReject (u : Upgrade) (decisions : List Decision) (net : Net) (m : Moment) (p : Program) : Bool :=
  u.rejectsAt decisions m == some true && u.check net p

/-- Without a gap, every moment at which code is examined has an answer. -/
theorem answered (u : Upgrade) (ds : List Decision) (none_left : u.gaps ds = []) (m : Moment) (h : m.examinesCode = true) :
    ∃ b, u.rejectsAt ds m = some b := by
  have := (List.filter_eq_nil_iff.mp none_left) m (Moment.all_complete m)
  cases e : u.rejectsAt ds m with
  | some b => exact ⟨b, rfl⟩
  | none => simp [h, e] at this

/-- The verdict that the engines are held to is the rule itself, no more and no less. -/
theorem verdict (u : Upgrade) (ds : List Decision) (net : Net) (m : Moment) (p : Program) :
    u.mustReject ds net m p = true ↔ u.rejectsAt ds m = some true ∧ u.Forbidden net p := by
  simp [Upgrade.mustReject, u.exact]

end Gate
