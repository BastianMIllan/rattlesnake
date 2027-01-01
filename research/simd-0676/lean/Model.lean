-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/-
  Recordings that follow the rules, before any real engine with the feature is recorded. `publish` takes a recording of the
  engine WITHOUT the feature (a real one, or one of the small chains below) and puts into it what the text asks for: the
  accounts, the money, the switched feature, the stakes that an account gives back. Only for tests: whether the result
  follows the rules is decided by the judge, like for any other. No engine with the feature has a part in it.
-/
import Format
import Judge
namespace EpochStakes.Model

def Vote.bytes (v : Vote) (size : Nat := 3762) : Bytes :=
  let account := le 4 3 ++ v.node ++ v.withdrawer ++ v.inflationCollector ++ v.blockCollector ++ le 2 v.inflationBps ++ le 2 v.blockBps
    ++ le 8 v.pending ++ (match v.bls with | none => [0] | some k => 1 :: k) ++ le 8 v.votes.length ++ v.votes.flatten ++ (match v.root with | none => [0] | some k => 1 :: k)
    ++ le 8 v.voters.length ++ v.voters.flatten ++ le 8 v.credits.length ++ (v.credits.map fun c => le 8 c.1 ++ le 8 c.2.1 ++ le 8 c.2.2).flatten ++ v.time
  account ++ zeros (size - account.length)

def snapshot (r : Reading) (b : Boundary) : Snapshot :=
  let es := (b.voters.filterMap (describe r)).mergeSort fun x y => decide (x.vote ≤ y.vote)
  let set := signers b.good es
  { epoch := b.epoch, total := (es.map (·.stake)).sum, entries := es.map fun e => { e with signer := indexOf set e } }

def ranksOf (s : Snapshot) : List (Bytes × Nat) := (s.entries.filter (·.signer ≠ noIndex)).map fun e => (e.vote, e.signer)
def identitiesOf (s : Snapshot) : List (Bytes × Nat × List Bytes) :=
  (((s.entries.filter (·.stake ≠ 0)).map (·.node)).eraseDups.mergeSort fun x y => decide (x ≤ y)).map fun n =>
    let own := s.entries.filter fun e => e.node = n ∧ e.stake ≠ 0; (n, (own.map (·.stake)).sum, own.map (·.vote))

/-- what an account alone gives back: everything that the format omits is empty -/
def rebuilt (s : Snapshot) : Stakes :=
  { voters := s.entries.map fun e => { key := e.vote, stake := e.stake, account := Vote.bytes (size := 0) {
      node := e.node, inflationCollector := e.inflationCollector, blockCollector := e.blockCollector, inflationBps := e.inflationBps, blockBps := e.blockBps, pending := e.pending
      bls := if e.bls = zeros 48 then none else some e.bls, credits := if e.lastEpoch = noEpoch ∧ e.accumulated = 0 then [] else [(e.lastEpoch, e.accumulated, e.previous)]
      withdrawer := zeros 32, votes := [], root := none, voters := [], time := zeros 16 } }
    total := s.total, identities := identitiesOf s, authorized := [], more := [], ranks := ranksOf s }

/-- Inflation is a share of all money: where the sum grew by `grew` from `sum` without the feature, it grows by the same share of the difference too. -/
def drift (own sum grew : Nat) : Int := if sum = 0 then 0 else ((own : Int) - sum) * grew / sum

/-- in the order of the epochs -/
def ordered {α : Type} (l : List (Nat × α)) : List (Nat × α) := l.mergeSort fun x y => decide (x.1 ≤ y.1)

/-- money and accounts after the first block of an epoch; `s` and `t` are the states before and after in the chain without the feature -/
def boundary (r : Reading) (c : Recording) (p : Past) (b : Boundary) (s t : State) : State :=
  let o := p.state
  let more := drift o.capitalization s.capitalization (t.rest - s.rest)
  let u : State := { t with rest := (more + o.rest + t.rest - s.rest).toNat, capitalization := (more + o.capitalization + t.capitalization - s.capitalization).toNat, elsewhere := o.elsewhere
                            ownerAddress := credit o.ownerAddress b.paidOwner, feature := if Waits r c p b then .asked else o.feature.Switched p.epoch.isNone b.slot }
  if ¬ Due r c p b then { u with epochs := (places p b o).filterMap fun e => (credit (o.at e) (b.paidTo e)).map (e, ·) }
  else
    let data := (snapshot r b).encode
    let new : Account := { owner := .ours, executable := false, data
                           lamports := if Already p b data then balance (o.at b.epoch) + b.paidTo b.epoch else funded r p b t.rate data.length }
    let epochs := ((b.epoch :: places p b o).eraseDups.mergeSort).filterMap fun e =>
      if e = b.epoch then (if r.replacesPlanted ∨ ¬ Ours (o.at e) then some (e, new) else (credit (o.at e) (b.paidTo e)).map (e, ·))
      else if Closes r p b e then (if r.paidThenClosed then none else (credit none (b.paidTo e)).map (e, ·))
      else (credit (o.at e) (b.paidTo e)).map (e, ·)
    let u := { u with epochs }
    { u with capitalization := u.capitalization + minted p b u - burned r p b }

/-- The accounts at the addresses, if `s` became `t` in the chain without the feature by getting money. `burnt`: what was a block fee there and is burned here. -/
def gained (o s t : State) (burnt : List (Nat × Nat) := []) : State :=
  let more (a b x : Option Account) : Option Account := credit x (balance b - balance a)
  let extra := drift o.capitalization s.capitalization (t.capitalization - s.capitalization)
  { t with rest := (extra + o.rest + t.rest - s.rest).toNat, capitalization := (extra + o.capitalization + t.capitalization - s.capitalization).toNat - (burnt.map (·.2)).sum, elsewhere := o.elsewhere, feature := if s.feature = t.feature then o.feature else t.feature
           ownerAddress := more s.ownerAddress t.ownerAddress o.ownerAddress
           epochs := (((o.epochs ++ t.epochs).map (·.1)).eraseDups.mergeSort).filterMap fun e => (credit (o.at e) (balance (t.at e) - balance (s.at e) - ((burnt.filter (·.1 = e)).map (·.2)).sum)).map (e, ·) }

/-- The chain that the text asks for, from one of the engine without the feature -/
def publish (r : Reading) (base : Recording) : Recording := Id.run do
  let c := base
  let mut p := c.past
  let mut s := c.start
  let mut extra : List (Nat × Stakes) := []
  let mut steps := #[]
  let plus (l extra : List (Nat × Stakes)) : List (Nat × Stakes) := ordered (l ++ extra.filter fun x => (l.lookup x.1).isNone)
  for x in c.steps do
    let y : Step := match x with
      | .boundary b (some t) =>
        let b := { b with memory := plus b.memory extra }
        -- a commission for an address that has an account of this owner is burned
        let (gone, paid) := b.paid.partition fun x => decide (Ours (p.state.at x.1) ∧ ¬ (Due r c p b ∧ Closes r p b x.1))
        let b := { b with paid }
        let t := { t with capitalization := t.capitalization - (gone.map (·.2)).sum }
        if On r c p b ∧ ¬ Ready r c p b then .boundary b none else .boundary b (some (boundary r c p b s t))
      | .within i (some t) =>
        let (burnt, fees) := i.fees.partition fun x => decide (Ours (p.state.at x.1)); .within { i with fees } (some (gained p.state s t burnt))
      | .byHand t l =>
        -- the test program keeps the sum; what it did to an address it does here as well
        let u := gained p.state s t
        let changed := ((s.epochs ++ t.epochs).map (·.1)).eraseDups.filter fun e => s.at e ≠ t.at e
        let u := { u with epochs := ordered ((u.epochs.filter fun (x : Nat × Account) => x.1 ∉ changed) ++ changed.filterMap fun e => (t.at e).map (e, ·))
                          elsewhere := t.elsewhere, ownerAddress := if s.ownerAddress = t.ownerAddress then p.state.ownerAddress else t.ownerAddress, capitalization := p.state.capitalization }
        .byHand { u with rest := p.state.total - u.own } l
      | .reduced t => let u := { p.state with rest := t.rest }; .reduced { u with capitalization := u.total }
      | .load l after =>
        let l := { l with manifest := plus l.manifest (extra.filter fun x => (l.had.lookup x.1).isNone), had := plus l.had extra }
        if OnInFile p l then
          let now := p.epoch.getD 0
          if !(wrongs r c p l now).isEmpty || silent r p l now then .load l none
          else
            let more := (retained p now).filterMap fun S =>
              if (l.manifest.lookup (S + 1)).isNone ∧ (Needed p.state.rewards now (S + 1) ∨ (l.had.lookup (S + 1)).isSome ∨ r.rebuildsAll) then ((p.state.at S).bind (decode ·.data)).map fun s => (S + 1, if r.emptyIsInvented then (l.had.lookup (S + 1)).getD (rebuilt s) else rebuilt s) else none
            -- the engine without the feature took this file: its own stakes; otherwise those of the file, with their signers
            let file (e : Nat) (m : Stakes) : Stakes := match (after.bind (·.stakes.lookup e)).or (l.had.lookup e) with
              | some h => if SameStakes r { m with ranks := [] } { h with ranks := [] } then h else m
              | none => m
            .load l (some { state := p.state, stakes := plus (l.manifest.map fun m => (m.1, file m.1 m.2)) more })
        else .load l (after.map fun x => { x with state := p.state })
      | x => x
    steps := steps.push y
    match x with
    | .boundary _ (some t) | .within _ (some t) | .byHand t _ | .reduced t => s := t
    | .load _ (some x) => s := x.state
    | _ => pure ()
    match y with
    | .load l (some x) => extra := x.stakes.filter fun y => (l.manifest.lookup y.1).isNone
    | _ => pure ()
    -- the program that was recorded would go on differently after this
    let other := match x, y with | .load _ (some _), .load _ none | .load _ none, .load _ (some _) => true | _, _ => false
    match p.next r c y with
    | some q => p := q
    | none => return { c with steps := steps.toList, finished := true }
    if other then return { c with steps := steps.toList, finished := true }
  -- where the test program gave up because something was missing that the feature would have made, the chain ends
  return { c with steps := steps.toList, finished := true }

/-! ## Small chains without the feature -/

def key (n : Nat) : Bytes := List.replicate 31 (UInt8.ofNat (n * 7)) ++ [UInt8.ofNat n]
def bls (n : Nat) : Bytes := 0xa0 :: List.replicate 46 (UInt8.ofNat (n * 11)) ++ [UInt8.ofNat n]

/-- vote accounts of many kinds; they change a little from epoch to epoch -/
def voters (epoch : Nat) : List Voter :=
  let v (i : Nat) (f : Vote → Vote := id) (stake : Nat := 1000 + i) : Voter := { key := key i, stake, account := Vote.bytes (f {
    node := key (100 + i), withdrawer := List.replicate 32 9, inflationCollector := key i, blockCollector := key (100 + i), inflationBps := 100 * i, blockBps := 10000
    pending := 0, bls := some (bls i), credits := (List.range (min epoch 5)).map fun k => (k, 100 * k + 90, 100 * k)
    votes := [List.replicate 13 7], root := some (le 8 5), voters := List.replicate 2 (List.replicate 40 3), time := List.replicate 16 1 }) }
  [v 1, v 2, v 3 (stake := 5000), v 4 (stake := 5000), v 5 ({ · with inflationBps := 65535, blockBps := 10001 }), v 6 ({ · with bls := none }),
   v 7 ({ · with node := key 200 }), v 8 ({ · with node := key 200 }), v 9 ({ · with bls := some (bls 77) }), v 10 ({ · with bls := some (bls 77) }),
   v 11 ({ · with bls := some (List.replicate 48 255) }), v 12 (stake := 0), v 13 ({ · with pending := 12345 * epoch }),
   v 14 ({ · with credits := [(3, 2 ^ 64 - 1, 5), (1000000, 9, 40)] }), v 15 ({ · with inflationCollector := key 250, blockCollector := key 251 })]
def good : List Bytes := bls 77 :: (List.range 20).map bls

structure Plan where
  epochs : List Nat
  since : Feature := .since 0
  /-- accounts that the genesis file has at these addresses -/
  planted : List (Nat × Account) := []
  paid : Nat → List (Nat × Nat) := fun _ => []
  rateAt : Nat → Nat := fun _ => 6960
  /-- a snapshot is loaded in these epochs, as often as an epoch is there; with these epochs' stakes taken out of the file -/
  loadAfter : List (Nat × List Nat) := []
  partly : Bool := false
  reducedAfter : List Nat := []
  short : Nat := 0
  few : Bool := false
  /-- the rewards of the epoch before are still being paid at each moment -/
  rewards : Bool := false

/-- one of them -/
def without (plan : Plan) : Recording := Id.run do
  let rest := 10 ^ 15
  let start : State := { capitalization := rest + (plan.planted.map (·.2.lamports)).sum, rest, epochs := plan.planted, elsewhere := [], ownerAddress := none, rate := plan.rateAt 0, rewards := plan.rewards
                         feature := if plan.since = .since 0 then .since 0 else .absent, alpenglow := .since 0, ticket := .since 0 }
  let c : Recording := { slotsPerEpoch := 32 * 2 ^ plan.short, offset := 32 * 2 ^ plan.short, short := plan.short, start, steps := [], finished := true }
  let mut s := start
  let mut steps := #[]
  let mut known : List (Nat × Stakes) := []
  for e in 0 :: plan.epochs do
    let vs := if plan.few then (voters e).take 3 else voters e
    let b : Boundary := { slot := c.firstSlot e, epoch := e, voters := vs, good, memory := [], reserved := false, paid := plan.paid e, paidOwner := 0, without := none }
    let sn := snapshot {} b
    let m : Stakes := { voters := vs, authorized := vs.flatMap (·.key), more := le 8 e, total := sn.total, identities := identitiesOf sn, ranks := ranksOf sn }
    -- a chain begins with the stakes of the epochs 0 and 1; five older ones are kept
    known := ((if e = 0 then [(0, m)] else known.drop (known.length - 6)) ++ [(e + 1, m)])
    let paid := b.paidAll
    let t := { s with rest := s.rest + 1000 * e, capitalization := s.capitalization + 1000 * e + paid, rate := plan.rateAt e, epochs := places { c.past with state := s } b s |>.filterMap fun e => (credit (s.at e) (b.paidTo e)).map (e, ·) }
    steps := steps.push (.boundary { b with memory := known } (some t))
    -- users pay to the newest address, to one that comes later and to the owner's; rewards are minted in parts, fees are burned; then the feature is asked for
    let pay (l : List (Nat × Account)) (e n : Nat) := l.filter (·.1 ≠ e) ++ ((credit (l.lookup e) n).map (e, ·)).toList
    for (to, n) in [(some e, 10000000), (some (e + 3), 20000000), (none, 5000000)] do steps := steps.push (.transfer to n true)
    let u := { t with rest := t.rest - 35000000 + 500 - 100, capitalization := t.capitalization + 400, ownerAddress := credit t.ownerAddress 5000000
                      epochs := ordered (pay (pay t.epochs e 10000000) (e + 3) 20000000)
                      feature := if plan.since ≠ .since 0 ∧ e = plan.epochs.headD 0 then .asked else t.feature }
    steps := steps.push (.within { fell := 35000100 } (some u))
    s := u
    if e ∈ plan.reducedAfter then
      s := { s with rest := s.rest - 7777, capitalization := s.capitalization - 7777 }
      steps := steps.push (.reduced s)
    for (a, gone) in plan.loadAfter do if a = e then
      let file := known.filter fun x => x.1 ∉ gone
      steps := steps.push (.load { slot := c.firstSlot e + 3, partly := plan.partly, left := [], manifest := file.map fun x => (x.1, { x.2 with ranks := [] }), had := known, good, without := none } (some { state := s, stakes := file }))
      known := file
  return { c with steps := steps.toList }

def money (n : Nat) : Account := { lamports := n, owner := .system, executable := false, data := [] }
def planted (n : Nat) : Account := { lamports := n, owner := .ours, executable := false, data := List.replicate 32 7 }

/-- an account for epoch 2 with exactly the data that the chain will publish there, and with too little money -/
def right (n : Nat) : Account :=
  let c := publish {} (without { epochs := [1, 2], few := true })
  let data := (c.steps.findSome? fun s => match s with | .boundary b (some t) => if b.epoch = 2 then (t.at 2).map (·.data) else none | _ => none).getD []
  { lamports := n, owner := .ours, executable := false, data }

def plans : List (String × Plan) := [
  ("model: every epoch", { epochs := [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], loadAfter := [(0, []), (1, []), (5, []), (9, []), (9, [])] }),
  ("model: epochs without blocks", { epochs := [1, 2, 5, 6, 12, 13, 14, 30, 31], few := true, loadAfter := [(6, []), (13, [])] }),
  ("model: turned on later", { epochs := [1, 2, 3, 4, 9, 10, 11, 12, 13], since := .asked, few := true, loadAfter := [(1, []), (3, []), (12, [])] }),
  ("model: money in front", { epochs := [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], few := true, planted := [(1, money 1000000), (2, money (10 ^ 12)), (20, money 900000)] }),
  ("model: accounts of this owner from genesis", { epochs := [1, 2, 4, 5, 9, 10, 11, 12], few := true, planted := [(3, planted 5000), (4, planted (10 ^ 10))] }),
  ("model: the same, turned on later", { epochs := [1, 2, 4, 5, 9, 10, 11, 12], since := .asked, few := true, planted := [(1, planted 7000), (3, planted 5000), (4, planted (10 ^ 10))] }),
  ("model: the right account is there already, with too little money", { epochs := [1, 2, 3, 4, 10, 11], few := true, planted := [(2, right 900000)] }),
  ("model: a commission is paid to these addresses", { epochs := [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], few := true, paid := fun e => if e = 9 then [(1, 1000000), (9, 1000000), (11, 1000000)] else [] }),
  ("model: the price of rent changes", { epochs := [1, 2, 3, 4, 5], few := true, rateAt := fun e => if e < 3 then 6960 else if e < 5 then 9000 else 5080 }),
  ("model: an old epoch is not in the file", { epochs := [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], few := true, loadAfter := [(7, [4]), (8, [])] }),
  ("model: the next epoch is not in the file", { epochs := [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], loadAfter := [(7, [8]), (9, [])] }),
  ("model: only a part is read", { epochs := [1, 2, 3, 4], few := true, loadAfter := [(3, [])], partly := true }),
  ("model: reduced to a few accounts", { epochs := [1, 2, 3, 4, 5], few := true, reducedAfter := [3], loadAfter := [(3, [])] }),
  ("model: short epochs at the start", { epochs := [1, 2, 3, 4, 5, 6, 7, 8, 9], few := true, short := 3, loadAfter := [(2, []), (6, [])] }),
  ("model: while rewards are being paid", { epochs := [1, 2, 3, 4, 5, 6], since := .asked, few := true, rewards := true, loadAfter := [(2, []), (3, [0]), (6, [])] })]

end EpochStakes.Model
