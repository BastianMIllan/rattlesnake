/- SIMD-0706: Reject unknown syscalls and `sol_alloc_free_`. Words in quotation marks are the text's own. -/
import Gate.Solana

namespace Rule
open Gate LeanSvmJit.Sbpf

/-- "sBPFv3 (or later)". A version that is added to the model later counts as well. -/
def v3OrLater : Version → Bool
  | .v0 | .v1 | .v2 => false
  | _ => true

/-- "`sol_alloc_free_` (i.e. `CALL_IMM 0x83F00E8F`)" -/
def allocFree : UInt32 := 0x83F00E8F
#guard number "sol_alloc_free_" = allocFree

/-- The rule. -/
def Forbidden (net : Net) (p : Program) : Prop :=
  v3OrLater p.version ∧      -- "sBPFv3 (or later) programs"
  ∃ n, p.Calls n ∧           -- "containing a call instruction to"
    (n = allocFree           -- "`sol_alloc_free_` (i.e. `CALL_IMM 0x83F00E8F`)"
      ∨ ¬ net.Knows n)       -- "or an unknown syscall": one that the validators don't have

def mustReject : String :=
  "sBPFv3 (or later) programs containing a call instruction to `sol_alloc_free_` (i.e. `CALL_IMM 0x83F00E8F`) \
   or an unknown syscall MUST be rejected the same way as any other invalid program upon deployment or upgrade."

def newOnly : String :=
  "Reject unknown syscalls as well as `sol_alloc_free_` for new deployments."

def pays : String :=
  "Any preexisting programs that invoke the `sol_alloc_free_` syscall now have to pay an additional `syscall_base_cost` \
   CUs for each invocation of this syscall to encourage programs to migrate away from this syscall and use their own allocators."

def answer : Moment → Answer
  -- "upon deployment or upgrade"
  | .deployWithMaxDataLen | .upgrade => .rejects mustReject
  -- A call of a program that is already there is no new deployment. For `sol_alloc_free_` the text also says it
  -- directly (`pays`); for unknown syscalls it rests on "for new deployments" alone.
  | .run => .accepts newOnly
  -- The text never mentions extending a program, nor says whether that counts as a "deployment".
  | .extendProgram => .silent
  -- The text never mentions core programs, nor says whether replacing one counts as an "upgrade".
  | .coreProgramMigration => .silent
  -- Not mentioned either. No validator examines code here.
  | .initializeBuffer | .write | .setAuthority | .close | .setAuthorityChecked => .silent

/-- The check that runs: go through all places of the code and look at the calls. -/
def check (net : Net) (p : Program) : Bool :=
  let known := net.syscalls.map number
  v3OrLater p.version && (List.range p.slots).any fun pc =>
    match p.at pc with
    | some (.callSyscall n) => n == allocFree || !known.contains n
    | _ => false

theorem known_iff (net : Net) (n : UInt32) : (net.syscalls.map number).contains n = true ↔ net.Knows n := by
  simp [Net.Knows]

theorem exact (net : Net) (p : Program) : check net p = true ↔ Forbidden net p := by
  simp only [check, Forbidden, Program.Calls, Bool.and_eq_true, List.any_eq_true, List.mem_range]
  refine and_congr_right fun _ => ⟨?_, ?_⟩
  · rintro ⟨pc, inside, found⟩
    split at found
    · next n here =>
      refine ⟨n, ⟨pc, inside, here⟩, ?_⟩
      simpa only [Bool.or_eq_true, beq_iff_eq, Bool.not_eq_true', ← Bool.not_eq_true, known_iff] using found
    · contradiction
  · rintro ⟨n, ⟨pc, inside, here⟩, bad⟩
    refine ⟨pc, inside, ?_⟩
    simpa only [here, Bool.or_eq_true, beq_iff_eq, Bool.not_eq_true', ← Bool.not_eq_true, known_iff] using bad

def upgrade : Upgrade where
  Forbidden := Forbidden
  answer := answer
  extraUnits n := if n = allocFree then 100 else 0   -- "an additional `syscall_base_cost` CUs for each invocation"
  unitsQuote := pays
  check := check
  exact := exact

end Rule
