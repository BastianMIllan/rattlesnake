-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/-
  The program that decides whether a recording follows the rules, and the proof that it's right for every recording
  and every reading: `judge r c = true ↔ Follows r c`.

  It works with lists of faults in plain words, so that a refusal says what is wrong. Each list is empty exactly if
  its rule holds.
-/
import Layout
namespace EpochStakes

/-- nothing if it holds, otherwise this fault -/
def must (fault : String) (p : Prop) [Decidable p] : List String := if p then [] else [fault]
/-- this fault if it holds, otherwise nothing -/
def found (fault : String) (p : Prop) [Decidable p] : List String := if p then [fault] else []

theorem must_nil {f : String} {p : Prop} [Decidable p] : must f p = [] ↔ p := by
  unfold must; split <;> simp_all
theorem found_nil {f : String} {p : Prop} [Decidable p] : found f p = [] ↔ ¬ p := by
  unfold found; split <;> simp_all

/-! ## A well-formed snapshot -/

theorem bytes_lt_trans {a b c : Bytes} (h : a < b) (h' : b < c) : a < c := List.lt_trans h h'

def rising : List Entry → Bool
  | a :: b :: l => decide (a.vote < b.vote) && rising (b :: l)
  | _ => true

theorem rising_iff (l : List Entry) : rising l = true ↔ l.Pairwise (·.vote < ·.vote) := by
  induction l with
  | nil => simp [rising]
  | cons a l ih =>
    cases l with
    | nil => simp [rising]
    | cons b l =>
      simp only [rising, Bool.and_eq_true, decide_eq_true_eq, ih]
      constructor
      · rintro ⟨h, p⟩
        refine List.pairwise_cons.mpr ⟨fun x hx => ?_, p⟩
        rcases List.mem_cons.mp hx with rfl | hx
        · exact h
        · exact bytes_lt_trans h ((List.pairwise_cons.mp p).1 x hx)
      · intro p
        have := List.pairwise_cons.mp p
        exact ⟨this.1 b (by simp), this.2⟩

/-- the set of signers is made once, not for each entry -/
def indicesRight (good : List Bytes) (es : List Entry) : Bool :=
  let set := signers good (es.map (·.unsigned))
  es.all fun e => decide (e.signer = indexOf set e.unsigned)

def formFaults (good : List Bytes) (epoch : Nat) (s : Snapshot) : List String :=
  must s!"the header says epoch {s.epoch}, the address is that of {epoch}" (s.epoch = epoch)
  ++ must s!"{s.entries.length} entries, more than 2,000" (s.entries.length ≤ 2000)
  ++ must "the vote keys are not strictly increasing" (rising s.entries = true)
  ++ must "the total is not the sum of the stakes" (s.total = (s.entries.map (·.stake)).sum)
  ++ must "a signer index is not the canonical one" (indicesRight good s.entries = true)

theorem formFaults_nil (good : List Bytes) (epoch : Nat) (s : Snapshot) :
    formFaults good epoch s = [] ↔ WellFormed good epoch s := by
  simp only [formFaults, List.append_eq_nil_iff, must_nil, rising_iff, indicesRight, List.all_eq_true, decide_eq_true_eq]
  exact ⟨fun ⟨⟨⟨⟨a, b⟩, c⟩, d⟩, e⟩ => ⟨a, b, c, d, e⟩, fun ⟨a, b, c, d, e⟩ => ⟨⟨⟨⟨a, b⟩, c⟩, d⟩, e⟩⟩

/-! ## The right vote accounts -/

/-- what the entries have to be is worked out once -/
def sameVoters (r : Reading) (voters : List Voter) (es : List Entry) : Bool :=
  let want := voters.map (describe r)
  let have_ := es.map fun e => some e.unsigned
  want.all (fun x => decide (x ∈ have_)) && have_.all (fun x => decide (x ∈ want))

theorem sameVoters_iff (r : Reading) (voters : List Voter) (s : Snapshot) :
    sameVoters r voters s.entries = true ↔ SameVoters r voters s := by
  simp only [sameVoters, Bool.and_eq_true, List.all_eq_true, decide_eq_true_eq, List.mem_map, forall_exists_index, and_imp,
    forall_apply_eq_imp_iff₂]
  constructor
  · rintro ⟨h1, h2⟩
    exact ⟨fun x hx => let ⟨e, he, q⟩ := h1 x hx; ⟨e, he, q.symm⟩, h2⟩
  · rintro ⟨h1, h2⟩
    exact ⟨fun x hx => let ⟨e, he, q⟩ := h1 x hx; ⟨e, he, q.symm⟩, h2⟩

instance (r : Reading) (voters : List Voter) (s : Snapshot) : Decidable (SameVoters r voters s) :=
  decidable_of_iff _ (sameVoters_iff r voters s)

/-! ## "these bytes are a snapshot with ..." is decided by the decoder -/

def bytesFaults (d : Bytes) (f : Snapshot → List String) : List String := match decode d with
  | none => ["the bytes are no snapshot of version 1 (length, version, number of entries or padding)"]
  | some s => f s

theorem bytesFaults_nil (d : Bytes) (f : Snapshot → List String) (P : Snapshot → Prop) (h : ∀ s, f s = [] ↔ P s) :
    bytesFaults d f = [] ↔ ∃ s, Is d s ∧ P s := by
  unfold bytesFaults
  split
  · next n =>
    refine ⟨fun h => by simp at h, fun ⟨s, hs, _⟩ => ?_⟩
    rw [(decode_iff d s).mpr hs] at n; contradiction
  · next s n =>
    rw [h s]
    refine ⟨fun p => ⟨s, (decode_iff d s).mp n, p⟩, fun ⟨s', hs, p⟩ => ?_⟩
    have := (decode_iff d s').mpr hs
    rw [n] at this; exact Option.some.inj this ▸ p

/-! ## The stakes that consensus uses, against an account -/

def agreesFaults (r : Reading) (m : Stakes) (s : Snapshot) : List String :=
  must "other vote accounts, stakes or states" (SameVoters r m.voters s)
  ++ must "another sum of all stakes" (m.total = s.total)
  ++ must "another stake or other vote accounts of an identity" (∀ i ∈ m.identities, i.2.2.Nodup
    ∧ i.2.1 = ((s.entries.filter fun e => e.vote ∈ i.2.2).map (·.stake)).sum ∧ ∀ k ∈ i.2.2, ∃ e ∈ s.entries, e.vote = k ∧ e.node = i.1)
  ++ must "an identity is missing, or listed twice" ((m.identities.map (·.1)).Nodup
    ∧ ∀ e ∈ s.entries, e.stake ≠ 0 → ∃ i ∈ m.identities, i.1 = e.node ∧ e.vote ∈ i.2.2)

theorem agreesFaults_nil (r : Reading) (m : Stakes) (s : Snapshot) : agreesFaults r m s = [] ↔ Agrees r m s := by
  simp only [agreesFaults, List.append_eq_nil_iff, must_nil]
  exact ⟨fun ⟨⟨⟨x, y⟩, z⟩, w⟩ => ⟨x, y, z, w⟩, fun ⟨x, y, z, w⟩ => ⟨⟨⟨x, y⟩, z⟩, w⟩⟩

/-- the account says what the engine's own stakes say, and has the same signer indices -/
def ownFaults (r : Reading) (m : Stakes) (s : Snapshot) : List String :=
  agreesFaults r m s ++ must "other signer indices" (Ranked m s)

theorem ownFaults_nil (r : Reading) (m : Stakes) (s : Snapshot) : ownFaults r m s = [] ↔ Agrees r m s ∧ Ranked m s := by
  simp only [ownFaults, List.append_eq_nil_iff, agreesFaults_nil, must_nil]

def note (head : String) (l : List String) : List String := l.map (head ++ ·)
theorem note_nil {h : String} {l : List String} : note h l = [] ↔ l = [] := by simp [note]

/-! ## The published account -/

def nextFaults (r : Reading) (b : Boundary) (s : Snapshot) : List String := match b.memory.lookup (b.epoch + 1) with
  | none => ["a snapshot is published, but the engine has no stakes for the next epoch"]
  | some m => note "the engine's own stakes for the next epoch are not those of the account: " (ownFaults r m s
      ++ must "something that the format omits is lost or made up in the vote accounts" (Whole r b.voters m))

theorem nextFaults_nil (r : Reading) (b : Boundary) (s : Snapshot) :
    nextFaults r b s = [] ↔ ∃ m, b.memory.lookup (b.epoch + 1) = some m ∧ Agrees r m s ∧ Ranked m s ∧ Whole r b.voters m := by
  unfold nextFaults; split
  · next h => simp [h]
  · next m h => simp [h, note_nil, ownFaults_nil, must_nil, and_assoc]

def accountFaults (r : Reading) (p : Past) (b : Boundary) (rate : Nat) (a : Account) : List String :=
  must "the published account does not belong to the epoch stakes owner" (a.owner = .ours)
  ++ must "the published account is executable" (r.flagCounts = true → a.executable = false)
  ++ bytesFaults a.data (fun s => formFaults b.good b.epoch s
      ++ must "the entries are not exactly what the selected vote accounts say" (SameVoters r b.voters s) ++ nextFaults r b s)
  ++ must s!"the published account has {a.lamports} lamports, before it were {balance (p.state.at b.epoch)}, paid {b.paidTo b.epoch}, rent {rentFor p.state.rate a.data.length} and {rentFor rate a.data.length}"
      (a.lamports = if Already p b a.data then balance (p.state.at b.epoch) + b.paidTo b.epoch else funded r p b rate a.data.length)

theorem accountFaults_nil (r : Reading) (p : Past) (b : Boundary) (rate : Nat) (a : Account) :
    accountFaults r p b rate a = [] ↔ Published r p b rate a := by
  simp only [accountFaults, List.append_eq_nil_iff, must_nil]
  rw [bytesFaults_nil _ _ (fun s => WellFormed b.good b.epoch s ∧ SameVoters r b.voters s
      ∧ ∃ m, b.memory.lookup (b.epoch + 1) = some m ∧ Agrees r m s ∧ Ranked m s ∧ Whole r b.voters m)
    (fun s => by simp only [List.append_eq_nil_iff, must_nil, formFaults_nil, nextFaults_nil, and_assoc])]
  exact ⟨fun ⟨⟨⟨x, y⟩, z⟩, w⟩ => ⟨x, y, z, w⟩, fun ⟨x, y, z, w⟩ => ⟨⟨⟨x, y⟩, z⟩, w⟩⟩

def publishedFaults (r : Reading) (p : Past) (b : Boundary) (t : State) : List String := match t.at b.epoch with
  | none => [s!"nothing is published for epoch {b.epoch}"]
  | some a => accountFaults r p b t.rate a

theorem publishedFaults_nil (r : Reading) (p : Past) (b : Boundary) (t : State) :
    publishedFaults r p b t = [] ↔ ∃ a, t.at b.epoch = some a ∧ Published r p b t.rate a := by
  unfold publishedFaults; split
  · next h => simp [h]
  · next a h => simp [h, accountFaults_nil]

/-! ## Rules about all epochs: only the addresses at which something is, or to which something was paid, matter -/

theorem at_none {s : State} {e : Nat} (h : e ∉ s.epochs.map (·.1)) : s.at e = none := by
  unfold State.at
  rw [List.lookup_eq_none_iff]
  intro x hx
  simp only [List.mem_map, not_exists, not_and] at h
  have := h x hx
  simpa using fun q : e = x.1 => this q.symm

theorem paid_zero {b : Boundary} {e : Nat} (h : e ∉ b.paid.map (·.1)) : b.paidTo e = 0 := by
  unfold Boundary.paidTo
  have : b.paid.lookup e = none := by
    rw [List.lookup_eq_none_iff]
    intro x hx
    simp only [List.mem_map, not_exists, not_and] at h
    have := h x hx
    simpa using fun q : e = x.1 => this q.symm
  simp [this]

def places (p : Past) (b : Boundary) (t : State) : List Nat :=
  ((t.epochs.map (·.1)) ++ (p.state.epochs.map (·.1)) ++ b.paid.map (·.1)).eraseDups

theorem outside {p : Past} {b : Boundary} {t : State} {e : Nat} (h : e ∉ places p b t) :
    t.at e = none ∧ p.state.at e = none ∧ b.paidTo e = 0 := by
  simp only [places, List.mem_eraseDups, List.mem_append, not_or] at h
  exact ⟨at_none h.1.1, at_none h.1.2, paid_zero h.2⟩

/-- the rule for one address other than that of the epoch that begins -/
def placeFaults (r : Reading) (p : Past) (b : Boundary) (t : State) (e : Nat) : List String :=
  if Closes r p b e then
    must s!"the expired account of epoch {e} is not closed" (t.at e = if r.paidThenClosed then none else credit none (b.paidTo e))
  else if e = b.epoch then []
  else must s!"the address of epoch {e} is not as it was before, although only {b.epoch} is published" (t.at e = credit (p.state.at e) (b.paidTo e))

theorem placeFaults_nil (r : Reading) (p : Past) (b : Boundary) (t : State) :
    (places p b t).flatMap (placeFaults r p b t) = [] ↔
      (∀ e, Closes r p b e → t.at e = if r.paidThenClosed then none else credit none (b.paidTo e))
      ∧ (∀ e, e ≠ b.epoch → ¬ Closes r p b e → t.at e = credit (p.state.at e) (b.paidTo e)) := by
  simp only [List.flatMap_eq_nil_iff]
  constructor
  · intro h
    have key : ∀ e, placeFaults r p b t e = [] := by
      intro e
      by_cases m : e ∈ places p b t
      · exact h e m
      · obtain ⟨h1, h2, h3⟩ := outside m
        unfold placeFaults
        rw [ite_eq_right (by intro c; have := c.2.2.1; simp [Ours, h2] at this)]
        split
        · rfl
        · rw [must_nil, h1, h2, h3]; rfl
    refine ⟨fun e c => ?_, fun e n c => ?_⟩
    · have := key e; unfold placeFaults at this; rwa [ite_eq_left c, must_nil] at this
    · have := key e; unfold placeFaults at this; rwa [ite_eq_right c, ite_eq_right n, must_nil] at this
  · rintro ⟨h1, h2⟩ e _
    unfold placeFaults
    split
    · next c => rw [must_nil]; exact h1 e c
    · next c => split
                · rfl
                · next n => rw [must_nil]; exact h2 e n c

def moneyText (p : Past) (b : Boundary) (t : State) (burned minted : Nat) : String :=
  s!"the total money went from {p.state.capitalization} to {t.capitalization}, that of all other accounts from {p.state.rest} to {t.rest}; {minted} are minted here, {burned} burned, {b.paidAll} paid to these addresses"

def publishesFaults (r : Reading) (p : Past) (b : Boundary) (t : State) : List String :=
  (if r.replacesPlanted = true ∨ ¬ Ours (p.state.at b.epoch) then publishedFaults r p b t
   else must s!"the account that was at epoch {b.epoch} before is changed" (t.at b.epoch = credit (p.state.at b.epoch) (b.paidTo b.epoch)))
  ++ (places p b t).flatMap (placeFaults r p b t)
  ++ must "accounts of this owner at other addresses changed" (t.elsewhere = p.state.elsewhere)
  ++ must "the account at the owner's address is not as it was" (t.ownerAddress = credit p.state.ownerAddress b.paidOwner)
  ++ must (moneyText p b t (burned r p b) (minted p b t))
      (t.capitalization + p.state.rest + burned r p b = p.state.capitalization + t.rest + minted p b t + b.paidAll)

theorem publishesFaults_nil (r : Reading) (p : Past) (b : Boundary) (t : State) :
    publishesFaults r p b t = [] ↔ Publishes r p b t := by
  simp only [publishesFaults, List.append_eq_nil_iff, must_nil, placeFaults_nil]
  constructor
  · rintro ⟨⟨⟨⟨h1, h2, h3⟩, h4⟩, h5⟩, h6⟩
    refine ⟨fun c => ?_, fun c => ?_, h2, h3, h4, h5, h6⟩
    · rw [ite_eq_left c] at h1; exact (publishedFaults_nil ..).mp h1
    · rw [ite_eq_right c, must_nil] at h1; exact h1
  · rintro ⟨h0, h1, h2, h3, h4, h5, h6⟩
    refine ⟨⟨⟨⟨?_, h2, h3⟩, h4⟩, h5⟩, h6⟩
    split
    · next c => exact (publishedFaults_nil ..).mpr (h0 c)
    · next c => rw [must_nil]; exact h1 c

def untouchedFaults (p : Past) (b : Boundary) (t : State) : List String :=
  ((places p b t).flatMap fun e =>
    must s!"nothing is due, but the address of epoch {e} is not as it was before" (t.at e = credit (p.state.at e) (b.paidTo e)))
  ++ must "accounts of this owner at other addresses changed" (t.elsewhere = p.state.elsewhere)
  ++ must "the account at the owner's address is not as it was" (t.ownerAddress = credit p.state.ownerAddress b.paidOwner)
  ++ must (moneyText p b t 0 0) (t.capitalization + p.state.rest = p.state.capitalization + t.rest + b.paidAll)

theorem untouchedFaults_nil (p : Past) (b : Boundary) (t : State) : untouchedFaults p b t = [] ↔ Untouched p b t := by
  simp only [untouchedFaults, List.append_eq_nil_iff, must_nil, List.flatMap_eq_nil_iff]
  constructor
  · rintro ⟨⟨⟨h1, h2⟩, h3⟩, h4⟩
    refine ⟨fun e => ?_, h2, h3, h4⟩
    by_cases m : e ∈ places p b t
    · exact h1 e m
    · obtain ⟨a, b, c⟩ := outside m; rw [a, b, c]; rfl
  · rintro ⟨h1, h2, h3, h4⟩
    exact ⟨⟨⟨fun e _ => h1 e, h2⟩, h3⟩, h4⟩

/-! ## The first block of an epoch -/

def tidyFaults (c : Recording) (p : Past) (b : Boundary) : List String :=
  must "RECORDING: the epochs do not go up" (p.epoch.all (· < b.epoch) = true)
  ++ must "RECORDING: the chain does not begin with epoch 0" (p.epoch = none → b.epoch = 0)
  ++ must s!"slot {b.slot} is not in epoch {b.epoch}" (c.Has b.epoch b.slot)
  ++ must "RECORDING: a credit is listed twice" (b.paid.map (·.1)).Nodup

theorem tidyFaults_nil (c : Recording) (p : Past) (b : Boundary) : tidyFaults c p b = [] ↔ TidyBoundary c p b := by
  simp only [tidyFaults, List.append_eq_nil_iff, must_nil]
  exact ⟨fun ⟨⟨⟨x, y⟩, z⟩, w⟩ => ⟨x, y, z, w⟩, fun ⟨x, y, z, w⟩ => ⟨⟨⟨x, y⟩, z⟩, w⟩⟩

def capturedFaults (c : Recording) (rewards : Bool) (old new : List (Nat × Stakes)) (now known : Nat) : List String :=
  (new.flatMap fun x => match old.lookup x.1 with
    | some m => must s!"the stakes for epoch {x.1} that were in memory are others now" (x.2 = m)
    | none => must s!"stakes for epoch {x.1} came up that were not in memory before" (c.offset = c.slotsPerEpoch → ¬ x.1 ≤ known))
  ++ old.flatMap fun x => must s!"the stakes for epoch {x.1}, which are still needed, are no longer in memory" (Needed rewards now x.1 → (new.lookup x.1).isSome = true)

theorem capturedFaults_nil (c : Recording) (rewards : Bool) (old new : List (Nat × Stakes)) (now known : Nat) :
    capturedFaults c rewards old new now known = [] ↔ Captured c rewards old new now known := by
  simp only [capturedFaults, List.append_eq_nil_iff, List.flatMap_eq_nil_iff, must_nil]
  constructor
  · rintro ⟨h1, h2⟩
    refine ⟨fun x hx m hm => ?_, h2, fun o x hx le => ?_⟩
    · have := h1 x hx; simpa only [hm, must_nil] using this
    · have := h1 x hx
      cases hm : old.lookup x.1 with
      | some m => rfl
      | none => simp only [hm, must_nil] at this; exact absurd le (this o)
  · rintro ⟨h1, h2, h3⟩
    refine ⟨fun x hx => ?_, h2⟩
    cases hm : old.lookup x.1 with
    | some m => simp only [must_nil]; exact h1 x hx m hm
    | none => simp only [must_nil]; intro o le; have := h3 o x hx le; simp [hm] at this

def switchFaults (r : Reading) (c : Recording) (p : Past) (b : Boundary) (t : State) : List String :=
  must "the feature was not switched on when it should have been, or the other way round"
      (t.feature = if Waits r c p b then .asked else p.state.feature.Switched p.epoch.isNone b.slot)
  ++ must "SIMD-0326 was not switched on when it should have been, or the other way round" (t.alpenglow = p.state.alpenglow.Switched p.epoch.isNone b.slot)
  ++ must "SIMD-0357 was not switched on when it should have been, or the other way round" (t.ticket = p.state.ticket.Switched p.epoch.isNone b.slot)

theorem switchFaults_nil (r : Reading) (c : Recording) (p : Past) (b : Boundary) (t : State) : switchFaults r c p b t = [] ↔ Switches r c p b t := by
  simp only [switchFaults, List.append_eq_nil_iff, must_nil]
  exact ⟨fun ⟨⟨x, y⟩, z⟩ => ⟨x, y, z⟩, fun ⟨x, y, z⟩ => ⟨⟨x, y⟩, z⟩⟩

def withoutFaults (r : Reading) (p : Past) (b : Boundary) (t : State) : List String := match b.without with
  | none => []
  | some w =>
    must s!"all other accounts went from {p.state.rest} to {t.rest}, without the feature from {w.rest} to {w.after}" (apart (t.rest + w.rest) (p.state.rest + w.after) ≤ room p w)
    ++ must s!"since the last boundary the total money rose by {p.up} and fell by {p.down}, without the feature by {w.up} and {w.down}; {feesBurned p w} of block fees have to be burned here" (apart (p.up + w.down + feesBurned p w) (p.down + w.up) ≤ room p w)
    ++ must "a vote account, an identity or a collector gets another amount in this block than without the feature" (SamePay b.moved w.moved (room p w))
    ++ must "a vote account, an identity or a collector got another amount since the last boundary than without the feature" (SamePay p.moved w.movedInside (room p w))
    ++ must "the price of rent is another one than without the feature" (t.rate = w.rate)
    ++ must "other vote accounts or stakes are selected than without the feature"
      ((∀ x ∈ b.voters, ∃ y ∈ w.voters, y.1 = x.key ∧ apart x.stake y.2 ≤ (b.epoch + 1) * room p w) ∧ ∀ y ∈ w.voters, ∃ x ∈ b.voters, x.key = y.1)
    ++ must "more commission is paid to one of these addresses than without the feature"
      ((∀ x ∈ b.paid, x.2 ≤ (w.paid.lookup x.1).getD 0 + room p w) ∧ b.paidOwner ≤ w.paidOwner + room p w
        ∧ b.paidAll ≤ (w.paid.map (·.2)).sum + w.paidOwner + room p w)
    ++ must "other authorized voters for the next epoch than without the feature" (∀ a, w.authorized = some a → ∀ m, b.memory.lookup (b.epoch + 1) = some m → m.authorized = a)
    ++ must "older stakes, which no account has, are no longer in memory" (r.keepsOldInMemory = true → ∀ x ∈ p.memory, x.1 ∈ w.sets → ¬ (0 < x.1 ∧ x.1 - 1 ∈ p.published ∧ Ours (t.at (x.1 - 1))) → (b.memory.lookup x.1).isSome = true)

instance {α : Type} [DecidableEq α] (o : Option α) (q : α → Prop) [DecidablePred q] : Decidable (∀ a, o = some a → q a) := match o with
  | none => isTrue (by simp)
  | some a => if h : q a then isTrue (by simpa using h) else isFalse (by simpa using h)

theorem withoutFaults_nil (r : Reading) (p : Past) (b : Boundary) (t : State) : withoutFaults r p b t = [] ↔ ∀ w, b.without = some w → AsWithout r p b t w := by
  unfold withoutFaults; split
  · next h => simp [h]
  · next w h =>
    simp only [h, Option.some.injEq, forall_eq', List.append_eq_nil_iff, must_nil]
    exact ⟨fun ⟨⟨⟨⟨⟨⟨⟨⟨a, b⟩, c⟩, d⟩, e⟩, f⟩, g⟩, h⟩, i⟩ => ⟨a, b, c, d, e, f, g, h, i⟩, fun ⟨a, b, c, d, e, f, g, h, i⟩ => ⟨⟨⟨⟨⟨⟨⟨⟨a, b⟩, c⟩, d⟩, e⟩, f⟩, g⟩, h⟩, i⟩⟩

def boundaryFaults (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Option State → List String
  | none => tidyFaults c p b ++ must "the engine stopped, and the feature is not even on" (On r c p b)
      ++ must "the engine stopped, although everything that the feature needs is there" (¬ Ready r c p b)
  | some t => tidyFaults c p b ++ must "RECORDING: an address is listed twice" (Tidy t)
      ++ must "the feature is on without what it needs, and the chain went on" (On r c p b → Ready r c p b)
      ++ switchFaults r c p b t
      ++ (if p.epoch.isSome = true then capturedFaults c t.rewards p.memory b.memory b.epoch (if b.forced then b.epoch - 1 else b.epoch) else [])
      ++ must "one of these addresses is reserved" (b.reserved = false)
      ++ must "a commission is paid to an account of this owner" (NoneToOurs p b t)
      ++ withoutFaults r p b t
      ++ (if Due r c p b then publishesFaults r p b t else untouchedFaults p b t)

theorem boundaryFaults_nil (r : Reading) (c : Recording) (p : Past) (b : Boundary) (after : Option State) :
    boundaryFaults r c p b after = [] ↔ BoundaryOk r c p b after := by
  cases after with
  | none =>
    simp only [boundaryFaults, BoundaryOk, List.append_eq_nil_iff, must_nil, tidyFaults_nil, and_assoc]
  | some t =>
    simp only [boundaryFaults, BoundaryOk, List.append_eq_nil_iff, must_nil, tidyFaults_nil, switchFaults_nil, withoutFaults_nil, and_assoc]
    refine and_congr_right fun _ => and_congr_right fun _ => and_congr_right fun _ => and_congr_right fun _ => and_congr ?_ (and_congr_right fun _ => and_congr_right fun _ => and_congr_right fun _ => ?_)
    · split
      · next h => simp [h, capturedFaults_nil]
      · next h => simp [h]
    · by_cases d : Due r c p b
      · simp [d, publishesFaults_nil]
      · simp [d, untouchedFaults_nil]

/-! ## Between the boundaries -/

def heldFaults (s t : State) (e : Nat) : List String :=
  must s!"the address of epoch {e} changed in the middle of an epoch, and not only by getting money" (Held (s.at e) (t.at e))

def withinFaults (s t : State) (i : Inside) : List String :=
  ((s.epochs.map (·.1)) ++ t.epochs.map (·.1)).eraseDups.flatMap (heldFaults s t)
  ++ must "the account at the owner's address changed in the middle of an epoch, and not only by getting money" (Held s.ownerAddress t.ownerAddress)
  ++ must "accounts of this owner at other addresses changed in the middle of an epoch" (∀ x ∈ s.elsewhere, ∃ y ∈ t.elsewhere, y.1 = x.1 ∧ Richer x.2 y.2)
  ++ must s!"in the middle of an epoch the total money went from {s.capitalization} to {t.capitalization}, all accounts together from {s.total} to {t.total}"
      (t.capitalization + s.total = s.capitalization + t.total)
  ++ must s!"in the middle of an epoch these accounts went from {s.own} to {t.own} lamports, and all others lost only {i.fell}" (t.own ≤ s.own + i.fell)
  ++ must "block fees are paid to an account of this owner" (∀ x ∈ i.fees, ¬ Ours (t.at x.1))
  ++ must "the price of rent changed in the middle of an epoch" (t.rate = s.rate)
  ++ must "a feature was switched on or off in the middle of an epoch" (s.feature.Between t.feature ∧ s.alpenglow.Between t.alpenglow ∧ s.ticket.Between t.ticket)

theorem withinFaults_nil (s t : State) (i : Inside) : withinFaults s t i = [] ↔ Within s t i := by
  simp only [withinFaults, heldFaults, List.append_eq_nil_iff, must_nil, List.flatMap_eq_nil_iff, List.mem_eraseDups, List.mem_append]
  constructor
  · rintro ⟨⟨⟨⟨⟨⟨⟨h1, h2⟩, h3⟩, h4⟩, h5⟩, h8⟩, h6⟩, h7⟩
    refine ⟨fun e => ?_, h2, h3, h4, h5, h8, h6, h7⟩
    by_cases m : e ∈ s.epochs.map (·.1) ∨ e ∈ t.epochs.map (·.1)
    · exact h1 e m
    · rw [not_or] at m; rw [at_none m.1, at_none m.2]; rfl
  · rintro ⟨h1, h2, h3, h4, h5, h8, h6, h7⟩
    exact ⟨⟨⟨⟨⟨⟨⟨fun e _ => h1 e, h2⟩, h3⟩, h4⟩, h5⟩, h8⟩, h6⟩, h7⟩

/-! ## Loading -/

def retained (p : Past) (now : Nat) : List Nat := p.published.filter (Retained p now ·)

theorem mem_retained {p : Past} {now S : Nat} : S ∈ retained p now ↔ Retained p now S := by
  simp only [retained, List.mem_filter, decide_eq_true_eq]
  exact ⟨fun h => h.2, fun h => ⟨h.1, h⟩⟩

/-- what is wrong with the account of a retained epoch -/
def keptWrongs (r : Reading) (p : Past) (l : Load) (S : Nat) : List String :=
  if Ours (p.state.at S) then match p.state.at S with
    | none => []
    | some a =>
      note s!"the account of epoch {S}: " (bytesFaults a.data (formFaults l.good S))
      ++ (match l.manifest.lookup (S + 1) with
          | none => []
          | some m => note s!"the account of epoch {S} and the manifest disagree: " (bytesFaults a.data (agreesFaults r m)))
      ++ found s!"the account of epoch {S} is executable" (r.flagCounts = true ∧ a.executable = true)
      ++ found s!"the account of epoch {S} has too little money" (r.refusesPoor = true ∧ a.lamports < rentFor p.state.rate a.data.length)
  else found s!"the account of epoch {S}, which was published, is missing"
      (r.missingNeverAllowed = true ∨ (l.manifest.lookup (S + 1)).isSome = true)

/-- stakes that the chain had and the file lacks -/
def lostWrongs (r : Reading) (p : Past) (l : Load) (now e : Nat) : List String :=
  if (l.manifest.lookup e).isNone = true then
    if HasAccount p now e then found s!"the manifest lacks the stakes for epoch {e}" ((if Needed p.state.rewards now e then r.refusesWithoutStakes else r.refusesWithoutOldStakes) = true)
    else found s!"the stakes for epoch {e} are neither in the manifest nor in an account" (Needed p.state.rewards now e ∨ r.refusesOldNowhere = true)
  else []

def wrongs (r : Reading) (c : Recording) (p : Past) (l : Load) (now : Nat) : List String :=
  found "the schedule offset is not one epoch" (c.offset ≠ c.slotsPerEpoch)
  ++ found "SIMD-0326 or SIMD-0357 is not on" (r.featuresNeeded = true ∧ ¬ (p.state.alpenglow.OnAt true l.slot ∧ p.state.ticket.OnAt true l.slot))
  ++ (retained p now).flatMap (keptWrongs r p l)
  ++ ((p.state.epochs.map (·.1)).flatMap fun e =>
      found s!"an account of epoch {e}, which should not be there" (Ours (p.state.at e) ∧ ¬ Retained p now e ∧ refusesExtra r p now e = true))
  ++ (l.had.map (·.1)).flatMap (lostWrongs r p l now)
  ++ ([now, now + 1].flatMap fun e =>
      found s!"the stakes for epoch {e} are nowhere" (r.refusesAfterGap = true ∧ e ∉ l.had.map (·.1) ∧ (l.manifest.lookup e).isNone = true
        ∧ ¬ HasAccount p now e))
  ++ (l.manifest.flatMap fun x =>
      found s!"the manifest has other authorized voters for epoch {x.1}"
        (r.refusesOtherVoters = true ∧ (l.had.lookup x.1).any (·.authorized ≠ x.2.authorized) = true))

theorem ours_iff {a : Option Account} : Ours a ↔ ∃ x, a = some x ∧ x.owner = .ours := by
  cases a <;> simp [Ours]

theorem wrongs_nil (r : Reading) (c : Recording) (p : Past) (l : Load) (now : Nat) :
    wrongs r c p l now = [] ↔ ¬ Wrong r c p l now := by
  simp only [wrongs, List.append_eq_nil_iff, found_nil, List.flatMap_eq_nil_iff, mem_retained]
  constructor
  · rintro ⟨⟨⟨⟨⟨⟨h1, h2⟩, h3⟩, h4⟩, h5⟩, h6⟩, h7⟩ w
    have kept : ∀ S a, Retained p now S → p.state.at S = some a → a.owner = .ours → keptWrongs r p l S =
        note s!"the account of epoch {S}: " (bytesFaults a.data (formFaults l.good S))
        ++ (match l.manifest.lookup (S + 1) with
            | none => []
            | some m => note s!"the account of epoch {S} and the manifest disagree: " (bytesFaults a.data (agreesFaults r m)))
        ++ found s!"the account of epoch {S} is executable" (r.flagCounts = true ∧ a.executable = true)
        ++ found s!"the account of epoch {S} has too little money" (r.refusesPoor = true ∧ a.lamports < rentFor p.state.rate a.data.length) := by
      intro S a _ ha ho
      unfold keptWrongs
      rw [ite_eq_left (ours_iff.mpr ⟨a, ha, ho⟩)]; simp only [ha]
    cases w with
    | offset h => exact h1 h
    | features a b => exact h2 ⟨a, b⟩
    | missing S ret no why =>
      have := h3 S ret; unfold keptWrongs at this; rw [ite_eq_right no, found_nil] at this; exact this why
    | malformed S a ret ha ho no =>
      have := h3 S ret; rw [kept S a ret ha ho] at this
      simp only [List.append_eq_nil_iff, note_nil] at this
      exact no ((bytesFaults_nil _ _ _ (formFaults_nil l.good S)).mp this.1.1.1)
    | disagrees S a m ret ha ho hm no =>
      have := h3 S ret; rw [kept S a ret ha ho] at this
      simp only [List.append_eq_nil_iff, hm, note_nil] at this
      exact no ((bytesFaults_nil _ _ _ (agreesFaults_nil r m)).mp this.1.1.2)
    | flag S a f ret ha ho x =>
      have := h3 S ret; rw [kept S a ret ha ho] at this
      simp only [List.append_eq_nil_iff, found_nil] at this
      exact this.1.2 ⟨f, x⟩
    | poor S a f ret ha ho x =>
      have := h3 S ret; rw [kept S a ret ha ho] at this
      simp only [List.append_eq_nil_iff, found_nil] at this
      exact this.2 ⟨f, x⟩
    | extra e o nr f =>
      by_cases m : e ∈ p.state.epochs.map (·.1)
      · exact h4 e m ⟨o, nr, f⟩
      · rw [at_none m] at o; simp [Ours] at o
    | lost e m n a f => have := h5 e m; unfold lostWrongs at this; rw [ite_eq_left n, ite_eq_left a, found_nil] at this; exact this f
    | nowhere e m n a f => have := h5 e m; unfold lostWrongs at this; rw [ite_eq_left n, ite_eq_right a, found_nil] at this; exact this f
    | gap e f w m n no => exact h6 e (by simpa using w) ⟨f, m, n, no⟩
    | others x f m n => exact h7 x m ⟨f, n⟩
  · intro no
    refine ⟨⟨⟨⟨⟨⟨fun h => no (.offset h), fun h => no (.features h.1 h.2)⟩, ?_⟩, ?_⟩, ?_⟩, ?_⟩, ?_⟩
    · intro S ret
      unfold keptWrongs
      split
      · next o =>
        obtain ⟨a, ha, ho⟩ := ours_iff.mp o
        simp only [ha, List.append_eq_nil_iff, note_nil, found_nil]
        refine ⟨⟨⟨?_, ?_⟩, fun h => no (.flag S a h.1 ret ha ho h.2)⟩, fun h => no (.poor S a h.1 ret ha ho h.2)⟩
        · rw [bytesFaults_nil _ _ _ (formFaults_nil l.good S)]
          exact Decidable.byContradiction (dec := Classical.propDecidable _) fun x => no (.malformed S a ret ha ho x)
        · split
          · rfl
          · next m hm =>
            rw [note_nil, bytesFaults_nil _ _ _ (agreesFaults_nil r m)]
            exact Decidable.byContradiction (dec := Classical.propDecidable _) fun x => no (.disagrees S a m ret ha ho hm x)
      · next o => rw [found_nil]; exact fun h => no (.missing S ret o h)
    · exact fun e _ h => no (.extra e h.1 h.2.1 h.2.2)
    · intro e m; unfold lostWrongs; split
      · next n => split
                  · next a => rw [found_nil]; exact fun f => no (.lost e m n a f)
                  · next a => rw [found_nil]; exact fun f => no (.nowhere e m n a f)
      · rfl
    · exact fun e w h => no (.gap e h.1 (by simpa using w) h.2.1 h.2.2.1 h.2.2.2)
    · exact fun x m h => no (.others x h.1 m h.2)

def silent (r : Reading) (p : Past) (l : Load) (now : Nat) : Bool :=
  !r.missingNeverAllowed && (retained p now).any fun S => decide (¬ Ours (p.state.at S)) && (l.manifest.lookup (S + 1)).isNone

theorem silent_iff (r : Reading) (p : Past) (l : Load) (now : Nat) : silent r p l now = true ↔ NoVerdict r p l now := by
  simp only [silent, NoVerdict, Bool.and_eq_true, List.any_eq_true, decide_eq_true_eq, mem_retained, Bool.not_eq_true']

instance (r : Reading) (a b : Stakes) : Decidable (SameStakes r a b) :=
  decidable_of_iff (a.total = b.total ∧ a.identities = b.identities ∧ a.authorized = b.authorized ∧ (r.keepsEveryField = true → a.more = b.more) ∧ a.voters.length = b.voters.length
      ∧ ∀ x ∈ a.voters.zip b.voters, x.1.key = x.2.key ∧ x.1.stake = x.2.stake ∧ Kept r x.1.account x.2.account)
    ⟨fun ⟨x, y, z, w, u, v⟩ => ⟨x, y, z, w, u, v⟩, fun ⟨x, y, z, w, u, v⟩ => ⟨x, y, z, w, u, v⟩⟩

def sourceFaults (r : Reading) (p : Past) (l : Load) (now : Nat) (y : Nat × Stakes) : List String := match l.manifest.lookup y.1 with
  | some m => must s!"after loading, the stakes for epoch {y.1} are not those of the file" (SameStakes r m y.2)
  | none => must s!"after loading, there are stakes for epoch {y.1}, which neither the file nor an account has" (HasAccount p now y.1)
      ++ must s!"after loading, something in the stakes for epoch {y.1} is made up" (Honest r (l.had.lookup y.1) y.2)

def rankFaults (r : Reading) (l : Load) (y : Nat × Stakes) : List String := match l.had.lookup y.1 with
  | some h => must s!"after loading, the signer indices for epoch {y.1} are others" (SameStakes r h y.2 → y.2.ranks = h.ranks)
  | none => []

def preservedFaults (r : Reading) (p : Past) (l : Load) (now : Nat) (x : Loaded) : List String :=
  must "after loading, the accounts are not those that were saved" (x.state = p.state)
  ++ (l.manifest.flatMap fun m => must s!"after loading, the stakes for epoch {m.1} are not there, although the file has them"
      (Needed p.state.rewards now m.1 ∨ r.keepsOld = true → (x.stakes.lookup m.1).isSome = true))
  ++ x.stakes.flatMap (sourceFaults r p l now) ++ x.stakes.flatMap (rankFaults r l)

theorem preservedFaults_nil (r : Reading) (p : Past) (l : Load) (now : Nat) (x : Loaded) :
    preservedFaults r p l now x = [] ↔ Preserved r p l now x := by
  simp only [preservedFaults, List.append_eq_nil_iff, must_nil, List.flatMap_eq_nil_iff]
  have h3 : ∀ y : Nat × Stakes, sourceFaults r p l now y = [] ↔ match l.manifest.lookup y.1 with
      | some m => SameStakes r m y.2
      | none => HasAccount p now y.1 ∧ Honest r (l.had.lookup y.1) y.2 := by
    intro y; unfold sourceFaults; split <;> simp only [List.append_eq_nil_iff, must_nil]
  have h4 : ∀ y : Nat × Stakes, rankFaults r l y = [] ↔ ∀ h, l.had.lookup y.1 = some h → SameStakes r h y.2 → y.2.ranks = h.ranks := by
    intro y; unfold rankFaults; split
    · next h e => simp only [must_nil, e, Option.some.injEq, forall_eq']
    · next e => simp [e]
  simp only [h3, h4]
  exact ⟨fun ⟨⟨⟨a, b⟩, c⟩, d⟩ => ⟨a, b, c, d⟩, fun ⟨a, b, c, d⟩ => ⟨⟨⟨a, b⟩, c⟩, d⟩⟩

def rebuiltFaults (r : Reading) (p : Past) (l : Load) (now : Nat) (x : Loaded) : List String :=
  (retained p now).flatMap fun S => match p.state.at S with
    | none => []
    | some a => if a.owner = .ours then (match x.stakes.lookup (S + 1) with
        | some m => note s!"after loading, the stakes for epoch {S + 1} are not those of the account: " (bytesFaults a.data (ownFaults r m))
        | none => must s!"after loading, the stakes for epoch {S + 1} are not there, although an account has them"
            (¬ (Needed p.state.rewards now (S + 1) ∨ (l.had.lookup (S + 1)).isSome = true ∨ r.rebuildsAll = true))) else []

theorem rebuiltFaults_nil (r : Reading) (p : Past) (l : Load) (now : Nat) (x : Loaded) :
    rebuiltFaults r p l now x = [] ↔ Rebuilt r p l now x := by
  simp only [rebuiltFaults, List.flatMap_eq_nil_iff, mem_retained]
  constructor
  · intro h2
    refine ⟨fun S a m ret ha ho hm => ?_, fun S ret o le => ?_⟩
    · have := h2 S ret
      simp only [ha, ite_eq_left ho, hm, note_nil] at this
      exact (bytesFaults_nil _ _ _ (ownFaults_nil r m)).mp this
    · obtain ⟨a, ha, ho⟩ := ours_iff.mp o
      have := h2 S ret
      simp only [ha, ite_eq_left ho] at this
      split at this
      · next h => simp [h]
      · rw [must_nil] at this; exact absurd le this
  · rintro ⟨h2, h3⟩ S ret
    split
    · rfl
    · next a ha =>
      split
      · next ho =>
        split
        · next m hm => rw [note_nil, bytesFaults_nil _ _ _ (ownFaults_nil r m)]; exact h2 S a m ret ha ho hm
        · next hm => rw [must_nil]; intro le; have := h3 S ret (ours_iff.mpr ⟨a, ha, ho⟩) le; simp [hm] at this
      · rfl

instance (r : Reading) (l : Load) : Decidable (OldPath r l) := by unfold OldPath; split <;> infer_instance

def savedFaults (r : Reading) (c : Recording) (p : Past) (l : Load) (now : Nat) : List String :=
  must s!"slot {l.slot} is not in epoch {now}" (c.Has now l.slot)
  ++ note "before saving: " (capturedFaults c p.state.rewards p.memory l.had now (now + 1))
  ++ must "before saving: older stakes, which no account has, are no longer in memory" (r.keepsOldInMemory = true → ∀ x ∈ p.memory, ¬ HasAccount p now x.1 → (l.had.lookup x.1).isSome = true)
  ++ l.left.flatMap fun e => must s!"the engine did not write the stakes for epoch {e} into the file" (r.mayRetire = true ∧ HasAccount p now e)

theorem savedFaults_nil (r : Reading) (c : Recording) (p : Past) (l : Load) (now : Nat) : savedFaults r c p l now = [] ↔ Saved r c p l now := by
  simp only [savedFaults, List.append_eq_nil_iff, must_nil, note_nil, capturedFaults_nil, List.flatMap_eq_nil_iff]
  exact ⟨fun ⟨⟨⟨x, y⟩, w⟩, z⟩ => ⟨x, y, w, z⟩, fun ⟨x, y, w, z⟩ => ⟨⟨⟨x, y⟩, w⟩, z⟩⟩

def loadFaults (r : Reading) (c : Recording) (p : Past) (l : Load) (now : Nat) (after : Option Loaded) : List String :=
  if l.partly = true ∧ r.partialCounts = false then [] else savedFaults r c p l now ++ match after with
  | none => if OnInFile p l then must "the snapshot was refused without a reason that this reading of the text gives"
          (l.partly = true ∨ wrongs r c p l now ≠ [] ∨ silent r p l now = true)
      else must "a snapshot without the feature was refused that could be loaded before" (OldPath r l)
  | some x => preservedFaults r p l now x
      ++ if OnInFile p l then note "the snapshot was taken, although: " (wrongs r c p l now) ++ rebuiltFaults r p l now x else []

theorem loadFaults_nil (r : Reading) (c : Recording) (p : Past) (l : Load) (now : Nat) (after : Option Loaded) :
    loadFaults r c p l now after = [] ↔ LoadOk r c p l now after := by
  unfold loadFaults LoadOk
  split
  · next h => simp [h]
  · next h =>
    rw [or_iff_right h, List.append_eq_nil_iff, savedFaults_nil]
    refine and_congr_right fun _ => ?_
    cases after with
    | none =>
      have nn : ¬¬ Wrong r c p l now ↔ Wrong r c p l now := Classical.not_not
      by_cases o : OnInFile p l
      · simp only [o, ite_true, must_nil, silent_iff, ne_eq, wrongs_nil, nn, true_implies, not_true_eq_false, false_implies, and_true]
      · simp only [o, ite_false, must_nil, false_implies, not_false_eq_true, true_implies, true_and]
    | some x =>
      by_cases o : OnInFile p l
      · simp only [o, ite_true, List.append_eq_nil_iff, preservedFaults_nil, note_nil, wrongs_nil, rebuiltFaults_nil, true_implies]
      · simp only [o, ite_false, List.append_nil, preservedFaults_nil, false_implies, and_true]

/-! ## The whole recording -/

def stepFaults (r : Reading) (c : Recording) (p : Past) : Step → List String
  | .boundary b after => boundaryFaults r c p b after
  | .within _ none => ["the engine stopped in the middle of an epoch"]
  | .within i (some t) => must "RECORDING: no genesis block" (p.epoch.isSome = true)
      ++ must "RECORDING: an address is listed twice" (Tidy t) ++ withinFaults p.state t i
  | .transfer to lamports went => must "RECORDING: no genesis block" (p.epoch.isSome = true)
      ++ must "a transfer to one of these addresses failed" (Arrives p.state to lamports went)
  | .byHand t _ => must "RECORDING: no genesis block" (p.epoch.isSome = true) ++ must "RECORDING: an address is listed twice" (Tidy t)
  | .reduced t => match p.epoch with
    | none => ["RECORDING: no genesis block"]
    | some now => must "RECORDING: an address is listed twice" (Tidy t) ++ (if r.reducedKeeps = true then p.published.flatMap fun S =>
        must s!"the account of epoch {S} did not survive the reduction" (Retained p now S → t.at S = p.state.at S) else [])
  | .load l after => match p.epoch with
    | none => ["RECORDING: no genesis block"]
    | some now => loadFaults r c p l now after
  | .unsaved slot => [s!"the engine could not save the block in slot {slot}, so nothing was loaded and nothing is known about its loader"]

theorem stepFaults_nil (r : Reading) (c : Recording) (p : Past) (s : Step) : stepFaults r c p s = [] ↔ StepOk r c p s := by
  cases s with
  | boundary b after => exact boundaryFaults_nil ..
  | within fell after => cases after with
    | none => simp [stepFaults, StepOk]
    | some t => simp [stepFaults, StepOk, must_nil, withinFaults_nil]
  | transfer to l w => simp [stepFaults, StepOk, must_nil]
  | byHand t l => simp [stepFaults, StepOk, must_nil]
  | reduced t =>
    simp only [stepFaults, StepOk]
    cases h : p.epoch with
    | none => simp
    | some now =>
      simp only [List.append_eq_nil_iff, must_nil, Option.some.injEq, exists_eq_left']
      refine and_congr_right fun _ => ?_
      split
      · next k => simp only [List.flatMap_eq_nil_iff, must_nil, k, true_implies]
      · next k => simp [k]
  | load l after =>
    simp only [stepFaults, StepOk]
    cases h : p.epoch with
    | none => simp
    | some now => simp [loadFaults_nil]
  | unsaved slot => simp [stepFaults, StepOk]

def faultsFrom (r : Reading) (c : Recording) : Past → Nat → List Step → List (Nat × String)
  | _, _, [] => []
  | p, i, s :: rest => (stepFaults r c p s).map (fun f => (i, f)) ++ match p.next r c s with
    | some q => faultsFrom r c q (i + 1) rest
    | none => if rest.isEmpty then [] else [(i + 1, "RECORDING: something follows after the engine stopped")]

theorem faultsFrom_nil (r : Reading) (c : Recording) (p : Past) (i : Nat) (l : List Step) :
    faultsFrom r c p i l = [] ↔ FollowsFrom r c p l := by
  induction l generalizing p i with
  | nil => simp [faultsFrom, FollowsFrom]
  | cons s rest ih =>
    simp only [faultsFrom, FollowsFrom, List.append_eq_nil_iff, List.map_eq_nil_iff, stepFaults_nil]
    refine and_congr_right fun _ => ?_
    cases p.next r c s with
    | some q => exact ih q (i + 1)
    | none => cases rest <;> simp

/-- everything that is wrong with a recording, with the number of the step -/
def faults (r : Reading) (c : Recording) : List (Nat × String) :=
  (must "RECORDING: an address is listed twice at the start" (Tidy c.start)
    ++ must "RECORDING: it ends before the test program came to its end" (c.finished = true)).map (fun f => (0, f)) ++ faultsFrom r c c.past 1 c.steps

/-- **The judge** -/
def judge (r : Reading) (c : Recording) : Bool := (faults r c).isEmpty

/-- **The judge says yes exactly if the recorded chain follows the rules**, for every recording and every reading. -/
theorem judge_iff (r : Reading) (c : Recording) : judge r c = true ↔ Follows r c := by
  simp only [judge, List.isEmpty_iff, faults, List.append_eq_nil_iff, List.map_eq_nil_iff, must_nil, faultsFrom_nil, Follows, and_assoc]

end EpochStakes
