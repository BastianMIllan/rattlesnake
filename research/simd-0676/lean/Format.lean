-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/-
  How a recording is written in a file. Nothing here is proved: that the file is read as the recorder meant it has to be
  believed. `Main.lean` checks for its own recordings that writing and reading gives the same recording back.

  Lines that begin with `b ` are long byte strings, numbered from 0; lines that begin with `s ` are sets of stakes, numbered
  for themselves. All other lines are words, separated by a space.

  `join` puts a recording of the engine without the feature next to one of an engine with it. Not proved either.
-/
import Rule
namespace EpochStakes.Format

def hexDigit (b : UInt8) : Option UInt8 :=
  if 48 ≤ b ∧ b ≤ 57 then some (b - 48) else if 97 ≤ b ∧ b ≤ 102 then some (b - 87) else none

def unhex (s : String) : Except String Bytes := do
  let d := s.toUTF8
  if d.size % 2 ≠ 0 then throw s!"odd number of hex digits: {s.take 20}"
  let mut out : Bytes := []
  for i in [0:d.size / 2] do
    let at_ := d.size - 2 * i - 2
    match hexDigit (d.get! at_), hexDigit (d.get! (at_ + 1)) with
    | some a, some b => out := (a * 16 + b) :: out
    | _, _ => throw s!"no hex: {s.take 20}"
  return out

def digits : String := "0123456789abcdef"
def hexChar (n : UInt8) : Char := if n < 10 then Char.ofNat (48 + n.toNat) else Char.ofNat (87 + n.toNat)
def hex (b : Bytes) : String := b.foldl (fun s x => (s.push (hexChar (x / 16))).push (hexChar (x % 16))) ""

/-! ## Reading -/

structure File where
  words : Array String
  blobs : Array Bytes
  stakes : Array Stakes := #[]

abbrev P := ReaderT File (StateT Nat (Except String))

def word : P String := do
  let i ← get; let f ← read
  match f.words[i]? with
  | some w => set (i + 1); return w
  | none => throw "the file ends too early"
def expect (w : String) : P Unit := do
  let x ← word
  unless x = w do throw s!"word {← get}: {x} instead of {w}"
def nat : P Nat := do
  let w ← word
  match w.toNat? with
  | some n => return n
  | none => throw s!"word {← get}: {w} is no number"
def key : P Bytes := do
  let w ← word
  if w = "-" then return [] else match unhex w with
    | .ok b => return b
    | .error e => throw e
def blob : P Bytes := do
  let w ← word
  if w = "-" then return []
  match ((w.drop 1).toString).toNat?.bind fun i => (some i) with
  | some i => match (← read).blobs[i]? with
    | some b => return b
    | none => throw s!"no bytes {w}"
  | none => throw s!"word {← get}: {w} is no number of bytes"
def list (x : P α) : P (List α) := do
  let n ← nat
  let mut out := #[]
  for _ in [0:n] do out := out.push (← x)
  return out.toList

def owner : P Owner := do match ← word with
  | "ours" => return .ours
  | "system" => return .system
  | "other" => return .other
  | w => throw s!"{w} is no owner"
def bool : P Bool := do match ← word with
  | "yes" => return true
  | "no" => return false
  | w => throw s!"{w} is not yes or no"
def account : P Account := return { lamports := ← nat, owner := ← owner, executable := ← bool, data := ← blob }
def feature : P Feature := do match ← word with
  | "absent" => return .absent
  | "asked" => return .asked
  | w => match w.toNat? with
    | some n => return .since n
    | none => throw s!"{w} is no state of a feature"
def state : P State := do
  expect "state"
  let capitalization ← nat
  let rest ← nat
  let feature_ ← feature
  let alpenglow ← feature
  let ticket ← feature
  let rate ← nat
  let rewards ← bool
  let ownerAddress ← list account
  let epochs ← list (return (← nat, ← account))
  let elsewhere ← list (return (← key, ← account))
  return { capitalization, rest, epochs, elsewhere, ownerAddress := ownerAddress.head?, feature := feature_, alpenglow, ticket, rate, rewards }
def voter : P Voter := return { key := ← key, stake := ← nat, account := ← blob }
def pairs : P (List (Nat × Nat)) := list (return (← nat, ← nat))
def moves : P (List (Bytes × Nat × Nat)) := list (return (← key, ← nat, ← nat))
def stakes : P Stakes := return { total := ← nat, authorized := ← blob, more := ← blob, voters := ← list voter,
                                  identities := ← list (return (← key, ← nat, ← list key)), ranks := ← list (return (← key, ← nat)) }
/-- by consensus epoch; each set is named by its number -/
def sets : P (List (Nat × Stakes)) := list do
  let e ← nat
  let w ← word
  match ((w.drop 1).toString).toNat?.bind fun i => some i with
  | some i => match (← read).stakes[i]? with
    | some s => return (e, s)
    | none => throw s!"no stakes {w}"
  | none => throw s!"word {← get}: {w} is no number of stakes"

def step : P Step := do match ← word with
  | "boundary" => do
    let b : Boundary := { slot := ← nat, epoch := ← nat, reserved := ← bool, forced := ← bool, paidOwner := ← nat, paid := ← pairs, voters := ← list voter, good := ← list key
                          memory := ← sets, moved := ← moves, without := none }
    match ← word with
    | "stopped" => return .boundary b none
    | "after" => return .boundary b (some (← state))
    | w => throw s!"{w} after a boundary"
  | "within" => do
    let i : Inside := { fell := ← nat, fees := ← pairs, moved := ← moves }
    match ← word with
    | "stopped" => return .within i none
    | "after" => return .within i (some (← state))
    | w => throw s!"{w} in an epoch"
  | "transfer" => do
    let to ← match ← word with
      | "owner" => pure none
      | w => match w.toNat? with
        | some e => pure (some e)
        | none => throw s!"{w} is no address"
    return .transfer to (← nat) (← bool)
  | "hand" => do
    let l ← list (list nat)
    return .byHand (← state) l.head?
  | "reduced" => return .reduced (← state)
  | "load" => do
    let l : Load := { slot := ← nat, partly := ← bool, left := ← list nat, manifest := ← sets, had := ← sets, good := ← list key, without := none }
    match ← word with
    | "refused" => return .load l none
    | "taken" => return .load l (some { state := ← state, stakes := ← sets })
    | w => throw s!"{w} after loading"
  | "unsaved" => return .unsaved (← nat)
  | w => throw s!"word {← get}: {w} is no step"

/-- the steps, and whether the last line says that the test program came to its end -/
partial def steps (out : Array Step) : P (List Step × Bool) := do
  let i ← get
  let f ← read
  if i ≥ f.words.size then return (out.toList, false)
  if f.words[i]? = some "end" ∧ i + 1 = f.words.size then return (out.toList, true)
  -- the test program or the recorder failed between saving and loading: nothing was loaded, and this says nothing about the engine. `broken` counts these.
  if f.words[i]? = some "broken" then set (i + 2); return ← steps out
  steps (out.push (← step))

def recording : P Recording := do
  expect "schedule"
  let slotsPerEpoch ← nat
  let offset ← nat
  let short ← nat
  let start ← state
  let (steps, finished) ← steps #[]
  return { slotsPerEpoch, offset, short, start, steps, finished }

/-- the name in the first line, and the recording -/
def read (path : System.FilePath) : IO (String × Recording) := do
  let lines ← IO.FS.lines path
  let mut words := #[]
  let mut blobs := #[]
  let mut all := #[]
  let mut name := ""
  for l in lines do
    if l.startsWith "b " then match unhex (l.drop 2).toString with
      | .ok b => blobs := blobs.push b
      | .error e => throw (.userError s!"{path}: {e}")
    else if l.startsWith "s " then match (stakes ⟨((l.drop 2).toString.splitOn " ").toArray.filter (· ≠ ""), blobs, #[]⟩).run 0 with
      | .ok (s, _) => all := all.push s
      | .error e => throw (.userError s!"{path}: {e}")
    else if l.startsWith "chain " then name := (l.drop 6).toString
    else for w in l.splitOn " " do if w ≠ "" then words := words.push w
  match (recording ⟨words, blobs, all⟩).run 0 with
  | .ok (r, _) => return (name, r)
  | .error e => throw (.userError s!"{path}: {e}")

/-- how often the test program or the recorder failed between saving and loading, so that there is nothing to judge -/
def broken (path : System.FilePath) : IO Nat := return (← IO.FS.lines path).countP (·.startsWith "broken ")

/-! ## The engine without the feature -/

/-- what the other recording has to say at each first block and each load, in the order in which they come -/
inductive Event where
  | boundary (slot epoch : Nat) (w : Without)
  | load (slot : Nat) (before : State) (l : Load) (taken : Bool)

def events (c : Recording) : List Event := Id.run do
  let mut s := c.start
  let mut up := 0
  let mut down := 0
  let mut fees := []
  let mut moved := []
  let mut out := #[]
  for x in c.steps do match x with
    | .boundary b (some t) =>
      out := out.push (.boundary b.slot b.epoch { capitalization := s.capitalization, rest := s.rest, after := t.rest, up, down, rate := t.rate
                                                  voters := b.voters.map fun v => (v.key, v.stake), paid := b.paid, paidOwner := b.paidOwner, fees, moved := b.moved, movedInside := moved
                                                  sets := b.memory.map (·.1), authorized := (b.memory.lookup (b.epoch + 1)).map (·.authorized) })
      s := t; up := 0; down := 0; fees := []; moved := []
    | .within i (some t) => fees := fees ++ i.fees; moved := moved ++ i.moved; up := up + (t.capitalization - s.capitalization); down := down + (s.capitalization - t.capitalization); s := t
    | .byHand t _ | .reduced t => s := t
    | .load l x =>
      out := out.push (.load l.slot s l x.isSome)
      if let some x := x then s := x.state
    | _ => pure ()
  return out.toList

/-- The same program ran with both engines. As long as both recordings have the same first blocks and the same outcomes of
    loading, in the same order, what the engine without the feature did is put into the first one. A load is compared only
    if the accounts, the file and the stakes in memory were the same. -/
def join (c base : Recording) : Recording := Id.run do
  let mut ev := events base
  let mut s := c.start
  let mut out := #[]
  for x in c.steps do
    let mut y := x
    match x with
    | .boundary b after =>
      match ev with
      | .boundary slot epoch w :: l => if slot = b.slot ∧ epoch = b.epoch then y := .boundary { b with without := some w } after; ev := l else ev := []
      | _ => ev := []
      s := after.getD s
    | .within _ (some t) | .byHand t _ | .reduced t => s := t
    | .load l after =>
      match ev with
      | .load slot before l' taken :: more =>
        if slot = l.slot ∧ l.partly = l'.partly ∧ before = s ∧ l'.manifest = l.manifest ∧ l'.had = l.had ∧ l'.left = l.left then y := .load { l with without := some taken } after
        ev := if slot = l.slot ∧ taken = after.isSome then more else []
      | _ => ev := []
      s := (after.map (·.state)).getD s
    | _ => pure ()
    out := out.push y
  return { c with steps := out.toList }

/-! ## Writing -/

structure Out where
  text : String := ""
  blobs : List (Bytes × Nat) := []
  stakes : List (Stakes × Nat) := []
abbrev W := StateM Out

def put (s : String) : W Unit := modify fun o => { o with text := o.text ++ s ++ " " }
def putNat (n : Nat) : W Unit := put (toString n)
def putBool (b : Bool) : W Unit := put (if b then "yes" else "no")
def putKey (b : Bytes) : W Unit := put (if b = [] then "-" else hex b)
def putBlob (b : Bytes) : W Unit := do
  if b = [] then return ← put "-"
  let o ← get
  match o.blobs.lookup b with
  | some i => put s!"#{i}"
  | none => set { o with text := o.text ++ "\nb " ++ hex b ++ s!"\n#{o.blobs.length} ", blobs := (b, o.blobs.length) :: o.blobs }
def putList (l : List α) (f : α → W Unit) : W Unit := do putNat l.length; l.forM f
def putAccount (a : Account) : W Unit := do
  putNat a.lamports; put (match a.owner with | .ours => "ours" | .system => "system" | .other => "other"); putBool a.executable; putBlob a.data
def putFeature (f : Feature) : W Unit := put (match f with | .absent => "absent" | .asked => "asked" | .since s => toString s)
def putState (s : State) : W Unit := do
  put "\nstate"; putNat s.capitalization; putNat s.rest; putFeature s.feature; putFeature s.alpenglow; putFeature s.ticket; putNat s.rate; putBool s.rewards
  putList s.ownerAddress.toList putAccount
  putList s.epochs fun x => do putNat x.1; putAccount x.2
  putList s.elsewhere fun x => do putKey x.1; putAccount x.2
def putVoter (v : Voter) : W Unit := do putKey v.key; putNat v.stake; putBlob v.account
def putPairs (l : List (Nat × Nat)) : W Unit := putList l fun x => do putNat x.1; putNat x.2
def putMoves (l : List (Bytes × Nat × Nat)) : W Unit := putList l fun x => do putKey x.1; putNat x.2.1; putNat x.2.2
/-- the words of a set of stakes; a long byte string in it has to be a line before -/
def putSets (l : List (Nat × Stakes)) : W Unit := putList l fun (e, s) => do
  let o ← get
  match o.stakes.lookup s with
  | some i => putNat e; put s!"${i}"
  | none =>
    let m : W Unit := do
      putNat s.total; putBlob s.authorized; putBlob s.more; putList s.voters putVoter
      putList s.identities fun i => do putKey i.1; putNat i.2.1; putList i.2.2 putKey
      putList s.ranks fun i => do putKey i.1; putNat i.2
    -- once to have the byte strings written, and then again with their numbers only
    let (_, o') := m.run { o with text := "" }
    let (_, line) := m.run { o' with text := "" }
    let new := (o'.text.splitOn "\n").filter (·.startsWith "b ")
    set { o' with text := o.text ++ "\n" ++ String.join (new.map (· ++ "\n")) ++ "s " ++ line.text ++ "\n", stakes := (s, o.stakes.length) :: o.stakes }
    putNat e; put s!"${o.stakes.length}"
def putStep : Step → W Unit
  | .boundary b after => do
    put "\nboundary"; putNat b.slot; putNat b.epoch; putBool b.reserved; putBool b.forced; putNat b.paidOwner
    putPairs b.paid; putList b.voters putVoter; putList b.good putKey; putSets b.memory; putMoves b.moved
    match after with | none => put "stopped" | some t => do put "after"; putState t
  | .within i after => do put "\nwithin"; putNat i.fell; putPairs i.fees; putMoves i.moved; match after with | none => put "stopped" | some t => do put "after"; putState t
  | .transfer to l w => do put "\ntransfer"; put (match to with | none => "owner" | some e => toString e); putNat l; putBool w
  | .byHand t l => do put "\nhand"; putList l.toList (fun l => putList l putNat); putState t
  | .reduced t => do put "\nreduced"; putState t
  | .unsaved s => do put "\nunsaved"; putNat s
  | .load l after => do
    put "\nload"; putNat l.slot; putBool l.partly; putList l.left putNat; putSets l.manifest; putSets l.had; putList l.good putKey
    match after with | none => put "refused" | some x => do put "taken"; putState x.state; putSets x.stakes
/-- without what came from another recording -/
def write (name : String) (c : Recording) : String :=
  let m : W Unit := do put "schedule"; putNat c.slotsPerEpoch; putNat c.offset; putNat c.short; putState c.start; c.steps.forM putStep; if c.finished then put "\nend"
  s!"chain {name}\n" ++ (m.run {}).2.text ++ "\n"

/-! ## The readings by name and by number -/

structure Choice where
  name : String
  get : Reading → Bool
  set : Reading → Bool → Reading

def choices : List Choice := [
  ⟨"genesisPublishes", (·.genesisPublishes), fun r b => { r with genesisPublishes := b }⟩,
  ⟨"featuresNeeded", (·.featuresNeeded), fun r b => { r with featuresNeeded := b }⟩,
  ⟨"togetherAllowed", (·.togetherAllowed), fun r b => { r with togetherAllowed := b }⟩,
  ⟨"waitsForNeeds", (·.waitsForNeeds), fun r b => { r with waitsForNeeds := b }⟩,
  ⟨"newRent", (·.newRent), fun r b => { r with newRent := b }⟩,
  ⟨"rewardsFirst", (·.rewardsFirst), fun r b => { r with rewardsFirst := b }⟩,
  ⟨"rewardsBeforeClosing", (·.rewardsBeforeClosing), fun r b => { r with rewardsBeforeClosing := b }⟩,
  ⟨"closesSkipped", (·.closesSkipped), fun r b => { r with closesSkipped := b }⟩,
  ⟨"closesEarlier", (·.closesEarlier), fun r b => { r with closesEarlier := b }⟩,
  ⟨"replacesPlanted", (·.replacesPlanted), fun r b => { r with replacesPlanted := b }⟩,
  ⟨"markCopied", (·.markCopied), fun r b => { r with markCopied := b }⟩,
  ⟨"flagCounts", (·.flagCounts), fun r b => { r with flagCounts := b }⟩,
  ⟨"missingNeverAllowed", (·.missingNeverAllowed), fun r b => { r with missingNeverAllowed := b }⟩,
  ⟨"refusesExpired", (·.refusesExpired), fun r b => { r with refusesExpired := b }⟩,
  ⟨"refusesLater", (·.refusesLater), fun r b => { r with refusesLater := b }⟩,
  ⟨"refusesSkipped", (·.refusesSkipped), fun r b => { r with refusesSkipped := b }⟩,
  ⟨"refusesEarlier", (·.refusesEarlier), fun r b => { r with refusesEarlier := b }⟩,
  ⟨"refusesWithoutStakes", (·.refusesWithoutStakes), fun r b => { r with refusesWithoutStakes := b }⟩,
  ⟨"refusesWithoutOldStakes", (·.refusesWithoutOldStakes), fun r b => { r with refusesWithoutOldStakes := b }⟩,
  ⟨"refusesOldNowhere", (·.refusesOldNowhere), fun r b => { r with refusesOldNowhere := b }⟩,
  ⟨"refusesAfterGap", (·.refusesAfterGap), fun r b => { r with refusesAfterGap := b }⟩,
  ⟨"refusesPoor", (·.refusesPoor), fun r b => { r with refusesPoor := b }⟩,
  ⟨"refusesOtherVoters", (·.refusesOtherVoters), fun r b => { r with refusesOtherVoters := b }⟩,
  ⟨"rebuildsAll", (·.rebuildsAll), fun r b => { r with rebuildsAll := b }⟩,
  ⟨"keepsOld", (·.keepsOld), fun r b => { r with keepsOld := b }⟩,
  ⟨"keepsOldInMemory", (·.keepsOldInMemory), fun r b => { r with keepsOldInMemory := b }⟩,
  ⟨"keepsEveryField", (·.keepsEveryField), fun r b => { r with keepsEveryField := b }⟩,
  ⟨"emptyIsInvented", (·.emptyIsInvented), fun r b => { r with emptyIsInvented := b }⟩,
  ⟨"mayRetire", (·.mayRetire), fun r b => { r with mayRetire := b }⟩,
  ⟨"partialCounts", (·.partialCounts), fun r b => { r with partialCounts := b }⟩,
  ⟨"reducedKeeps", (·.reducedKeeps), fun r b => { r with reducedKeeps := b }⟩,
  ⟨"trustsOldPath", (·.trustsOldPath), fun r b => { r with trustsOldPath := b }⟩]

/-- bit `i` of `n` is choice `i` -/
def reading (n : Nat) : Reading := (choices.zipIdx).foldl (fun r (c, i) => c.set r (n.testBit i)) {}
def number (r : Reading) : Nat := (choices.zipIdx).foldl (fun n (c, i) => if c.get r then n + 2 ^ i else n) 0

end EpochStakes.Format
