-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/-
  judge yes FILE [BASE]               : whether this recording follows the rules, in the reading nearest to the text; why not.
                                        BASE: the recording of the same chain with the engine without the feature
  judge readings FILE [BASE]          : in which readings this recording follows the rules
  judge attacks READING FILE [BASE]   : this recording, which follows the rules in this reading, is changed in many ways
  judge publish READING BASE [attacks]: takes a recording of the engine without the feature, puts into it what the text asks for
                                        (`Model.publish`), and judges that, or attacks it
  judge choices                       : the names of the choices, and what the reading nearest to the text takes
  judge model DIR                     : writes recordings of the small chains in `Model.lean`, and reads them again
-/
import Theorems
import Format
import Model
import Attacks
open EpochStakes EpochStakes.Format

def count (c : Recording) : String :=
  let first (P : Boundary → Option State → Bool) := c.steps.countP fun s => match s with | .boundary b t => P b t | _ => false
  let sum (f : Step → Nat) := c.steps.foldl (fun n s => n + f s) 0
  let accounts := first fun b t => t.any fun t => decide (Ours (t.at b.epoch))
  let entries := sum fun s => match s with
    | .boundary b (some t) => (match (t.at b.epoch).bind (fun a => decode a.data) with | some s => s.entries.length | none => 0) | _ => 0
  let stops := c.steps.countP fun s => match s with | .boundary _ none | .within _ none => true | _ => false
  let hands := c.steps.countP fun s => match s with | .byHand .. => true | _ => false
  let taken := c.steps.countP fun s => match s with | .load _ (some _) => true | _ => false
  let refused := c.steps.countP fun s => match s with | .load _ none => true | _ => false
  let unsaved := c.steps.countP fun s => match s with | .unsaved _ => true | _ => false
  let transfers := c.steps.countP fun s => match s with | .transfer .. => true | _ => false
  let compared := first fun b _ => b.without.isSome
  let loads := c.steps.countP fun s => match s with | .load l _ => l.without.isSome | _ => false
  s!"steps={c.steps.length} first-blocks={first fun _ _ => true} accounts={accounts} entries={entries} stops={stops} by-hand={hands} taken={taken} refused={refused} unsaved={unsaved} transfers={transfers} compared={compared} loads-compared={loads}"

/-- Readings that differ from the nearest one in nothing, in one choice, and in many: if none of them cares about a choice, it is left out. -/
def probes : List Nat := number {} :: (List.range 40).map fun i => (i * 7919 * 104729 + i * i * 31 + 12345) % 2 ^ choices.length

def relevant (c : Recording) (probes : List Nat) : List Nat :=
  let known := probes.map fun n => (n, faults (reading n) c)
  (List.range choices.length).filter fun i => known.any fun (n, f) => decide (faults (reading (n ^^^ 2 ^ i)) c ≠ f)

/-- all numbers that differ from `n` only in these bits -/
def variants (n : Nat) : List Nat → List Nat
  | [] => [n]
  | i :: l => (variants n l).flatMap fun m => [m, m ^^^ 2 ^ i]

def theReading (n : String) : IO Reading := do
  let some n := (if n = "nearest" then some (number {}) else n.toNat?) | throw (.userError "the number of a reading, please")
  return reading n

def both (f : String) (base : List String) : IO (String × Recording) := do
  let (name, c) ← read f
  match base with
  | [] => return (name, c)
  | b :: _ =>
    let (name', w) ← read b
    if name = name' then return (name, join c w)
    IO.println s!"no comparison: {b} is another chain"
    return (name, c)

def say (r : Reading) (name : String) (c : Recording) : IO Bool := do
  let yes := judge r c
  IO.println s!"{if yes then "YES " else "NO  "} {name} | {count c}"
  unless yes do for (i, t) in (faults r c).take 6 do IO.println s!"       step {i}: {t}"
  return yes

def attack (r : Reading) (name : String) (c : Recording) : IO Unit := do
  for a in Attack.all r do
    match a.make c with
    | none => IO.println s!"-\t{a.name}\t{name}\t"
    | some x =>
      let fs := faults r x
      let why := (fs.find? fun t => (t.2.splitOn a.reason).length > 1)
      IO.println s!"{if judge r x then "ACCEPTED" else if why.isNone then "OTHER REASON" else "refused"}\t{a.name}\t{name}\t{((why.or fs.head?).map (·.2)).getD ""}"

/-- changes after which the recording still has to be accepted -/
def stillRight (r : Reading) (name : String) (c : Recording) : IO Unit := do
  for a in Attack.allowed r do
    match a.make c with
    | none => IO.println s!"-\tstill right: {a.name}\t{name}\t"
    | some x => IO.println s!"{if judge r x then "right" else "WRONGLY REFUSED"}\tstill right: {a.name}\t{name}\t{if judge r x then "accepted, as it has to be" else ((faults r x).head?.map (·.2)).getD ""}"

def main (args : List String) : IO UInt32 := do
  match args with
  | "yes" :: f :: base =>
    let (name, c) ← both f base
    if (← broken f) > 0 then IO.println s!"NOT JUDGED: {← broken f} snapshots that were never loaded, because the test program or the recorder failed before"
    return if ← say {} name c then 0 else 1
  | "readings" :: f :: base =>
    let (name, c) ← both f base
    let many := (c.steps.any fun s => match s with | .boundary b _ => b.voters.length > 200 | _ => false)
    let probes := if many then [number {}] else probes
    let rel := relevant c (probes.take 7)
    let yes := (variants (number {}) rel).filter fun n => judge (reading n) c
    -- a check of the shortcut: for other readings, the answer must be that of the variant that agrees with it in the relevant choices
    for n in probes do
      let same := rel.foldl (fun m i => if n.testBit i ≠ m.testBit i then m ^^^ 2 ^ i else m) (number {})
      if judge (reading n) c ≠ yes.contains same then throw (.userError s!"{f}: the relevant choices were not found")
    IO.println s!"name {name}"
    IO.println s!"count {count c} broken={← broken f}"
    IO.println s!"relevant {" ".intercalate (rel.map toString)}"
    IO.println s!"accepted {" ".intercalate (yes.map toString)}"
    let best := if yes.isEmpty || judge {} c then number {} else yes.headD 0
    for (i, t) in (faults {} c).take 12 do IO.println s!"nearest step {i}: {t}"
    if yes.isEmpty then
      -- the reading with the fewest faults
      let all := (variants (number {}) rel).map fun n => (n, (faults (reading n) c))
      let m := all.foldl (fun (a : Nat × List (Nat × String)) b => if b.2.length < a.2.length then b else a) (all.headD (best, []))
      for (i, t) in m.2.take 12 do IO.println s!"fewest {m.1} step {i}: {t}"
    return 0
  | "attacks" :: n :: f :: base =>
    let r ← theReading n
    let (name, c) ← both f base
    unless judge r c do throw (.userError s!"{f} does not follow the rules in reading {n}: nothing to attack")
    attack r name c
    stillRight r name c
    return 0
  | "publish" :: n :: f :: more =>
    let r ← theReading n
    let (name, w) ← read f
    let c := join (Model.publish r w) w
    if more = ["attacks"] then
      unless judge r c do throw (.userError s!"{f} does not follow the rules in reading {n}: nothing to attack")
      attack r name c
      stillRight r name c
      return 0
    return if ← say r name c then 0 else 1
  | ["choices"] =>
    for c in choices do IO.println s!"{c.name} {c.get {}}"
    return 0
  | ["model", dir] =>
    IO.FS.createDirAll dir
    let mut i := 0
    let mut bad := 0
    for (name, plan) in Model.plans do
      let w := Model.without plan
      let c := Model.publish {} w
      for (kind, x) in [("base", w), ("model", c)] do
        let f := s!"{dir}/{kind}{i}.txt"
        IO.FS.writeFile f (write name x)
        let (name', x') ← read f
        if name' ≠ name ∨ x' ≠ x then bad := bad + 1; IO.println s!"{f}: what is read is not what was written"
      i := i + 1
    -- every other reading can be followed as well
    for n in probes do
      for (name, plan) in Model.plans do
        let w := Model.without plan
        let c := join (Model.publish (reading n) w) w
        if ¬ judge (reading n) c then
          bad := bad + 1
          IO.println s!"reading {n}, {name}: {(faults (reading n) c).head?}"
    IO.println s!"{i} chains written; the model follows the rules in {probes.length} readings, {bad} exceptions"
    return if bad = 0 then 0 else 1
  | _ => IO.println "judge yes FILE [BASE] | readings FILE [BASE] | attacks READING FILE [BASE] | publish READING BASE [attacks] | choices | model DIR"; return 2
