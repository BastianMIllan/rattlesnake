-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/-
  What the rules mean for every chain of any length. These are theorems about the rules of `Rule.lean`: whoever follows
  them has these properties. They say nothing about a program that has not been recorded.
-/
import Judge
namespace EpochStakes

/-- what the chain did so far, after these steps -/
def Past.after (r : Reading) (c : Recording) (p : Past) : List Step → Option Past
  | [] => some p
  | s :: l => (p.next r c s).bind fun q => q.after r c l

/-- An ordinary step: nothing was changed by hand or cut away, the chain was not set forward by hand, and a snapshot is
    loaded with all its accounts. -/
def Step.Engine : Step → Prop
  | .byHand .. => False
  | .reduced _ => False
  | .boundary b _ => b.forced = false
  | .load l _ => l.partly = false
  | _ => True

/-- a snapshot that was taken has the accounts that were saved -/
theorem taken {r : Reading} {c : Recording} {p : Past} {l : Load} {x : Loaded} (ok : StepOk r c p (.load l (some x)))
    (n : (Step.load l (some x)).Engine) :
    ∃ now, p.epoch = some now ∧ Preserved r p l now x ∧ (OnInFile p l → ¬ Wrong r c p l now ∧ Rebuilt r p l now x) := by
  obtain ⟨now, hn, k⟩ := ok
  rcases k with ⟨y, _⟩ | ⟨_, k⟩
  · have : l.partly = false := n
    rw [this] at y; contradiction
  · exact ⟨now, hn, k.1, k.2⟩

/-- what is at an address in the middle of an epoch, seen from its end -/
theorem held_back {a b : Option Account} (h : Held a b) (o : Ours b) : ∃ x y, a = some x ∧ b = some y ∧ x.owner = .ours ∧ Richer x y := by
  obtain ⟨y, rfl, hy⟩ := ours_iff.mp o
  cases a with
  | none => simp only [Held, Option.all_some, decide_eq_true_eq, Plain, hy] at h; exact absurd h.1 (by decide)
  | some x =>
    simp only [Held] at h
    split at h
    · exact absurd o h
    · obtain ⟨z, hz, ri⟩ := h
      cases hz
      exact ⟨x, y, rfl, rfl, ri.1.symm.trans hy, ri⟩

theorem held_on {a : Account} {b : Option Account} (h : Held (some a) b) (o : a.owner = .ours) : ∃ y, b = some y ∧ Richer a y := by
  simp only [Held, o] at h; simpa using h

/-- What holds at the beginning and is kept by every step of an engine that follows the rules holds after all of them. -/
theorem kept {r : Reading} {c : Recording} {I : Past → Prop}
    (step : ∀ p s q, I p → StepOk r c p s → s.Engine → p.next r c s = some q → I q)
    {l l' : List Step} {p q : Past} (i : I p) (f : FollowsFrom r c p (l ++ l')) (n : ∀ s ∈ l, s.Engine)
    (h : p.after r c l = some q) : I q := by
  induction l generalizing p with
  | nil => simp only [Past.after, Option.some.injEq] at h; exact h ▸ i
  | cons s l ih =>
    simp only [Past.after] at h
    obtain ⟨m, hm, h⟩ := Option.bind_eq_some_iff.mp h
    simp only [List.cons_append, FollowsFrom, hm] at f
    exact ih (step p s m i f.1 (n s (by simp)) hm) f.2 (fun x hx => n x (by simp [hx])) h

theorem credit_ours {a : Option Account} {n : Nat} : Ours (credit a n) ↔ Ours a := by
  unfold credit; split
  · rfl
  · cases a <;> simp [Ours]

theorem not_ours_none : ¬ Ours none := by simp [Ours]

/-! ## At most eight accounts -/

/-- every account of this owner was published, and is in the window `max(A, E - 7) ≤ e ≤ E` -/
structure InWindow (p : Past) : Prop where
  order : ∀ f, p.first = some f → ∃ now, p.epoch = some now ∧ f ≤ now
  window : ∀ e, Ours (p.state.at e) →
    e ∈ p.published ∧ ∃ f now, p.first = some f ∧ p.epoch = some now ∧ max f (now - 7) ≤ e ∧ e ≤ now

theorem inWindow_step {r : Reading} {c : Recording} (p : Past) (s : Step) (q : Past) (i : InWindow p) (ok : StepOk r c p s)
    (n : s.Engine) (h : p.next r c s = some q) : InWindow q := by
  cases s with
  | byHand => exact n.elim
  | reduced => exact n.elim
  | unsaved => exact ok.elim
  | transfer => simp only [Past.next, Option.some.injEq] at h; exact h ▸ i
  | within fell after => cases after with
    | none => simp [Past.next] at h
    | some t =>
      simp only [Past.next, Option.some.injEq] at h; subst h
      obtain ⟨_, t', ht, _, w⟩ := ok
      cases ht
      refine ⟨i.order, fun e o => i.window e ?_⟩
      obtain ⟨x, _, hx, _, ox, _⟩ := held_back (w.epochs e) o
      exact ours_iff.mpr ⟨x, hx, ox⟩
  | load l after => cases after with
    | none => simp only [Past.next, Option.some.injEq] at h; exact h ▸ i
    | some x =>
      simp only [Past.next, Option.some.injEq] at h; subst h
      obtain ⟨_, _, k, _⟩ := taken ok n
      have : x.state = p.state := k.state
      simp only [this]; exact ⟨i.order, i.window⟩
  | boundary b after => cases after with
    | none => simp [Past.next] at h
    | some t =>
      obtain ⟨tidy, _, _, _, _, _, _, _, pub, unt⟩ := ok
      simp only [Past.next] at h
      have up : ∀ now, p.epoch = some now → now < b.epoch := fun now hn => by have := tidy.later; simpa [hn] using this
      split at h
      · next d =>
        have P := pub d
        simp only [Option.some.injEq] at h; subst h
        have le : p.first.getD b.epoch ≤ b.epoch := by
          cases hf : p.first with
          | none => simp
          | some f => obtain ⟨now, hn, hle⟩ := i.order f hf; have := up now hn; simp; omega
        refine ⟨fun f hf => ⟨b.epoch, rfl, by simp only [Option.some.injEq] at hf; omega⟩, fun e o => ?_⟩
        by_cases eq : e = b.epoch
        · subst eq; exact ⟨by simp, _, _, rfl, rfl, by omega, Nat.le_refl _⟩
        · by_cases cl : Closes r p b e
          · have := P.closed e cl
            simp only [this] at o
            split at o
            · exact absurd o not_ours_none
            · exact absurd (credit_ours.mp o) not_ours_none
          · have := P.others e eq cl
            simp only [this, credit_ours] at o
            obtain ⟨mem, f, now, hf, hn, lo, hi⟩ := i.window e o
            have : ¬ e < lowest p b := fun lt => cl ⟨eq, lt, o, Or.inl mem⟩
            have hlt := up now hn
            refine ⟨by simp [mem], _, _, rfl, rfl, ?_, by omega⟩
            simp only [lowest] at this; omega
      · next d =>
        have U := unt d
        simp only [Option.some.injEq] at h; subst h
        refine ⟨fun f hf => ?_, fun e o => ?_⟩
        · obtain ⟨now, hn, hle⟩ := i.order f hf; have := up now hn; exact ⟨b.epoch, rfl, by omega⟩
        · simp only [U.all e, credit_ours] at o
          obtain ⟨_, f, now, hf, hn, _⟩ := i.window e o
          exact absurd ⟨Or.inl (by simp [hf]), Or.inl (by simp [hn])⟩ d

/-- **At most eight accounts are ever kept.** Take any chain that follows the rules, of any length, whose genesis file has
    no account of this owner. Then after every step, each such account is one that was published, for an epoch of the
    window of the last eight, and there are at most eight of them. -/
theorem at_most_eight {r : Reading} {c : Recording} (f : Follows r c) (clean : ∀ e, ¬ Ours (c.start.at e))
    {l l' : List Step} (hl : c.steps = l ++ l') (n : ∀ s ∈ l, s.Engine) {p : Past} (h : c.past.after r c l = some p) :
    (∀ e, Ours (p.state.at e) → e ∈ p.published ∧ ∃ now, p.epoch = some now ∧ now - 7 ≤ e ∧ e ≤ now)
    ∧ ∀ es : List Nat, es.Nodup → (∀ e ∈ es, Ours (p.state.at e)) → es.length ≤ 8 := by
  have start : InWindow c.past := ⟨fun f hf => by simp [Recording.past] at hf, fun e o => absurd o (clean e)⟩
  have f := f.2.2; rw [hl] at f
  have i := kept inWindow_step start f n h
  have w : ∀ e, Ours (p.state.at e) → e ∈ p.published ∧ ∃ now, p.epoch = some now ∧ now - 7 ≤ e ∧ e ≤ now := fun e o => by
    obtain ⟨m, f, now, _, hn, lo, hi⟩ := i.window e o
    exact ⟨m, now, hn, by omega, hi⟩
  refine ⟨w, fun es nd all => ?_⟩
  cases es with
  | nil => simp
  | cons e es =>
    obtain ⟨_, now, hn, _⟩ := w e (all e (by simp))
    have : (e :: es) ⊆ List.range' (now - 7) 8 := fun x hx => by
      obtain ⟨_, now', hn', lo, hi⟩ := w x (all x hx)
      rw [hn] at hn'; cases hn'
      simp only [List.mem_range'_1]; omega
    simpa using nd.length_le_of_subset this

/-! ## A published snapshot stays what it is -/

/-- the account of `e` is still `a`, perhaps with more money, or the window went past it -/
def Still (a : Account) (e : Nat) (p : Past) : Prop :=
  InWindow p ∧ ((∃ b, p.state.at e = some b ∧ Richer a b) ∨ ∃ now, p.epoch = some now ∧ e + 7 < now)

theorem richer_trans {a b c : Account} (h : Richer a b) (h' : Richer b c) : Richer a c :=
  ⟨h'.1.trans h.1, h'.2.1.trans h.2.1, h'.2.2.1.trans h.2.2.1, Nat.le_trans h.2.2.2 h'.2.2.2⟩

theorem credit_richer (a : Account) (n : Nat) : ∃ b, credit (some a) n = some b ∧ Richer a b := by
  unfold credit; split
  · exact ⟨a, rfl, rfl, rfl, rfl, Nat.le_refl _⟩
  · exact ⟨_, rfl, rfl, rfl, rfl, Nat.le_add_right _ _⟩

theorem still_step {r : Reading} {c : Recording} {a : Account} {e : Nat} (own : a.owner = .ours) (p : Past) (s : Step) (q : Past)
    (i : Still a e p) (ok : StepOk r c p s) (n : s.Engine) (h : p.next r c s = some q) : Still a e q := by
  refine ⟨inWindow_step p s q i.1 ok n h, ?_⟩
  have i2 := i.2
  cases s with
  | byHand => exact n.elim
  | reduced => exact n.elim
  | unsaved => exact ok.elim
  | transfer => simp only [Past.next, Option.some.injEq] at h; exact h ▸ i2
  | within fell after => cases after with
    | none => simp [Past.next] at h
    | some t =>
      simp only [Past.next, Option.some.injEq] at h; subst h
      obtain ⟨_, t', ht, _, w⟩ := ok
      cases ht
      rcases i2 with ⟨b, hb, rb⟩ | ⟨now, hn, lt⟩
      · obtain ⟨b', hb', rb'⟩ := held_on (hb ▸ w.epochs e) (rb.1.trans own)
        exact Or.inl ⟨b', hb', richer_trans rb rb'⟩
      · exact Or.inr ⟨now, hn, lt⟩
  | load l after => cases after with
    | none => simp only [Past.next, Option.some.injEq] at h; exact h ▸ i2
    | some x =>
      simp only [Past.next, Option.some.injEq] at h; subst h
      obtain ⟨_, _, k, _⟩ := taken ok n
      have : x.state = p.state := k.state
      simp only [this]; exact i2
  | boundary b after => cases after with
    | none => simp [Past.next] at h
    | some t =>
      obtain ⟨tidy, _, _, _, _, _, _, _, pub, unt⟩ := ok
      simp only [Past.next] at h
      have up : ∀ now, p.epoch = some now → now < b.epoch := fun now hn => by have := tidy.later; simpa [hn] using this
      have he : q.epoch = some b.epoch := by split at h <;> (simp only [Option.some.injEq] at h; subst h; rfl)
      have ht : q.state = t := by split at h <;> (simp only [Option.some.injEq] at h; subst h; rfl)
      rw [he, ht]
      rcases i2 with ⟨x, hx, rx⟩ | ⟨now, hn, lt⟩
      · have o : Ours (p.state.at e) := ours_iff.mpr ⟨x, hx, rx.1.trans own⟩
        obtain ⟨_, f, now, hf, hn, lo, hi⟩ := i.1.window e o
        have hlt := up now hn
        by_cases d : Due r c p b
        · have P := pub d
          by_cases cl : Closes r p b e
          · have := cl.2.1
            simp only [lowest, hf, Option.getD_some] at this
            exact Or.inr ⟨b.epoch, rfl, by omega⟩
          · rw [P.others e (by omega) cl, hx]
            obtain ⟨y, hy, ry⟩ := credit_richer x (b.paidTo e)
            exact Or.inl ⟨y, hy, richer_trans rx ry⟩
        · rw [(unt d).all e, hx]
          obtain ⟨y, hy, ry⟩ := credit_richer x (b.paidTo e)
          exact Or.inl ⟨y, hy, richer_trans rx ry⟩
      · have := up now hn; exact Or.inr ⟨b.epoch, rfl, by omega⟩

/-- **The data never change between publication and closing**, and the balance never falls. If after some steps there is an
    account of this owner for epoch `e`, then after any more steps it has the same owner, flag and data and at least as
    much money, until the chain is more than seven epochs further. -/
theorem immutable {r : Reading} {c : Recording} (f : Follows r c) (clean : ∀ e, ¬ Ours (c.start.at e))
    {l₁ l₂ l₃ : List Step} (hl : c.steps = l₁ ++ (l₂ ++ l₃)) (n₁ : ∀ s ∈ l₁, s.Engine) (n₂ : ∀ s ∈ l₂, s.Engine)
    {p q : Past} (hp : c.past.after r c l₁ = some p) (hq : p.after r c l₂ = some q)
    {e : Nat} {a : Account} (ha : p.state.at e = some a) (own : a.owner = .ours) :
    (∃ b, q.state.at e = some b ∧ Richer a b) ∨ ∃ now, q.epoch = some now ∧ e + 7 < now := by
  have f := f.2.2; rw [hl] at f
  have start : InWindow c.past := ⟨fun f hf => by simp [Recording.past] at hf, fun e o => absurd o (clean e)⟩
  have ip := kept inWindow_step start f n₁ hp
  have f2 : FollowsFrom r c p (l₂ ++ l₃) := by
    have : ∀ (l : List Step) (p₀ : Past), FollowsFrom r c p₀ (l ++ (l₂ ++ l₃)) → p₀.after r c l = some p → FollowsFrom r c p (l₂ ++ l₃) := by
      intro l
      induction l with
      | nil => intro p₀ h h'; simp only [Past.after, Option.some.injEq] at h'; exact h' ▸ h
      | cons s l ih =>
        intro p₀ h h'
        simp only [Past.after] at h'
        obtain ⟨m, hm, h'⟩ := Option.bind_eq_some_iff.mp h'
        simp only [List.cons_append, FollowsFrom, hm] at h
        exact ih m h.2 h'
    exact this l₁ c.past f hp
  have s0 : Still a e p := ⟨ip, Or.inl ⟨a, ha, rfl, rfl, rfl, Nat.le_refl _⟩⟩
  exact (kept (still_step own) s0 f2 n₂ hq).2

/-! ## The accounts say what consensus uses -/

theorem mem_of_lookup {α : Type} {l : List (Nat × α)} {k : Nat} {x : α} (h : l.lookup k = some x) : (k, x) ∈ l := by
  induction l with
  | nil => simp at h
  | cons y l ih =>
    obtain ⟨j, y⟩ := y
    simp only [List.lookup_cons] at h
    split at h
    · next q => cases h; simp [eq_of_beq q]
    · exact List.mem_cons_of_mem _ (ih h)

structure Consensus (r : Reading) (p : Past) : Prop where
  window : InWindow p
  /-- what is published and what is in memory for the same epoch agree -/
  says : ∀ S a m, p.state.at S = some a → a.owner = .ours → p.memory.lookup (S + 1) = some m → ∃ s, Is a.data s ∧ Agrees r m s ∧ Ranked m s
  /-- the epoch that is running is published, and the stakes for the next one are in memory -/
  there : p.first.isSome = true → ∃ now, p.epoch = some now ∧ now ∈ p.published ∧ Ours (p.state.at now) ∧ (p.memory.lookup (now + 1)).isSome = true

theorem consensus_step {r : Reading} {c : Recording} (p : Past) (s : Step) (q : Past) (i : Consensus r p) (ok : StepOk r c p s)
    (n : s.Engine) (h : p.next r c s = some q) : Consensus r q := by
  have win := inWindow_step p s q i.window ok n h
  cases s with
  | byHand => exact n.elim
  | reduced => exact n.elim
  | unsaved => exact ok.elim
  | transfer => simp only [Past.next, Option.some.injEq] at h; exact h ▸ i
  | within fell after => cases after with
    | none => simp [Past.next] at h
    | some t =>
      simp only [Past.next, Option.some.injEq] at h; subst h
      obtain ⟨_, t', ht, _, w⟩ := ok
      cases ht
      refine ⟨win, fun S a m ha ho hm => ?_, fun f => ?_⟩
      · obtain ⟨x, y, hx, hy, ox, ri⟩ := held_back (w.epochs S) (ours_iff.mpr ⟨a, ha, ho⟩)
        rw [ha] at hy; cases hy
        rw [ri.2.2.1]; exact i.says S x m hx ox hm
      · obtain ⟨now, hn, hp, o, k⟩ := i.there f
        obtain ⟨x, hx, ox⟩ := ours_iff.mp o
        obtain ⟨y, hy, ri⟩ := held_on (hx ▸ w.epochs now) ox
        exact ⟨now, hn, hp, ours_iff.mpr ⟨y, hy, ri.1.trans ox⟩, k⟩
  | load l after => cases after with
    | none => simp only [Past.next, Option.some.injEq] at h; exact h ▸ i
    | some x =>
      simp only [Past.next, Option.some.injEq] at h; subst h
      obtain ⟨now, hn, k, k'⟩ := taken ok n
      have st : x.state = p.state := k.state
      have ret : ∀ S, Ours (p.state.at S) → p.first.isSome = true ∧ Retained p now S := fun S o => by
        obtain ⟨m, f, now', hf, hn', lo, hi⟩ := i.window.window S o
        rw [hn] at hn'; cases hn'
        exact ⟨by simp [hf], m, by simpa [hf] using lo, hi⟩
      refine ⟨win, fun S a m ha ho hm => ?_, fun f => ?_⟩
      · simp only [st] at ha
        obtain ⟨f, re⟩ := ret S (ours_iff.mpr ⟨a, ha, ho⟩)
        exact (k' (Or.inl f)).2.agrees S a m re ha ho hm
      · obtain ⟨now', hn', hp, o, _⟩ := i.there f
        rw [hn] at hn'; cases hn'
        exact ⟨now, hn, hp, by simpa only [st] using o, (k' (Or.inl f)).2.there now (ret now o).2 o (Or.inl (Or.inl (by omega)))⟩
  | boundary b after => cases after with
    | none => simp [Past.next] at h
    | some t =>
      obtain ⟨tidy, _, ready, _, cap, _, _, _, pub, unt⟩ := ok
      simp only [Past.next] at h
      have up : ∀ now, p.epoch = some now → now < b.epoch := fun now hn => by have := tidy.later; simpa [hn] using this
      -- nothing of this owner can be at the address of an epoch that did not begin yet
      have new : ¬ Ours (p.state.at b.epoch) := fun o => by
        obtain ⟨_, _, now, _, hn, _, hi⟩ := i.window.window _ o
        have := up now hn; omega
      split at h
      · next d =>
        have P := pub d
        obtain ⟨a₀, ha₀, A⟩ := P.published (Or.inr new)
        obtain ⟨s, is, _, _, m₀, hm₀, ag, rk, _⟩ := A.data
        simp only [Option.some.injEq] at h; subst h
        refine ⟨win, fun S a m ha ho hm => ?_, fun _ => ⟨b.epoch, rfl, by simp, ours_iff.mpr ⟨a₀, ha₀, A.owner⟩, by simp [hm₀]⟩⟩
        by_cases eq : S = b.epoch
        · subst eq
          simp only [ha₀, Option.some.injEq] at ha; subst ha
          simp only [hm₀, Option.some.injEq] at hm; subst hm
          exact ⟨s, is, ag, rk⟩
        · -- an older one: the account was there before, with the same data, and the stakes in memory are the same
          have cl : ¬ Closes r p b S := fun cl => by
            have := P.closed S cl
            simp only [this] at ha
            split at ha
            · cases ha
            · exact absurd (ours_iff.mpr ⟨a, ha, ho⟩) (fun o => not_ours_none (credit_ours.mp o))
          have hc := P.others S eq cl
          simp only [hc] at ha
          have o : Ours (p.state.at S) := credit_ours.mp (ours_iff.mpr ⟨a, ha, ho⟩)
          obtain ⟨x, hx, ox⟩ := ours_iff.mp o
          obtain ⟨y, hy, ri⟩ := credit_richer x (b.paidTo S)
          rw [hx, hy] at ha; cases ha
          obtain ⟨_, _, now, _, hn, _, hi⟩ := i.window.window S o
          have hlt := up now hn
          have C := cap (by simp [hn])
          have off := (ready d.1).1
          have so := C.nothingNew off (S + 1, m) (mem_of_lookup hm) (by
            have nf : b.forced = false := n
            simp only [nf, Bool.false_eq_true, ite_false]; omega)
          obtain ⟨m', hm'⟩ := Option.isSome_iff_exists.mp so
          have same := C.same (S + 1, m) (mem_of_lookup hm) m' hm'
          simp only at same; subst same
          rw [ri.2.2.1]; exact i.says S x m hx ox hm'
      · next d =>
        have U := unt d
        simp only [Option.some.injEq] at h; subst h
        -- nothing is due, so nothing was ever published, and there is no account of this owner
        have none : ∀ S, ¬ Ours (p.state.at S) := fun S o => by
          obtain ⟨_, f, now, hf, hn, _⟩ := i.window.window S o
          exact d ⟨Or.inl (by simp [hf]), Or.inl (by simp [hn])⟩
        refine ⟨win, fun S a m ha ho hm => ?_, fun f => ?_⟩
        · simp only [U.all S] at ha
          exact absurd (credit_ours.mp (ours_iff.mpr ⟨a, ha, ho⟩)) (none S)
        · obtain ⟨now, _, _, o, _⟩ := i.there f; exact absurd o (none now)

/-- **The accounts say what consensus uses**, in every chain that follows the rules, of any length and however often it was
    saved and loaded: as soon as the feature is on, the account of the running epoch is there and the engine has the stakes
    for the next epoch. And for each account that is there and whose stakes the engine has in memory, both agree in vote
    accounts, stakes, identities and signer indices. -/
theorem says_what_consensus_uses {r : Reading} {c : Recording} (f : Follows r c) (clean : ∀ e, ¬ Ours (c.start.at e))
    {l l' : List Step} (hl : c.steps = l ++ l') (n : ∀ s ∈ l, s.Engine) {p : Past} (h : c.past.after r c l = some p) :
    (p.first.isSome = true → ∃ now, p.epoch = some now ∧ Ours (p.state.at now) ∧ (p.memory.lookup (now + 1)).isSome = true)
    ∧ ∀ S a m, p.state.at S = some a → a.owner = .ours → p.memory.lookup (S + 1) = some m → ∃ s, Is a.data s ∧ Agrees r m s ∧ Ranked m s := by
  have start : Consensus r c.past := ⟨⟨fun f hf => by simp [Recording.past] at hf, fun e o => absurd o (clean e)⟩,
    fun S a m ha ho _ => absurd (ours_iff.mpr ⟨a, ha, ho⟩) (clean S), fun f => by simp [Recording.past] at f⟩
  have f := f.2.2; rw [hl] at f
  have i := kept consensus_step start f n h
  exact ⟨fun f => let ⟨now, hn, _, o, k⟩ := i.there f; ⟨now, hn, o, k⟩, i.says⟩

/-! ## The rules leave one result only -/

theorem signerless {a b : Entry} (h : a.unsigned = b.unsigned) (s : a.signer = b.signer) : a = b := by
  cases a; cases b; simp only [Entry.unsigned, Entry.mk.injEq] at h s ⊢; simp_all

theorem bytes_lt_asymm {a b : Bytes} (h : a < b) : ¬ b < a := fun h' => List.lt_irrefl _ (bytes_lt_trans h h')

/-- **One snapshot only.** From the same selected vote accounts and the same valid keys, the rules allow one snapshot of an
    epoch and no other, and so one row of bytes: two engines that both follow the rules publish the same data. -/
theorem one_snapshot {r : Reading} {voters : List Voter} {good : List Bytes} {epoch : Nat} {s s' : Snapshot}
    (w : WellFormed good epoch s) (v : SameVoters r voters s) (w' : WellFormed good epoch s') (v' : SameVoters r voters s') : s = s' := by
  have sub : ∀ {s s' : Snapshot}, SameVoters r voters s → SameVoters r voters s' →
      ∀ x, x ∈ s.entries.map (·.unsigned) → x ∈ s'.entries.map (·.unsigned) := by
    intro s s' v v' x hx
    obtain ⟨e, he, rfl⟩ := List.mem_map.mp hx
    obtain ⟨y, hy, d⟩ := v.only e he
    obtain ⟨e', he', d'⟩ := v'.all y hy
    exact List.mem_map.mpr ⟨e', he', by rw [d] at d'; exact (Option.some.inj d').symm⟩
  have srt : ∀ {s : Snapshot}, WellFormed good epoch s → (s.entries.map (·.unsigned)).Pairwise (·.vote < ·.vote) :=
    fun w => List.pairwise_map.mpr w.sorted
  have nd : ∀ {l : List Entry}, l.Pairwise (·.vote < ·.vote) → l.Nodup := fun p =>
    List.Pairwise.imp (S := (· ≠ ·)) (fun {a b} (h : a.vote < b.vote) (eq : a = b) => List.lt_irrefl b.vote (eq ▸ h)) p
  have u : s.entries.map (·.unsigned) = s'.entries.map (·.unsigned) := by
    refine List.Perm.eq_of_pairwise (le := fun a b => a.vote < b.vote) (fun a b _ _ h h' => absurd h' (bytes_lt_asymm h)) (srt w) (srt w') ?_
    exact (List.perm_ext_iff_of_nodup (nd (srt w)) (nd (srt w'))).mpr fun x => ⟨sub v v' x, sub v' v x⟩
  have ent : s.entries = s'.entries := by
    have len : s.entries.length = s'.entries.length := by simpa using congrArg List.length u
    refine List.ext_getElem len fun i h h' => ?_
    have ui : (s.entries[i]).unsigned = (s'.entries[i]).unsigned := by
      have := congrArg (·[i]?) u
      simpa [h, h'] using this
    refine signerless ui ?_
    rw [w.indices _ (List.getElem_mem h), w'.indices _ (List.getElem_mem h'), u, ui]
  cases s; cases s'
  simp only [Snapshot.mk.injEq] at *
  exact ⟨w.epoch.trans w'.epoch.symm, by have := w.total; have := w'.total; simp_all, ent⟩

/-- **One result only.** Two engines that start the same epoch from the same accounts and inputs, and both follow the rules,
    have the same data and balance at the new address, and the same account (or none) at every other epoch's address. The price
    of rent is such an input. -/
theorem one_result {r : Reading} {p : Past} {b : Boundary} {t t' : State} (h : Publishes r p b t) (h' : Publishes r p b t') (same : t.rate = t'.rate) :
    ((t.at b.epoch).map fun a => (a.lamports, a.data)) = ((t'.at b.epoch).map fun a => (a.lamports, a.data))
    ∧ ∀ e, e ≠ b.epoch → t.at e = t'.at e := by
  constructor
  · by_cases c : r.replacesPlanted = true ∨ ¬ Ours (p.state.at b.epoch)
    · obtain ⟨a, ha, P⟩ := h.published c
      obtain ⟨a', ha', P'⟩ := h'.published c
      obtain ⟨s, is, wf, sv, _⟩ := P.data
      obtain ⟨s', is', wf', sv', _⟩ := P'.data
      have : s = s' := one_snapshot wf sv wf' sv'
      subst this
      have d : a.data = a'.data := is.2.trans is'.2.symm
      have l := P.lamports; have l' := P'.lamports
      rw [← d, ← same] at l'
      simp [ha, ha', d, l, l']
    · rw [h.kept c, h'.kept c]
  · intro e ne
    by_cases c : Closes r p b e
    · rw [h.closed e c, h'.closed e c]
    · rw [h.others e ne c, h'.others e ne c]

/-! ## Money -/

/-- a function summed over the numbers below `n` -/
def upTo (n : Nat) (f : Nat → Nat) : Nat := ((List.range n).map f).sum

theorem upTo_succ (n : Nat) (f : Nat → Nat) : upTo (n + 1) f = upTo n f + f n := by
  simp [upTo, List.range_succ]

theorem upTo_add (n : Nat) (f g : Nat → Nat) : upTo n (fun e => f e + g e) = upTo n f + upTo n g := by
  induction n with
  | zero => rfl
  | succ n ih => simp only [upTo_succ, ih]; omega

theorem upTo_congr {n : Nat} {f g : Nat → Nat} (h : ∀ e, e < n → f e = g e) : upTo n f = upTo n g := by
  induction n with
  | zero => rfl
  | succ n ih => rw [upTo_succ, upTo_succ, ih (fun e he => h e (by omega)), h n (by omega)]

theorem upTo_one {n k x : Nat} (h : k < n) : upTo n (fun e => if e = k then x else 0) = x := by
  induction n with
  | zero => omega
  | succ n ih =>
    rw [upTo_succ]
    by_cases q : n = k
    · subst q
      rw [upTo_congr (g := fun _ => 0) (fun e he => by rw [ite_eq_right (by omega)])]
      have : ∀ m, upTo m (fun _ => 0) = 0 := fun m => by induction m with
        | zero => rfl
        | succ m ih => rw [upTo_succ, ih]
      simp [this]
    · rw [ih (by omega), ite_eq_right q]; rfl

/-- A list of pairs with different first parts, summed, is the sum over all first parts of what `lookup` finds. -/
theorem sum_lookup {α : Type} (g : α → Nat) (l : List (Nat × α)) (nd : (l.map (·.1)).Nodup) {n : Nat} (lt : ∀ x ∈ l, x.1 < n) :
    (l.map (fun x => g x.2)).sum = upTo n fun e => ((l.lookup e).map g).getD 0 := by
  induction l with
  | nil =>
    have : ∀ m, upTo m (fun _ => 0) = 0 := fun m => by induction m with
      | zero => rfl
      | succ m ih => rw [upTo_succ, ih]
    simp [this]
  | cons x l ih =>
    obtain ⟨k, a⟩ := x
    simp only [List.map_cons, List.nodup_cons] at nd
    have no : l.lookup k = none := by
      rw [List.lookup_eq_none_iff]; intro y hy
      have : y.1 ≠ k := fun q => nd.1 (q ▸ List.mem_map.mpr ⟨y, hy, rfl⟩)
      simpa using fun q : k = y.1 => this q.symm
    simp only [List.map_cons, List.sum_cons, ih nd.2 (fun y hy => lt y (by simp [hy]))]
    rw [← upTo_one (x := g a) (lt (k, a) (by simp)), ← upTo_add]
    refine upTo_congr fun e _ => ?_
    simp only [List.lookup_cons]
    by_cases q : e = k
    · subst q; simp [no]
    · simp [q, beq_eq_false_iff_ne.mpr q]

theorem sum_filter (l : List Nat) (nd : l.Nodup) (C : Nat → Prop) [DecidablePred C] (g : Nat → Nat) {n : Nat} (lt : ∀ x ∈ l, x < n)
    (inside : ∀ e, C e → e ∈ l) : ((l.filter (C ·)).map g).sum = upTo n fun e => if C e then g e else 0 := by
  have : ∀ l : List Nat, l.Nodup → (∀ x ∈ l, x < n) → ((l.filter (C ·)).map g).sum = upTo n fun e => if C e ∧ e ∈ l then g e else 0 := by
    intro l
    induction l with
    | nil =>
      intro _ _
      have : ∀ m, upTo m (fun _ => 0) = 0 := fun m => by induction m with
        | zero => rfl
        | succ m ih => rw [upTo_succ, ih]
      simp [this]
    | cons k l ih =>
      intro nd lt
      have ih := ih (List.nodup_cons.mp nd).2 (fun x hx => lt x (by simp [hx]))
      have nk := (List.nodup_cons.mp nd).1
      by_cases ck : C k
      · rw [List.filter_cons, ite_eq_left (by simpa using ck), List.map_cons, List.sum_cons, ih,
          ← upTo_one (x := g k) (lt k (by simp)), ← upTo_add]
        refine upTo_congr fun e _ => ?_
        by_cases q : e = k
        · subst q; simp [ck, nk]
        · simp [q]
      · rw [List.filter_cons, ite_eq_right (by simpa using ck), ih]
        refine upTo_congr fun e _ => ?_
        by_cases q : e = k
        · subst q; simp [ck]
        · simp [q]
  rw [this l nd lt]
  refine upTo_congr fun e _ => ?_
  by_cases ce : C e
  · simp [ce, inside e ce]
  · simp [ce]

theorem balance_credit (a : Option Account) (n : Nat) : balance (credit a n) = balance a + n := by
  unfold credit; split
  · omega
  · cases a <;> simp [balance]

theorem bound (l : List Nat) : ∃ n, ∀ x ∈ l, x < n := by
  induction l with
  | nil => exact ⟨0, by simp⟩
  | cons a l ih =>
    obtain ⟨n, h⟩ := ih
    refine ⟨max n (a + 1), fun x hx => ?_⟩
    rcases List.mem_cons.mp hx with rfl | hx
    · omega
    · have := h x hx; omega

theorem epochs_sum {s : State} (t : Tidy s) {n : Nat} (lt : ∀ x ∈ s.epochs.map (·.1), x < n) :
    (s.epochs.map (·.2.lamports)).sum = upTo n fun e => balance (s.at e) :=
  sum_lookup (·.lamports) s.epochs t fun x hx => lt _ (List.mem_map.mpr ⟨x, hx, rfl⟩)

theorem paid_sum {b : Boundary} (t : (b.paid.map (·.1)).Nodup) {n : Nat} (lt : ∀ x ∈ b.paid.map (·.1), x < n) :
    (b.paid.map (·.2)).sum = upTo n b.paidTo := by
  have := sum_lookup id b.paid t fun x hx => lt _ (List.mem_map.mpr ⟨x, hx, rfl⟩)
  simp only [id] at this
  rw [this]
  exact upTo_congr fun e _ => by simp [Boundary.paidTo]

/-- what the published account has is never less than what was there before and what was paid to it -/
theorem covers {r : Reading} {p : Past} {b : Boundary} {t : State} (h : Publishes r p b t) :
    balance (t.at b.epoch) = balance (p.state.at b.epoch) + b.paidTo b.epoch + minted p b t := by
  have : balance (p.state.at b.epoch) + b.paidTo b.epoch ≤ balance (t.at b.epoch) := by
    by_cases c : r.replacesPlanted = true ∨ ¬ Ours (p.state.at b.epoch)
    · obtain ⟨a, ha, P⟩ := h.published c
      have l := P.lamports
      simp only [ha, balance, Option.map_some, Option.getD_some, l, funded]
      split
      · exact Nat.le_refl _
      · split <;> omega
    · rw [h.kept c, balance_credit]; exact Nat.le_refl _
  unfold minted; omega

/-- **Publishing mints at most the rent-exempt minimum** of the data that were published, and nothing if the address had that
    much already. -/
theorem minted_le {r : Reading} {p : Past} {b : Boundary} {t : State} (h : Publishes r p b t) :
    minted p b t ≤ rentFor (if r.newRent then t.rate else p.state.rate) (((t.at b.epoch).map (·.data.length)).getD 0) - balance (p.state.at b.epoch) := by
  by_cases c : r.replacesPlanted = true ∨ ¬ Ours (p.state.at b.epoch)
  · obtain ⟨a, ha, P⟩ := h.published c
    have l := P.lamports
    unfold minted
    simp only [ha, balance, Option.map_some, Option.getD_some, l, funded]
    generalize ((p.state.at b.epoch).map (·.lamports)).getD 0 = x
    generalize rentFor (if r.newRent = true then t.rate else p.state.rate) a.data.length = y
    split <;> (try split) <;> omega
  · unfold minted; rw [h.kept c, balance_credit]; omega

/-- **And so never more than the rent for 2,000 entries**, if nothing of this owner was at the address before. At 5,080
    lamports per byte that is 2,520,492,800 lamports. -/
theorem minted_most {r : Reading} {p : Past} {b : Boundary} {t : State} (h : Publishes r p b t) (new : ¬ Ours (p.state.at b.epoch)) :
    minted p b t ≤ rentFor (if r.newRent then t.rate else p.state.rate) 496032 := by
  refine Nat.le_trans (minted_le h) (Nat.le_trans (Nat.sub_le _ _) ?_)
  obtain ⟨a, ha, P⟩ := h.published (Or.inr new)
  obtain ⟨s, is, wf, _⟩ := P.data
  have len := encode_length s is.1.entries
  rw [← is.2] at len
  have := wf.bound
  simp only [ha, Option.map_some, Option.getD_some, rentFor]
  have : (128 + a.data.length) * (if r.newRent = true then t.rate else p.state.rate) ≤ (128 + 496032) * (if r.newRent = true then t.rate else p.state.rate) :=
    Nat.mul_le_mul_right _ (by omega)
  omega

/-- **The rest of the money goes as it does without the feature.** Where a recording of the engine without the feature is at
    hand: the sum of all money changes by what all other accounts get there, plus what is minted for the new account, plus
    the commissions paid to these addresses, minus the balances of the closed ones. `room` is 0 if both chains had the
    same sum before this first block and all earlier ones. -/
theorem as_without {r : Reading} {p : Past} {b : Boundary} {t : State} {w : Without} (h : Publishes r p b t) (k : AsWithout r p b t w) :
    apart (t.capitalization + w.rest + burned r p b) (p.state.capitalization + w.after + minted p b t + b.paidAll) ≤ room p w := by
  have m := h.money
  have o := k.others
  unfold apart at o ⊢
  omega

/-- the chain's own count of all money is what all accounts have together -/
def Counted (p : Past) : Prop := p.state.capitalization = p.state.total ∧ Tidy p.state

theorem counted_step {r : Reading} {c : Recording} (p : Past) (s : Step) (q : Past) (i : Counted p) (ok : StepOk r c p s)
    (n : s.Engine) (h : p.next r c s = some q) : Counted q := by
  obtain ⟨i, tp⟩ := i
  cases s with
  | byHand => exact n.elim
  | reduced => exact n.elim
  | unsaved => exact ok.elim
  | transfer => simp only [Past.next, Option.some.injEq] at h; exact h ▸ ⟨i, tp⟩
  | within fell after => cases after with
    | none => simp [Past.next] at h
    | some t =>
      simp only [Past.next, Option.some.injEq] at h; subst h
      obtain ⟨_, t', ht, tt, w⟩ := ok
      cases ht
      have := w.money
      exact ⟨by simp only; omega, tt⟩
  | load l after => cases after with
    | none => simp only [Past.next, Option.some.injEq] at h; exact h ▸ ⟨i, tp⟩
    | some x =>
      simp only [Past.next, Option.some.injEq] at h; subst h
      obtain ⟨_, _, k, _⟩ := taken ok n
      have : x.state = p.state := k.state
      simp only [Counted, this]; exact ⟨i, tp⟩
  | boundary b after => cases after with
    | none => simp [Past.next] at h
    | some t =>
      obtain ⟨tidy, tt, _, _, _, _, _, _, pub, unt⟩ := ok
      have ht : q.state = t := by
        simp only [Past.next] at h; split at h <;> (simp only [Option.some.injEq] at h; subst h; rfl)
      unfold Counted; rw [ht]; refine ⟨?_, tt⟩
      obtain ⟨N, hN⟩ := bound (t.epochs.map (·.1) ++ p.state.epochs.map (·.1) ++ b.paid.map (·.1) ++ [b.epoch])
      have n1 : ∀ x ∈ t.epochs.map (·.1), x < N := fun x hx => hN x (by simp only [List.mem_append]; exact Or.inl (Or.inl (Or.inl hx)))
      have n2 : ∀ x ∈ p.state.epochs.map (·.1), x < N := fun x hx => hN x (by simp only [List.mem_append]; exact Or.inl (Or.inl (Or.inr hx)))
      have n3 : ∀ x ∈ b.paid.map (·.1), x < N := fun x hx => hN x (by simp only [List.mem_append]; exact Or.inl (Or.inr hx))
      have n4 : b.epoch < N := hN _ (by simp)
      have e1 := epochs_sum tt n1
      have e2 := epochs_sum tp n2
      have e3 := paid_sum tidy.paid n3
      simp only [State.total, State.own] at i ⊢
      by_cases d : Due r c p b
      · have P := pub d
        have money := P.money
        have eb : burned r p b = upTo N fun e => if Closes r p b e then balance (p.state.at e) + (if r.paidThenClosed then b.paidTo e else 0) else 0 :=
          sum_filter _ tp (Closes r p b ·) _ n2 fun e ce => by
            apply Classical.byContradiction; intro m
            have := ce.2.2.1; rw [at_none m] at this; exact not_ours_none this
        have all : upTo N (fun e => balance (t.at e)) + burned r p b
            = upTo N (fun e => balance (p.state.at e)) + upTo N b.paidTo + minted p b t := by
          rw [eb, ← upTo_add, ← upTo_add, ← upTo_one (x := minted p b t) n4, ← upTo_add]
          refine upTo_congr fun e _ => ?_
          by_cases q : e = b.epoch
          · subst q
            rw [ite_eq_right (fun ce : Closes r p b b.epoch => ce.1 rfl), ite_eq_left rfl, covers P]; rfl
          · rw [ite_eq_right q]
            by_cases ce : Closes r p b e
            · rw [ite_eq_left ce, P.closed e ce]
              split
              · simp [balance]
              · rw [balance_credit]; simp [balance]; omega
            · rw [ite_eq_right ce, P.others e q ce, balance_credit]
        rw [P.elsewhere, P.ownerAddress, balance_credit]
        unfold Boundary.paidAll at money
        omega
      · have U := unt d
        have money := U.money
        have all : upTo N (fun e => balance (t.at e)) = upTo N (fun e => balance (p.state.at e)) + upTo N b.paidTo := by
          rw [← upTo_add]
          exact upTo_congr fun e _ => by rw [U.all e, balance_credit]
        rw [U.elsewhere, U.ownerAddress, balance_credit]
        unfold Boundary.paidAll at money
        omega

/-- **The count is right.** If at genesis the chain's count of all money is what all accounts have together, then after every
    step of a chain that follows the rules it still is. This is about the count only: it holds too for a chain that mints for
    others and counts it. What these accounts get and lose is in `Publishes.money`, `minted_le` and `Within.gained`; that all
    others get what they get without the feature is in `as_without`, and only where there is a recording to compare with. -/
theorem nothing_lost {r : Reading} {c : Recording} (f : Follows r c) (start : c.start.capitalization = c.start.total)
    {l l' : List Step} (hl : c.steps = l ++ l') (n : ∀ s ∈ l, s.Engine) {p : Past} (h : c.past.after r c l = some p) :
    p.state.capitalization = p.state.total := by
  have f' := f.2.2; rw [hl] at f'
  exact (kept counted_step (I := Counted) ⟨start, f.1⟩ f' n h).1

end EpochStakes
