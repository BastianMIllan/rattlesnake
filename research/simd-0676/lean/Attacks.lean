-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/-
  Recordings that are changed on purpose. The judge has to refuse each of them, and for the right reason.
-/
import Theorems
namespace EpochStakes.Attack

structure Attack where
  name : String
  /-- a part of the fault that the judge has to find -/
  reason : String
  /-- the changed recording, or nothing if this recording has no place for this attack -/
  make : Recording → Option Recording

/-- Goes through the steps and lets `f` change one of them, the last one where it can; the recording ends there, so that nothing later can be the
    reason of the refusal. -/
def atStep (r : Reading) (f : Past → Step → Option Step) (c : Recording) : Option Recording := Id.run do
  let mut p := c.past
  let mut before := #[]
  let mut best : Option Recording := none
  for s in c.steps do
    -- where the reading asks nothing, there is nothing to attack
    let asked := match s with | .load l _ => !l.partly || r.partialCounts | _ => true
    if let some s' := if asked then f p s else none then best := some { c with steps := (before.push s').toList, finished := true }
    before := before.push s
    match p.next r c s with
    | some q => p := q
    | none => return best
  return best

def setAt (t : State) (e : Nat) (a : Option Account) : State :=
  { t with epochs := t.epochs.filter (·.1 ≠ e) ++ (match a with | none => [] | some a => [(e, a)]) }

/-- changes the state after a boundary at which something was published -/
def atPublished (r : Reading) (f : Past → Boundary → State → Account → Option State) (c : Recording) : Option Recording :=
  c |> atStep r fun p s => match s with
    | .boundary b (some t) => if Due r c p b then do let a ← t.at b.epoch; guard (a.owner = .ours); return .boundary b (some (← f p b t a)) else none
    | _ => none

/-- changes the bytes of the published account -/
def atData (r : Reading) (f : Past → Boundary → Bytes → Option Bytes) : Recording → Option Recording :=
  atPublished r fun p b t a => do let d ← f p b a.data; guard (d ≠ a.data); return setAt t b.epoch (some { a with data := d })

/-- changes the snapshot and writes it again, so that the bytes are in order -/
def atSnapshot (r : Reading) (f : Past → Boundary → Snapshot → Option Snapshot) : Recording → Option Recording :=
  atData r fun p b d => do return (← f p b (← decode d)).encode

/-- changes what is known about a boundary at which something was published -/
def atBoundary (r : Reading) (f : Past → Boundary → State → Option (Boundary × State)) (c : Recording) : Option Recording :=
  c |> atStep r fun p s => match s with
    | .boundary b (some t) => if Due r c p b then do let (b, t) ← f p b t; return .boundary b (some t) else none
    | _ => none

def atWithin (r : Reading) (f : Past → State → Option State) : Recording → Option Recording :=
  atStep r fun p s => match s with | .within n (some t) => do return .within n (some (← f p t)) | _ => none

def atLoad (r : Reading) (taken : Bool) (f : Past → Nat → Load → Option Loaded → Option (Load × Option Loaded)) : Recording → Option Recording :=
  atStep r fun p s => match s with
    | .load l x => do
      guard (x.isSome = taken); guard (OnInFile p l)
      let (l', x') ← f p (← p.epoch) l x
      return .load l' x'
    | _ => none

/-- a snapshot that was taken, with something else in memory afterwards -/
def atMemory (r : Reading) (f : Past → Nat → Load → List (Nat × Stakes) → Option (List (Nat × Stakes))) : Recording → Option Recording :=
  atStep r fun p s => match s with
    | .load l (some x) => do return .load l (some { x with stakes := ← f p (← p.epoch) l x.stakes })
    | _ => none

/-- other stakes for one epoch; nothing if they are not there, or are the same as before -/
def swap (l : List (Nat × Stakes)) (e : Nat) (f : Stakes → Option Stakes) : Option (List (Nat × Stakes)) := do
  let m ← l.lookup e
  let m' ← f m
  guard (m' ≠ m)
  return l.map fun x => if x.1 = e then (e, m') else x
/-- the first epoch whose stakes can be changed in this way -/
def swapAny (l : List (Nat × Stakes)) (P : Nat → Bool) (f : Stakes → Option Stakes) : Option (List (Nat × Stakes)) :=
  (l.map (·.1)).findSome? fun e => if P e then swap l e f else none
/-- a vote account with something else in its bytes -/
def inVote (f : Bytes → Option Bytes) (m : Stakes) : Option Stakes := do
  let i ← m.voters.findIdx? fun v => (f v.account).isSome
  let v ← m.voters[i]?
  return { m with voters := m.voters.set i { v with account := ← f v.account } }
/-- the history of rewards cut down to its last entry: all that the format keeps -/
def lastCredit (d : Bytes) : Option Bytes := do
  let (v, rest) ← Read.vote d
  guard (v.credits.length ≥ 2)
  let used := d.length - rest.length
  let from_ := used - 16 - 24 * v.credits.length
  return d.take (from_ - 8) ++ le 8 1 ++ (d.drop (used - 40)).take 40 ++ zeros (24 * (v.credits.length - 1)) ++ rest
def noIdentity (m : Stakes) : Option Stakes := do
  let i ← m.identities.findIdx? (·.2.1 ≠ 0)
  return { m with identities := m.identities.eraseIdx i }

def poke (d : Bytes) (at_ : Nat) (x : UInt8) : Option Bytes := if at_ < d.length then some (d.set at_ x) else none
def bump (d : Bytes) (at_ : Nat) : Option Bytes := do poke d at_ ((← d[at_]?) + 1)
def first (es : List Entry) (P : Entry → Bool) (f : Entry → Entry) : Option (List Entry) :=
  (es.findIdx? P).map fun i => es.modify i f
/-- something of this owner that is retained and older than the epoch that began -/
def older (p : Past) (b : Boundary) (t : State) : Option (Nat × Account) := t.epochs.find? fun x => x.2.owner = .ours ∧ x.1 < b.epoch ∧ x.1 ∈ p.published
def expired (r : Reading) (p : Past) (b : Boundary) : Option (Nat × Account) := p.state.epochs.find? fun x => Closes r p b x.1

/-- a vote account with an empty withdrawer, where it had one -/
def noWithdrawer (d : Bytes) : Option Bytes := do
  let v ← readVote d
  guard (v.withdrawer ≠ zeros 32)
  return d.take 36 ++ zeros 32 ++ d.drop 68
/-- an older set of stakes that no account has -/
def legacy (p : Past) (t : State) (now : Nat) (rewards : Bool) (l : List (Nat × Stakes)) : Option Nat :=
  (l.map (·.1)).find? fun e => ¬ Needed rewards now e ∧ (p.memory.lookup e).isSome ∧ ¬ (0 < e ∧ e - 1 ∈ p.published ∧ Ours (t.at (e - 1)))

def noSnapshot := "the bytes are no snapshot"
def voters := "not exactly what the selected vote accounts say"
def notAsBefore := "is not as it was before"

/-- In the middle of an epoch somebody mints 1 SOL into a published account. Less than all others lose in the same step (tickets, fees), so the step alone
    does not show it; the first block of the next epoch does, next to the engine without the feature. -/
def mintsInside (c : Recording) : Option Recording :=
  let more (t : State) (e : Nat) (a : Account) : State := { setAt t e (some { a with lamports := a.lamports + 10 ^ 9 }) with capitalization := t.capitalization + 10 ^ 9 }
  (List.range c.steps.length).reverse.findSome? fun (i : Nat) => match (c.steps[i]? : Option Step), (c.steps[i + 1]? : Option Step) with
    | some (.within n (some t)), some (.boundary b (some u)) => do
      guard b.without.isSome
      let (e, a) ← t.epochs.find? fun x => x.2.owner = .ours ∧ x.1 ≠ b.epoch ∧ u.at x.1 = some x.2
      some { c with steps := c.steps.take i ++ [.within n (some (more t e a)), .boundary b (some (more u e a))], finished := true }
    | _, _ => none

def all (r : Reading) : List Attack := [
  -- the bytes
  ⟨"one byte of a stake", voters, atData r fun _ _ d => bump d (32 + 64)⟩,
  ⟨"one byte of an identity", voters, atData r fun _ _ d => bump d (32 + 40)⟩,
  ⟨"one byte of a collector", voters, atData r fun _ _ d => bump d (32 + 210)⟩,
  ⟨"a place on earth that nobody registered", voters, atData r fun _ _ d => bump d (32 + 232)⟩,
  ⟨"version 2", noSnapshot, atData r fun _ _ d => poke d 0 2⟩,
  ⟨"one more in the number of entries", noSnapshot, atData r fun _ _ d => bump d 4⟩,
  ⟨"a byte of the header's padding", noSnapshot, atData r fun _ _ d => poke d 31 1⟩,
  ⟨"a byte of an entry's padding", noSnapshot, atData r fun _ _ d => poke d (32 + 90) 1⟩,
  ⟨"a byte of the padding at the end of an entry", noSnapshot, atData r fun _ _ d => poke d (32 + 247) 1⟩,
  ⟨"one byte more", noSnapshot, atData r fun _ _ d => some (d ++ [0])⟩,
  ⟨"the last entry cut off", noSnapshot, atData r fun _ _ d => if d.length ≥ 280 then some (d.take (d.length - 248)) else none⟩,
  ⟨"the epoch before in the header", "the header says epoch", atSnapshot r fun _ _ s => if s.epoch = 0 then none else some { s with epoch := s.epoch - 1 }⟩,
  ⟨"the total one too high", "the total is not the sum", atSnapshot r fun _ _ s => some { s with total := s.total + 1 }⟩,
  ⟨"two entries the other way round", "not strictly increasing", atSnapshot r fun _ _ s => match s.entries with
    | a :: b :: l => some { s with entries := b :: a :: l } | _ => none⟩,
  ⟨"an entry twice", "not strictly increasing", atSnapshot r fun _ _ s => match s.entries with
    | a :: l => some { s with entries := a :: a :: l, total := s.total + a.stake } | _ => none⟩,
  ⟨"a vote account left out, all else in order", voters, atSnapshot r fun _ b s => match s.entries with
    | a :: l => let es := l.map (·.unsigned); let set := signers b.good es
                some { s with entries := es.map fun e => { e with signer := indexOf set e }, total := s.total - a.stake } | _ => none⟩,
  ⟨"2,001 entries", "more than 2,000", atSnapshot r fun _ _ s => do let a ← s.entries.head?; some { s with entries := List.replicate 2001 a, total := 2001 * a.stake }⟩,
  -- what is in it
  ⟨"the first two signers exchanged", "signer index", atSnapshot r fun _ _ s => if s.entries.any (·.signer = 1) then
    some { s with entries := s.entries.map fun e => { e with signer := if e.signer = 0 then 1 else if e.signer = 1 then 0 else e.signer } } else none⟩,
  ⟨"an index for one that may not sign", "signer index", atSnapshot r fun _ b s => do
    return { s with entries := ← first s.entries (·.signer = noIndex) ({ · with signer := (signers b.good (s.entries.map (·.unsigned))).length }) }⟩,
  ⟨"no index for one that may sign", "signer index", atSnapshot r fun _ _ s => do return { s with entries := ← first s.entries (·.signer = 0) ({ · with signer := noIndex }) }⟩,
  ⟨"a commission cut to 10,000", voters, atSnapshot r fun _ _ s => do return { s with entries := ← first s.entries (·.inflationBps > 10000) ({ · with inflationBps := 10000 }) }⟩,
  ⟨"pending rewards after they were paid out", voters, atSnapshot r fun _ _ s => do return { s with entries := ← first s.entries (·.pending ≠ 0) ({ · with pending := 0 }) }⟩,
  ⟨"zero instead of u64::MAX for no reward epoch", voters, atSnapshot r fun _ _ s => do return { s with entries := ← first s.entries (·.lastEpoch = noEpoch) ({ · with lastEpoch := 0 }) }⟩,
  ⟨"the snapshot of the epoch before, with a new header", voters,
    atData r fun p b _ => do let a ← p.state.at (b.epoch - 1); guard (a.owner = .ours); let s ← decode a.data
                             let s' := { s with epoch := b.epoch }; guard (¬ SameVoters r b.voters s'); return s'.encode⟩,
  -- money
  ⟨"one lamport too much minted", "the published account has", atPublished r fun _ b t a =>
    some { setAt t b.epoch (some { a with lamports := a.lamports + 1 }) with capitalization := t.capitalization + 1 }⟩,
  ⟨"one lamport in the sum that nobody has", "the total money went", atPublished r fun _ _ t _ => some { t with capitalization := t.capitalization + 1 }⟩,
  ⟨"what was there before is burned", "the published account has", atPublished r fun p b t a =>
    let x := balance (p.state.at b.epoch); let rent := rentFor (min p.state.rate t.rate) a.data.length
    if x > rentFor (max p.state.rate t.rate) a.data.length ∧ (r.replacesPlanted = true ∨ ¬ Ours (p.state.at b.epoch)) then some { setAt t b.epoch (some { a with lamports := rent }) with capitalization := t.capitalization - (a.lamports - rent) } else none⟩,
  ⟨"what was there before is paid on top of the rent", "the published account has", atPublished r fun p b t a =>
    let x := balance (p.state.at b.epoch); if 0 < x ∧ ¬ Ours (p.state.at b.epoch) then
      some { setAt t b.epoch (some { a with lamports := a.lamports + x }) with capitalization := t.capitalization + x } else none⟩,
  ⟨"a closed account that is not burned", "the total money went", atPublished r fun p b t _ => do let (_, a) ← expired r p b; some { t with capitalization := t.capitalization + a.lamports }⟩,
  -- which accounts are there
  ⟨"nothing published", "nothing is published", atPublished r fun _ b t a => some { setAt t b.epoch none with capitalization := t.capitalization - a.lamports }⟩,
  ⟨"another owner", "does not belong to the epoch stakes owner", atPublished r fun _ b t a => some (setAt t b.epoch (some { a with owner := .system }))⟩,
  ⟨"nine accounts kept", "is not closed", atPublished r fun p b t _ => do let (e, a) ← expired r p b; some { setAt t e (some a) with capitalization := t.capitalization + a.lamports }⟩,
  ⟨"an account closed too early", notAsBefore, atPublished r fun p b t _ => do let (e, a) ← older p b t; some { setAt t e none with capitalization := t.capitalization - a.lamports }⟩,
  ⟨"a placeholder closed", notAsBefore, atPublished r fun _ b t _ => do
    let (e, a) ← t.epochs.find? fun x => x.2.owner = .system ∧ x.1 ≠ b.epoch; some { setAt t e none with capitalization := t.capitalization - a.lamports }⟩,
  ⟨"the next epoch published too", notAsBefore, atPublished r fun p b t a => do
    guard (p.state.at (b.epoch + 1) = none); let s ← decode a.data
    some { setAt t (b.epoch + 1) (some { a with data := { s with epoch := b.epoch + 1 }.encode }) with capitalization := t.capitalization + a.lamports }⟩,
  ⟨"an epoch before the activation or without blocks filled in", notAsBefore, atPublished r fun p b t a => do
    guard (0 < b.epoch); let e := b.epoch - 1; guard (e ∉ p.published ∧ p.state.at e = none); let s ← decode a.data
    some { setAt t e (some { a with data := { s with epoch := e }.encode }) with capitalization := t.capitalization + a.lamports }⟩,
  ⟨"an older account rewritten", notAsBefore, atPublished r fun p b t _ => do let (e, a) ← older p b t; some (setAt t e (some { a with data := ← bump a.data 40 }))⟩,
  ⟨"one lamport taken from an older account", notAsBefore, atPublished r fun p b t _ => do
    let (e, a) ← older p b t; some { setAt t e (some { a with lamports := a.lamports - 1 }) with rest := t.rest + 1 }⟩,
  ⟨"an account of this owner somewhere else", "at other addresses", atPublished r fun _ _ t a => some { t with elsewhere := (List.replicate 32 1, a) :: t.elsewhere }⟩,
  ⟨"the owner's address funded", "the owner's address is not as it was", atPublished r fun _ _ t _ =>
    some { t with ownerAddress := some { lamports := balance t.ownerAddress + 1, owner := .system, executable := false, data := [] }, rest := t.rest - 1 }⟩,
  -- when the chain goes on
  ⟨"the engine stops although nothing is missing", "the engine stopped, although", fun c => c |> atStep r fun p s => match s with
    | .boundary b (some _) => if Due r c p b then some (.boundary b none) else none | _ => none⟩,
  ⟨"an offset of half an epoch, and the chain goes on", "without what it needs", fun c => do
    -- (in a reading in which the feature waits for what it needs, the fault would be another one at the boundary where it is asked for)
    let c' ← atPublished r (fun p _ t _ => if r.waitsForNeeds ∧ p.state.feature = .asked then none else some t) c; some { c' with offset := c.slotsPerEpoch / 2 }⟩,
  ⟨"the engine without the feature", "published", fun c => c |> atStep r fun p s => match s with
    | .boundary b (some t) => if Due r c p b ∧ ¬ Ours (p.state.at b.epoch) then
        some (.boundary b (some { p.state with capitalization := p.state.capitalization + b.paidAll, rest := p.state.rest + b.paidAll, feature := t.feature })) else none | _ => none⟩,
  -- between the boundaries
  ⟨"data change in the middle of an epoch", "changed in the middle of an epoch", atWithin r fun _ t => do
    let (e, a) ← t.epochs.find? (·.2.owner = .ours); some (setAt t e (some { a with data := ← bump a.data 40 }))⟩,
  ⟨"a lamport leaves in the middle of an epoch", "changed in the middle of an epoch", atWithin r fun p t => do
    let (e, a) ← t.epochs.find? (·.2.owner = .ours); some { setAt t e (some { a with lamports := balance (p.state.at e) - 1 }) with rest := t.rest + (a.lamports + 1 - balance (p.state.at e)) }⟩,
  ⟨"an account vanishes in the middle of an epoch", "changed in the middle of an epoch", atWithin r fun _ t => do
    let (e, a) ← t.epochs.find? (·.2.owner = .ours); some { setAt t e none with capitalization := t.capitalization - a.lamports }⟩,
  ⟨"an account published in the middle of an epoch", "changed in the middle of an epoch", atWithin r fun p t => do
    let e := (← p.epoch) + 4; guard (t.at e = none); some { setAt t e (some { lamports := 5, owner := .ours, executable := false, data := [] }) with rest := t.rest - 5 }⟩,
  ⟨"the engine stops in the middle of an epoch", "the engine stopped in the middle", atStep r fun _ s => match s with | .within n (some _) => some (.within n none) | _ => none⟩,
  -- loading
  ⟨"a good snapshot refused", "refused without a reason", atLoad r true fun _ _ l _ => if l.partly then none else some (l, none)⟩,
  ⟨"taken although the manifest has another stake", "the manifest disagree", atLoad r true fun p now l x => do
    let m ← l.manifest.lookup (now + 1); guard (Retained p now now); let v ← m.voters.head?
    some ({ l with manifest := (now + 1, { m with voters := { v with stake := v.stake + 1 } :: m.voters.tail }) :: l.manifest }, x)⟩,
  ⟨"taken although the manifest has another sum", "the manifest disagree", atLoad r true fun p now l x => do
    let m ← l.manifest.lookup (now + 1); guard (Retained p now now); some ({ l with manifest := (now + 1, { m with total := m.total + 1 }) :: l.manifest }, x)⟩,
  ⟨"loaded with other accounts", "not those that were saved", atLoad r true fun _ _ l x => do
    let x ← x; let (e, a) ← x.state.epochs.find? (·.2.owner = .ours); some (l, some { x with state := setAt x.state e (some { a with lamports := a.lamports + 1 }) })⟩,
  ⟨"loaded with other authorized voters in memory", "are not those of the file", atMemory r fun _ now l m => if (l.manifest.lookup now).isNone then none else swap m now fun m => some { m with authorized := 1 :: m.authorized }⟩,
  ⟨"a snapshot from before the activation refused, which was taken without the feature", "without the feature was refused", atStep r fun p s => match s with
    | .load l (some _) => if ¬ OnInFile p l ∧ l.without = some true then some (.load l none) else none | _ => none⟩,
  ⟨"loaded with other stakes in memory", "after loading, the stakes", atMemory r fun _ now _ m => swap m (now + 1) fun m => some { m with total := m.total + 1 }⟩,
  ⟨"taken although an account is missing", "is missing", fun c => do
    -- the newest account is taken away by hand just before
    let cut ← atLoad r true (fun p now l x => if Retained p now now then some (l, x) else none) c
    let .load l (some x) ← cut.steps.getLast? | none
    let before := cut.steps.dropLast
    let now ← (cut.past.after r cut cut.steps.dropLast).bind (·.epoch)
    let s' := setAt x.state now none
    some { cut with steps := before ++ [.byHand s' none, .load l (some { x with state := s' })] }⟩,
  ⟨"taken although an account is damaged", "the account of epoch", fun c => do
    let cut ← atLoad r true (fun p now l x => if Retained p now now then some (l, x) else none) c
    let .load l (some x) ← cut.steps.getLast? | none
    let now ← (cut.past.after r cut cut.steps.dropLast).bind (·.epoch)
    let a ← x.state.at now
    let s' := setAt x.state now (some { a with data := ← poke a.data 31 1 })
    some { cut with steps := cut.steps.dropLast ++ [.byHand s' none, .load l (some { x with state := s' })] }⟩,
  -- The experiments of the three readers, and their neighbours. In brackets: the number in their list.
  -- (Where rent is free, a published account has 1 lamport. That is less than what `AsWithout` leaves as room, so such a place is no attack.)
  ⟨"[S1 L1 R3] an older published epoch is not in memory after loading, and the file had lost it", "are not there, although an account has them", fun c => do
    let gone (p : Past) (now : Nat) (l : Load) (x : Loaded) := (x.stakes.map (·.1)).find? fun e => e < now ∧ HasAccount p now e ∧ (l.had.lookup e).isSome
    c |> atLoad r true fun p now l x => do
      let x ← x; let e ← gone p now l x
      some ({ l with manifest := l.manifest.filter (·.1 ≠ e) }, some { x with stakes := x.stakes.filter (·.1 ≠ e) })⟩,
  ⟨"[S1 L1 R3] the same, and the file has it", "are not there, although", atLoad r true fun p now l x => do
    let x ← x; let e ← (l.manifest.map (·.1)).find? fun e => e < now ∧ HasAccount p now e; some (l, some { x with stakes := x.stakes.filter (·.1 ≠ e) })⟩,
  ⟨"[S2] taken although the stakes of this epoch are neither in the file nor in an account", "neither in the manifest nor in an account", atLoad r true fun p now l x => do
    let x ← x; let e ← [now, now + 1].find? fun e => ¬ HasAccount p now e ∧ (l.had.lookup e).isSome
    some ({ l with manifest := l.manifest.filter (·.1 ≠ e) }, some { x with stakes := x.stakes.filter (·.1 ≠ e) })⟩,
  ⟨"[S3 L2] the stakes of an epoch without an account are empty after loading", "are not those of the file", atStep r fun p s => match s with
    | .load l (some x) => do let now ← p.epoch
                             let m ← swapAny x.stakes (fun e => ¬ HasAccount p now e) fun m => some { m with voters := [], identities := [], total := 0, ranks := [] }
                             return .load l (some { x with stakes := m })
    | _ => none⟩,
  ⟨"[S3 L2] the stakes of an epoch without an account are others after loading", "are not those of the file", atStep r fun p s => match s with
    | .load l (some x) => do let now ← p.epoch
                             let m ← swapAny x.stakes (fun e => ¬ HasAccount p now e) fun m => some { m with voters := m.voters.map fun v => { v with stake := 3 * v.stake }, total := 3 * m.total }
                             return .load l (some { x with stakes := m })
    | _ => none⟩,
  ⟨"[S3 L2] the stakes of an epoch without an account are lost", "are not there, although the file has them", atStep r fun p s => match s with
    | .load l (some x) => do let now ← p.epoch
                             let e ← (l.manifest.map (·.1)).find? fun e => ¬ HasAccount p now e ∧ (now ≤ e ∨ r.keepsOld = true)
                             return .load l (some { x with stakes := x.stakes.filter (·.1 ≠ e) })
    | _ => none⟩,
  ⟨"[S3 L2] the same for a snapshot from before the activation", "are not there, although the file has them", atStep r fun p s => match s with
    | .load l (some x) => do let now ← p.epoch; guard (¬ OnInFile p l ∧ (l.manifest.lookup now).isSome); return .load l (some { x with stakes := x.stakes.filter (·.1 ≠ now) })
    | _ => none⟩,
  ⟨"[S3 L2] stakes that nobody has are in memory", "which neither the file nor an account has", atMemory r fun _ now _ m => do let (_, x) ← m.head?; guard ((m.lookup (now + 2)).isNone); some (m ++ [(now + 2, x)])⟩,
  ⟨"[S5 L11] another withdrawer in a vote account in memory", "are not those of the file", atMemory r fun _ now l m => if (l.manifest.lookup now).isNone then none else swap m now (inVote fun d => bump d 40)⟩,
  ⟨"[S5 L11] the history of rewards is cut in memory", "are not those of the file", atMemory r fun _ _ l m => swapAny m (fun e => (l.manifest.lookup e).isSome) (inVote lastCredit)⟩,
  ⟨"[S5 L11] what was rebuilt from an account has a withdrawer that nobody knows", "is made up", atMemory r fun _ _ l m =>
    swapAny m (fun e => (l.manifest.lookup e).isNone) (inVote fun d => if (content d).length > 40 then bump d 40 else none)⟩,
  ⟨"[S5 L11] what was rebuilt from an account has authorized voters that nobody knows", "is made up", atMemory r fun _ _ l m =>
    swapAny m (fun e => (l.manifest.lookup e).isNone) fun m => some { m with authorized := List.replicate 64 5 ++ m.authorized }⟩,
  ⟨"[S6 L3 R4] taken although an identity is missing in the file", "an identity is missing", atLoad r true fun p now l x => do
    let m ← swapAny l.manifest (fun e => HasAccount p now e) noIdentity; some ({ l with manifest := m }, x)⟩,
  ⟨"[S6 L3 R4] an identity is missing in memory", "are not those of the file", atMemory r fun p now l m => swapAny m (fun e => HasAccount p now e ∧ (l.manifest.lookup e).isSome) noIdentity⟩,
  ⟨"[S6 L3 R4] an identity is missing in what was rebuilt from an account", "an identity is missing", atMemory r fun _ _ l m => swapAny m (fun e => (l.manifest.lookup e).isNone) noIdentity⟩,
  ⟨"[S7 L6] a placeholder is emptied in the middle of an epoch", "changed in the middle of an epoch, and not only", atWithin r fun p t => do
    let (e, a) ← t.epochs.find? fun x => x.2.owner = .system ∧ (p.state.at x.1).isSome; some { setAt t e none with rest := t.rest + a.lamports }⟩,
  ⟨"[S7 L6] another program takes over a placeholder in the middle of an epoch", "changed in the middle of an epoch, and not only", atWithin r fun _ t => do
    let (e, a) ← t.epochs.find? fun x => x.2.owner = .system; some (setAt t e (some { a with owner := .other }))⟩,
  ⟨"[S7 L6] the money at the owner's address is taken away", "the account at the owner's address changed in the middle", atWithin r fun p t => do
    guard (p.state.ownerAddress.isSome); some { t with ownerAddress := none, rest := t.rest + balance t.ownerAddress }⟩,
  ⟨"[S7 L6] another program takes over the owner's address", "the account at the owner's address changed in the middle", atWithin r fun _ t => do
    let a ← t.ownerAddress; guard (a.owner = .system); some { t with ownerAddress := some { a with owner := .other } }⟩,
  ⟨"[S8 L10] another identity in the engine's own stakes for the next epoch", "the engine's own stakes for the next epoch", atBoundary r fun _ b t => do
    some ({ b with memory := ← swap b.memory (b.epoch + 1) fun m => do let (_, x) ← m.identities.head?; some { m with identities := (List.replicate 32 1, x) :: m.identities.tail } }, t)⟩,
  ⟨"[S8 R9] other signer indices in the engine's own stakes for the next epoch", "other signer indices", atBoundary r fun _ b t => do
    some ({ b with memory := ← swap b.memory (b.epoch + 1) fun m => some { m with ranks := m.ranks.map fun x => (x.1, x.2 + 1) } }, t)⟩,
  ⟨"[S8 L10] another sum in the engine's own stakes for the next epoch", "another sum of all stakes", atBoundary r fun _ b t => do
    some ({ b with memory := ← swap b.memory (b.epoch + 1) fun m => some { m with total := m.total + 1 } }, t)⟩,
  ⟨"[L10] the saved chain has other stakes than it published", "before saving: the stakes", atLoad r true fun _ now l x => do
    some ({ l with had := ← swap l.had (now + 1) fun m => some { m with total := m.total + 1 } }, x)⟩,
  ⟨"[L15 R9] other signer indices after loading", "indices", atMemory r fun _ now l m => do
    -- where the test program changed the file and no account has these stakes, there is nothing to compare the indices with
    guard ((l.had.lookup (now + 1)).any fun h => (l.manifest.lookup (now + 1)).any (fun m => decide (SameStakes r m h)))
    swap m (now + 1) fun m => some { m with ranks := m.ranks.map fun x => (x.1, x.2 + 1) }⟩,
  ⟨"[S9] an account that was there before with the right data stays below the minimum", "the published account has", atPublished r fun p b t a => do
    let x ← p.state.at b.epoch; guard (x.owner = .ours ∧ x.data = a.data ∧ x.lamports < a.lamports)
    some { setAt t b.epoch (some x) with capitalization := t.capitalization - (a.lamports - x.lamports) }⟩,
  ⟨"[S11 L13] the data of a closed account are left", "is not closed", atPublished r fun p b t _ => do let (e, a) ← expired r p b; some (setAt t e (some { a with lamports := 0 }))⟩,
  ⟨"[S11 L13] a closed account keeps its owner", "is not closed", atPublished r fun p b t _ => do let (e, a) ← expired r p b; some (setAt t e (some { a with lamports := 0, data := [] }))⟩,
  ⟨"[S12] one of these addresses is reserved", "is reserved", atBoundary r fun _ b t => some ({ b with reserved := true }, t)⟩,
  ⟨"[S12] a transfer to one of these addresses fails", "a transfer to one of these addresses failed", atStep r fun p s => match s with
    | .transfer to l true => if Arrives p.state to l false then none else some (.transfer to l false) | _ => none⟩,
  ⟨"[L4] the balance of a closed account goes to somebody else", "all other accounts went from", atPublished r fun p b t _ => do
    let (_, a) ← expired r p b; guard (b.without.any (room p · < a.lamports) = true); some { t with rest := t.rest + a.lamports, capitalization := t.capitalization + a.lamports }⟩,
  ⟨"[L4] the rent is taken from other accounts and not minted", "all other accounts went from", atPublished r fun p b t _ =>
    let m := minted p b t; if b.without.all (m ≤ room p ·) ∨ t.rest < m then none else some { t with rest := t.rest - m, capitalization := t.capitalization - m }⟩,
  ⟨"[L4] money is minted for somebody at the boundary", "all other accounts went from", atPublished r fun _ _ t _ =>
    some { t with rest := t.rest + 10 ^ 9, capitalization := t.capitalization + 10 ^ 9 }⟩,
  ⟨"[L4] money is minted for somebody between two boundaries", "since the last boundary the total money", atBoundary r fun p b t => do
    let w ← b.without; guard (p.up ≥ w.up); some ({ b with without := some { w with down := w.down + 10 ^ 9 } }, t)⟩,
  ⟨"[L4] other vote accounts are selected than without the feature", "are selected than without the feature", atBoundary r fun _ b t => do
    let w ← b.without; guard (w.voters ≠ []); some ({ b with without := some { w with voters := w.voters.tail } }, t)⟩,
  ⟨"money is minted into the new account under the name of a commission", "more commission is paid to one of these addresses", atBoundary r fun _ b t => do
    let a ← t.at b.epoch; guard (a.owner = .ours ∧ b.without.isSome)
    some ({ b with paid := (b.epoch, b.paidTo b.epoch + 10 ^ 9) :: b.paid.filter (·.1 ≠ b.epoch) }, { setAt t b.epoch (some { a with lamports := a.lamports + 10 ^ 9 }) with capitalization := t.capitalization + 10 ^ 9 })⟩,
  ⟨"[L14] another price of rent than without the feature", "price of rent", atBoundary r fun _ b t => do
    let w ← b.without; some ({ b with without := some { w with rate := w.rate + 1 } }, t)⟩,
  ⟨"[L14] the price of rent changes in the middle of an epoch", "price of rent", atWithin r fun _ t => some { t with rate := t.rate + 1 }⟩,
  ⟨"[L5] the runtime mints more into an account than all others lose, in the middle of an epoch", "all others lost only", atStep r fun p s => match s with
    | .within n (some t) => do
      let (e, a) ← t.epochs.find? (·.2.owner = .ours); let x := n.fell + 10 ^ 9; guard (p.state.own ≤ t.own)
      some (.within n (some { setAt t e (some { a with lamports := a.lamports + x }) with capitalization := t.capitalization + x }))
    | _ => none⟩,
  ⟨"[L5] the runtime mints one SOL into an account in the middle of an epoch, and the next epoch begins", "since the last boundary the total money", mintsInside⟩,
  ⟨"[L7] the feature publishes and its account still says that it is only asked for", "the feature was not switched on", atPublished r fun p _ t _ => if p.state.feature = .asked then some { t with feature := .asked } else none⟩,
  ⟨"[L7] the feature is switched on in the middle of an epoch", "switched on or off in the middle", atWithin r fun _ t => match t.feature with
    | .asked | .absent => some { t with feature := .since 1 } | _ => none⟩,
  ⟨"[L7] the feature is switched off at a boundary", "the feature was not switched on", atPublished r fun _ _ t _ => some { t with feature := .absent }⟩,
  ⟨"[L8] a broken snapshot is taken because the account of the feature is gone", "is missing", fun c => do
    let cut ← atLoad r true (fun p now l x => if Retained p now now then some (l, x) else none) c
    let .load l (some x) ← cut.steps.getLast? | none
    let now ← (cut.past.after r cut cut.steps.dropLast).bind (·.epoch)
    let s' := { setAt x.state now none with feature := .absent }
    some { cut with steps := cut.steps.dropLast ++ [.byHand s' none, .load l (some { x with state := s' })] }⟩,
  ⟨"[L9] the slot is not in the epoch", "is not in epoch", atBoundary r fun _ b t => some ({ b with slot := b.slot * 2 + 10000 }, t)⟩,
  ⟨"[L9] the slot of a saved block is not in the epoch", "is not in epoch", atLoad r true fun _ _ l x => some ({ l with slot := l.slot * 2 + 10000 }, x)⟩,
  ⟨"[L12 R8] the recording is cut off", "ends before the test program", fun c => if c.steps.length ≥ 2 then some { c with steps := c.steps.dropLast, finished := false } else none⟩,
  ⟨"[R7] the engine has no stakes for the next epoch", "has no stakes for the next epoch", atBoundary r fun _ b t => some ({ b with voters := [], memory := b.memory.filter (·.1 ≠ b.epoch + 1) }, t)⟩,
  ⟨"stakes that were captured change at a later boundary", "that were in memory are others now", atBoundary r fun p b t => do
    let m ← swapAny b.memory (fun e => (p.memory.lookup e).isSome) fun m => some { m with total := m.total + 1 }; some ({ b with memory := m }, t)⟩,
  ⟨"the stakes of this epoch are lost at the boundary into it", "are no longer in memory", atBoundary r fun p b t => do
    guard ((p.memory.lookup b.epoch).isSome); some ({ b with memory := b.memory.filter (·.1 ≠ b.epoch) }, t)⟩,
  ⟨"the engine does not write all stakes into the file", "did not write the stakes", atLoad r true fun p now l x => do
    let e ← (l.had.map (·.1)).find? fun e => r.mayRetire = false ∨ ¬ HasAccount p now e; some ({ l with left := [e] }, x)⟩,
  -- The findings about the second edition, [T...], in the order of the table in REPORT.md
  ⟨"[T1] the engine could not save, and that was taken for a refusal", "could not save", atStep r fun _ s => match s with | .load l _ => some (.unsaved l.slot) | _ => none⟩,
  ⟨"[T2] block fees are paid to a published account", "block fees are paid to an account of this owner", atStep r fun _ s => match s with
    | .within n (some t) => do
      let (e, a) ← t.epochs.find? (·.2.owner = .ours); guard (n.fell ≥ 10 ^ 6)
      some (.within { n with fees := (e, 10 ^ 6) :: n.fees } (some { setAt t e (some { a with lamports := a.lamports + 10 ^ 6 }) with capitalization := t.capitalization + 10 ^ 6 }))
    | _ => none⟩,
  ⟨"[T2] the same, and the engine does not say that they are fees", "of block fees have to be burned here", atBoundary r fun p b t => do
    let w ← b.without; let (e, _) ← p.state.epochs.find? (·.2.owner = .ours); some ({ b with without := some { w with fees := (e, 2 * 10 ^ 9) :: w.fees } }, t)⟩,
  ⟨"[T2] a commission is paid to a published account", "a commission is paid to an account of this owner", atBoundary r fun p b t => do
    let (e, a) ← older p b t; guard (b.paidTo e = 0)
    some ({ b with paid := (e, 10 ^ 6) :: b.paid.filter (·.1 ≠ e) }, { setAt t e (some { a with lamports := a.lamports + 10 ^ 6 }) with capitalization := t.capitalization + 10 ^ 6 })⟩,
  ⟨"[T3] a commission goes to somebody else than without the feature", "gets another amount in this block", atBoundary r fun p b t => do
    let w ← b.without; let (k, n, _) ← b.moved.find? fun x => x.2.2 = 0 ∧ x.2.1 > room p w; guard (k ≠ List.replicate 32 9)
    some ({ b with moved := (List.replicate 32 9, n, 0) :: b.moved.filter (·.1 ≠ k) }, t)⟩,
  ⟨"[T3] somebody got another amount between two boundaries than without the feature", "got another amount since the last boundary", atBoundary r fun _ b t => do
    let w ← b.without; some ({ b with without := some { w with movedInside := (List.replicate 32 9, 10 ^ 9, 0) :: w.movedInside } }, t)⟩,
  ⟨"[T4] the commissions are a little too high at three addresses, and far too high together", "more commission is paid", atBoundary r fun p b t => do
    let w ← b.without; let n := room p w; guard (0 < n)
    let es := [195, 196, 197]; guard (es.all fun e => t.at e = none ∧ b.paidTo e = 0)
    let t' := es.foldl (fun t e => setAt t e (credit none n)) t
    some ({ b with paid := b.paid ++ es.map (·, n) }, { t' with capitalization := t.capitalization + 3 * n })⟩,
  ⟨"[T7] taken while rewards are paid, although the stakes of the epoch before are nowhere", "neither in the manifest nor in an account", atLoad r true fun p now l x => do
    let x ← x; guard (p.state.rewards ∧ 0 < now); let e := now - 1; guard (¬ HasAccount p now e ∧ (l.had.lookup e).isSome)
    some ({ l with manifest := l.manifest.filter (·.1 ≠ e) }, some { x with stakes := x.stakes.filter (·.1 ≠ e) })⟩,
  ⟨"[T8] the engine's own stakes for the next epoch lost the history of rewards", "lost or made up in the vote accounts", atBoundary r fun _ b t => do
    some ({ b with memory := ← swap b.memory (b.epoch + 1) (inVote lastCredit) }, t)⟩,
  ⟨"[T8] the engine's own stakes for the next epoch have a withdrawer that nobody knows", "lost or made up in the vote accounts", atBoundary r fun _ b t => do
    some ({ b with memory := ← swap b.memory (b.epoch + 1) (inVote fun d => bump d 40) }, t)⟩,
  ⟨"[T8] the engine's own stakes for the next epoch have no authorized voters", "other authorized voters for the next epoch", atBoundary r fun _ b t => do
    guard (b.without.any (·.authorized.isSome)); some ({ b with memory := ← swap b.memory (b.epoch + 1) fun m => some { m with authorized := [] } }, t)⟩] ++
  (if r.keepsOldInMemory = false then [] else [
  ⟨"[T9] older stakes that no account has are dropped at a boundary", "older stakes, which no account has", atBoundary r fun p b t => do
    let w ← b.without; let e ← legacy p t b.epoch t.rewards (b.memory.filter (·.1 ∈ w.sets)); some ({ b with memory := b.memory.filter (·.1 ≠ e) }, t)⟩,
  ⟨"[T9] older stakes that no account has are dropped before saving", "before saving: older stakes", atLoad r true fun p now l x => do
    let x ← x; let e ← legacy p p.state now p.state.rewards l.had; let cut := (fun (s : List (Nat × Stakes)) => s.filter (·.1 ≠ e))
    some ({ l with manifest := cut l.manifest, had := cut l.had }, some { x with stakes := cut x.stakes })⟩]) ++
  (if r.keepsEveryField = false then [] else [
  ⟨"[T6] a withdrawer is empty in memory", "are not those of the file", atMemory r fun _ _ l m => swapAny m (fun e => (l.manifest.lookup e).isSome) (inVote noWithdrawer)⟩,
  ⟨"[T6] the balances and the stake history are lost in memory", "are not those of the file", atMemory r fun _ _ l m => swapAny m (fun e => (l.manifest.lookup e).isSome) fun m => some { m with more := [] }⟩,
  ⟨"[T6] a withdrawer is empty in the engine's own stakes for the next epoch", "lost or made up in the vote accounts", atBoundary r fun _ b t => do
    some ({ b with memory := ← swap b.memory (b.epoch + 1) (inVote noWithdrawer) }, t)⟩]) ++
  (if r.emptyIsInvented = false then [] else [
  ⟨"[T5] a withdrawer is empty in what was rebuilt from an account", "is made up", atMemory r fun _ _ l m => swapAny m (fun e => (l.manifest.lookup e).isNone ∧ (l.had.lookup e).isSome) (inVote noWithdrawer)⟩,
  ⟨"[T5] the authorized voters are missing in what was rebuilt from an account", "is made up", atMemory r fun _ _ l m =>
    swapAny m (fun e => (l.manifest.lookup e).isNone ∧ (l.had.lookup e).isSome) fun m => some { m with authorized := [] }⟩]) ++
  -- only if the reading asks anything of this tool
  if r.reducedKeeps = false then [] else [
  ⟨"the reduced chain lost an account that is retained", "did not survive the reduction", atStep r fun p s => match s with
    | .reduced t => do let now ← p.epoch; guard (r.reducedKeeps = true ∧ Retained p now now); some (.reduced (setAt t now none)) | _ => none⟩]

/-- The other side: changes after which a recording still follows the rules, so the judge has to accept it. Each one is an experiment of a reader in which
    the first edition said no. -/
def allowed (r : Reading) : List Attack := [
  ⟨"[S2] refused, and the stakes of this epoch are neither in the file nor in an account", "", atLoad r true fun p now l _ => do
    guard (OnInFile p l); let e ← [now, now + 1].find? fun e => ¬ HasAccount p now e ∧ (l.had.lookup e).isSome; some ({ l with manifest := l.manifest.filter (·.1 ≠ e) }, none)⟩,
  ⟨"[S4 R2] refused without the feature, as the engine without the feature refuses it", "", atStep r fun p s => match s with
    | .load l _ => if ¬ OnInFile p l then some (.load { l with without := some false } none) else none | _ => none⟩,
  ⟨"[S6 L3] refused, and an identity is missing in the file", "", atLoad r true fun p now l _ => do
    guard (OnInFile p l); let m ← swapAny l.manifest (fun e => HasAccount p now e) noIdentity; some ({ l with manifest := m }, none)⟩,
  ⟨"[T7] refused while rewards are paid, and the stakes of the epoch before are nowhere", "", atLoad r true fun p now l _ => do
    guard (OnInFile p l ∧ p.state.rewards ∧ 0 < now); let e := now - 1; guard (¬ HasAccount p now e ∧ (l.had.lookup e).isSome); some ({ l with manifest := l.manifest.filter (·.1 ≠ e) }, none)⟩] ++
  (if r.emptyIsInvented then [] else [
  ⟨"[T5] rebuilt from an account with the right authorized voters, and all else is empty", "", atMemory r fun _ _ l m => do
    let e ← (m.map (·.1)).find? fun e => (l.manifest.lookup e).isNone ∧ (l.had.lookup e).isSome
    swap m e fun m => do some { m with authorized := (← l.had.lookup e).authorized }⟩,
  ⟨"[T5] rebuilt from an account with one right withdrawer, and all else is empty", "", atMemory r fun _ _ l m => do
    let e ← (m.map (·.1)).find? fun e => (l.manifest.lookup e).isNone ∧ (l.had.lookup e).isSome
    let had ← l.had.lookup e
    swap m e fun m => do
      let v ← m.voters.head?; let o ← had.voters.find? (·.key = v.key); let w ← readVote o.account
      some { m with voters := { v with account := v.account.take 36 ++ w.withdrawer ++ v.account.drop 68 } :: m.voters.tail }⟩]) ++
  (if r.keepsEveryField then [] else [
  ⟨"[T6] a withdrawer is empty in memory", "", atMemory r fun _ _ l m => swapAny m (fun e => (l.manifest.lookup e).isSome) (inVote noWithdrawer)⟩,
  ⟨"[T6] a withdrawer is empty in the engine's own stakes for the next epoch", "", atBoundary r fun _ b t => do
    some ({ b with memory := ← swap b.memory (b.epoch + 1) (inVote noWithdrawer) }, t)⟩])

end EpochStakes.Attack
