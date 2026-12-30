import Reader.RunProof3
/- Part 4: the first pass (the form of the message), refusals included. -/
namespace Reader

theorem sum_zero {α : Type} : ∀ (l : List α), (l.map (fun _ => 0)).sum = 0
  | [] => rfl
  | _ :: l => by simpa using sum_zero l

/-- a loop that reads with the parser p and adds sz to tot -/
theorem loop_rep {α : Type} (p : Bytes → Res α) (body : P) (idx : NR) (sz : α → Nat)
    (hb : ∀ s, (∀ e, p (s.s .inp) = .error e → run body s = .error e) ∧
      (∀ a r, p (s.s .inp) = .ok (a, r) → ∃ t, run body s = .ok t ∧ t.s .inp = r ∧ t.s .pay = s.s .pay ∧
        t.n .tot = s.n .tot + sz a ∧ t.out = s.out)) (hidx : idx ≠ .tot) :
    ∀ (n k : Nat) (s : St), (∀ e, rep p n (s.s .inp) = .error e → turns (run body) idx n k s = .error e) ∧
      (∀ l r, rep p n (s.s .inp) = .ok (l, r) → ∃ t, turns (run body) idx n k s = .ok t ∧ t.s .inp = r ∧
        t.n .tot = s.n .tot + (l.map sz).sum ∧ t.out = s.out ∧ (∀ x, x ≠ .tot → t.n x = s.n x) ∧
        (∀ x, x ≠ .inp → t.s x = s.s x))
  | 0, k, s => by
    refine ⟨fun _ h => (by cases h), fun l r h => ?_⟩
    cases h
    exact ⟨s, rfl, rfl, by simp, rfl, fun _ _ => rfl, fun _ _ => rfl⟩
  | n+1, k, s => by
    obtain ⟨b1, b2⟩ := hb (s.setN idx k)
    rw [setN_s] at b1 b2
    simp only [rep, turns]
    cases h1 : p (s.s .inp) with
    | error e =>
      rw [b1 e h1]
      exact ⟨fun _ h => (by cases h; rfl), fun _ _ h => (by cases h)⟩
    | ok q =>
      obtain ⟨a, r⟩ := q
      obtain ⟨t, e1, i1, p1, n1, o1⟩ := b2 a r h1
      obtain ⟨g1, g2⟩ := loop_rep p body idx sz hb hidx n (k+1) (keep s t)
      rw [keep_inp, i1] at g1 g2
      simp only [e1, bind, Except.bind]
      cases h2 : rep p n r with
      | error e => exact ⟨fun _ h => (by cases h; exact g1 e h2), fun _ _ h => (by cases h)⟩
      | ok q =>
        obtain ⟨l, r'⟩ := q
        refine ⟨fun _ h => (by cases h), fun _ _ h => ?_⟩
        cases h
        obtain ⟨u, e2, i2, n2, o2, x2, y2⟩ := g2 l r' h2
        refine ⟨u, e2, i2, ?_, by rw [o2]; simpa using o1, fun x hx => ?_, fun x hx => ?_⟩
        · rw [n2]; simp [n1, setN_ne _ _ _ _ hidx.symm]; omega
        · rw [x2 x hx]; simp [hx]
        · rw [y2 x hx]
          by_cases hp : x = .pay
          · subst hp; simp [p1]
          · simp [hx, hp]

macro "leafE" : tactic => `(tactic| exact ⟨fun _ h => (by cases h; simp [run_seq, run_op, run_ite, run_nop, Op.run, lift, Cond.eval, *]), fun _ _ h => (by cases h)⟩)

theorem ixA_run (s : St) : (∀ e, ixP (s.s .inp) = .error e → run ixA s = .error e) ∧
    (∀ a r, ixP (s.s .inp) = .ok (a, r) → ∃ t, run ixA s = .ok t ∧ t.s .inp = r ∧ t.s .pay = s.s .pay ∧
      t.n .tot = s.n .tot + 0 ∧ t.out = s.out) := by
  simp only [ixP, ixA, bind, Except.bind]
  cases h1 : byte (s.s .inp) with
  | error e => leafE
  | ok q =>
    obtain ⟨p, b1⟩ := q
    simp only []
    cases h2 : compact b1 with
    | error e => leafE
    | ok q =>
      obtain ⟨na, b2⟩ := q
      simp only []
      cases h3 : take na b2 with
      | error e => leafE
      | ok q =>
        obtain ⟨ac, b3⟩ := q
        simp only []
        cases h4 : compact b3 with
        | error e => leafE
        | ok q =>
          obtain ⟨nd, b4⟩ := q
          simp only []
          cases h5 : take nd b4 with
          | error e => leafE
          | ok q =>
            obtain ⟨d, b5⟩ := q
            refine ⟨fun _ h => (by cases h), fun _ _ h => ?_⟩
            cases h
            exact ⟨_, by simp [run_seq, run_op, Op.run, lift, h1, h2, h3, h4, h5]; rfl, by simp, by simp, by simp, by simp⟩

theorem tabC_run (s : St) : (∀ e, tabP (s.s .inp) = .error e → run tabC s = .error e) ∧
    (∀ a r, tabP (s.s .inp) = .ok (a, r) → ∃ t, run tabC s = .ok t ∧ t.s .inp = r ∧ t.s .pay = s.s .pay ∧
      t.n .tot = s.n .tot + a.size ∧ t.out = s.out) := by
  simp only [tabP, tabC, rdTab, bind, Except.bind]
  cases h1 : take 32 (s.s .inp) with
  | error e => leafE
  | ok q =>
    obtain ⟨p, b1⟩ := q
    simp only []
    cases h2 : compact b1 with
    | error e => leafE
    | ok q =>
      obtain ⟨na, b2⟩ := q
      simp only []
      cases h3 : take na b2 with
      | error e => leafE
      | ok q =>
        obtain ⟨ac, b3⟩ := q
        simp only []
        cases h4 : compact b3 with
        | error e => leafE
        | ok q =>
          obtain ⟨nd, b4⟩ := q
          simp only []
          cases h5 : take nd b4 with
          | error e => leafE
          | ok q =>
            obtain ⟨d, b5⟩ := q
            simp only []
            split
            · rename_i h
              obtain ⟨rfl, rfl⟩ := h
              refine ⟨fun _ h => (by cases h; simp [run_seq, run_op, run_ite, Op.run, lift, deny, Cond.eval, h1, h2, h3, h4, h5]), fun _ _ h => (by cases h)⟩
            · rename_i h
              refine ⟨fun _ h => (by cases h), fun _ _ h => ?_⟩
              cases h
              have l1 := take_len h3
              have l2 := take_len h5
              by_cases hz : na = 0
              · have hd : ¬ nd = 0 := fun h' => h ⟨hz, h'⟩
                subst hz
                exact ⟨_, by simp [run_seq, run_op, run_ite, run_nop, Op.run, lift, deny, Cond.eval, h1, h2, h3, h4, h5, hd]; rfl, by simp, by simp,
                  by simp [Tab.size, l1, l2], by simp⟩
              · exact ⟨_, by simp [run_seq, run_op, run_ite, run_nop, Op.run, lift, deny, Cond.eval, h1, h2, h3, h4, h5, hz]; rfl, by simp, by simp,
                  by simp [Tab.size, l1, l2]; omega, by simp⟩

/-- what the first pass leaves alone -/
def calm (x : NR) : Bool := x == .v || x == .ns || x == .nt || x == .tot
def calmS (x : SR) : Bool := x != .inp && x != .keys && x != .hash && x != .ixs

/-- the keys: the machine takes them in one piece -/
theorem keys_flat : ∀ (n : Nat) (b : Bytes), (∀ e, rep (take 32) n b = .error e → take (32 * n) b = .error e) ∧
    (∀ l r, rep (take 32) n b = .ok (l, r) → take (32 * n) b = .ok (l.flatten, r)) := by
  intro n b
  constructor
  · intro e h
    have : ∀ n b, rep (take 32) n b = .error e → e = 1 ∧ b.length < 32 * n := by
      intro n
      induction n with
      | zero => intro b h; cases h
      | succ n ih =>
        intro b h
        simp only [rep] at h
        by_cases h32 : 32 ≤ b.length
        · have : take 32 b = .ok (b.take 32, b.drop 32) := by simp [take, h32]
          rw [this] at h
          simp only [bind, Except.bind] at h
          cases h2 : rep (take 32) n (b.drop 32) with
          | error e' =>
            rw [h2] at h; cases h
            have := ih _ h2
            simp at this; exact ⟨this.1, by omega⟩
          | ok q => rw [h2] at h; cases h
        · have : take 32 b = .error 1 := by simp [take, h32]
          rw [this] at h; cases h
          exact ⟨rfl, by omega⟩
    obtain ⟨rfl, h2⟩ := this n b h
    simp [take]; omega
  · intro l r h
    obtain ⟨⟨h1, h2⟩, rfl⟩ := (keys_lens n _ _ _).1 h
    refine take_app ?_ r
    clear h
    induction l generalizing n with
    | nil => simp at h1; simp [← h1]
    | cons k l ih =>
      have hk := h2 k (by simp)
      have := ih (n-1) (by simp at h1; omega) (fun x hx => h2 x (by simp [hx]))
      simp at h1 this ⊢; omega

theorem headC_run (s : St) : (∀ e, bodyP (s.s .inp) = .error e → run headC s = .error e) ∧
    (∀ rs ru ks h is r, bodyP (s.s .inp) = .ok ((rs, ru, ks, h, is), r) → ∃ t, run headC s = .ok t ∧ t.s .inp = r ∧
      t.n .rs = rs.toNat ∧ t.n .ru = ru.toNat ∧ t.n .nk = ks.length ∧ t.n .ni = is.length ∧ t.s .keys = ks.flatten ∧
      t.s .hash = h ∧ t.s .ixs = (is.map encIx).flatten ++ r ∧ t.out = s.out ∧
      (∀ x, calm x = true → t.n x = s.n x) ∧ (∀ x, calmS x = true → t.s x = s.s x)) := by
  simp only [bodyP, bind, Except.bind]
  have keys := keys_flat
  cases h1 : byte (s.s .inp) with
  | error e => exact ⟨fun _ h => (by cases h; simp [headC, run_seq, run_op, Op.run, lift, h1]), fun _ _ _ _ _ _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨rs, b1⟩ := q
  simp only []
  cases h2 : byte b1 with
  | error e => exact ⟨fun _ h => (by cases h; simp [headC, run_seq, run_op, Op.run, lift, h1, h2]), fun _ _ _ _ _ _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨ru, b2⟩ := q
  simp only []
  cases h3 : compact b2 with
  | error e => exact ⟨fun _ h => (by cases h; simp [headC, run_seq, run_op, Op.run, lift, h1, h2, h3]), fun _ _ _ _ _ _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨nk, b3⟩ := q
  simp only []
  obtain ⟨k1, k2⟩ := keys nk b3
  cases h4 : rep (take 32) nk b3 with
  | error e =>
    have h4 := k1 e h4
    exact ⟨fun _ h => (by cases h; simp [headC, run_seq, run_op, Op.run, lift, h1, h2, h3, h4]), fun _ _ _ _ _ _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨ks, b4⟩ := q
  have hks := ((keys_lens nk _ _ _).1 h4).1.1
  have h4 := k2 _ _ h4
  simp only []
  cases h5 : take 32 b4 with
  | error e => exact ⟨fun _ h => (by cases h; simp [headC, run_seq, run_op, Op.run, lift, h1, h2, h3, h4, h5]), fun _ _ _ _ _ _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨hh, b5⟩ := q
  simp only []
  cases h6 : compact b5 with
  | error e => exact ⟨fun _ h => (by cases h; simp [headC, run_seq, run_op, Op.run, lift, h1, h2, h3, h4, h5, h6]), fun _ _ _ _ _ _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨ni, b6⟩ := q
  simp only []
  let s1 : St := ((((((((((((s.setS .inp b1).setN .rs rs.toNat).setS .inp b2).setN .ru ru.toNat).setS .inp b3).setN .nk nk).setS .inp b4).setS
    .keys ks.flatten).setS .inp b5).setS .hash hh).setS .inp b6).setN .ni ni).setS .ixs b6
  have hs : run headC s = turns (run ixA) .i ni 0 s1 := by
    simp [headC, run_seq, run_op, Op.run, lift, h1, h2, h3, h4, h5, h6, run_loop, s1]
  have hi : s1.s .inp = b6 := by simp [s1]
  obtain ⟨g1, g2⟩ := loop_rep ixP ixA .i (fun _ => 0) ixA_run (by decide) ni 0 s1
  rw [hi] at g1 g2
  rw [hs]
  cases h7 : rep ixP ni b6 with
  | error e => exact ⟨fun _ h => (by cases h; exact g1 e h7), fun _ _ _ _ _ _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨is, r⟩ := q
  refine ⟨fun _ h => (by cases h), fun _ _ _ _ _ _ h => ?_⟩
  cases h
  obtain ⟨t, e, i1, n1, o1, x1, y1⟩ := g2 is r h7
  obtain ⟨⟨l1, -⟩, l2⟩ := (rep_lens ixP_lens ni _ _ _).1 h7
  refine ⟨t, e, i1, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩
  · rw [x1 _ (by decide)]; simp [s1]
  · rw [x1 _ (by decide)]; simp [s1]
  · rw [x1 _ (by decide)]; simp [s1, hks]
  · rw [x1 _ (by decide)]; simp [s1, l1]
  · rw [y1 _ (by decide)]; simp [s1]
  · rw [y1 _ (by decide)]; simp [s1]
  · rw [y1 _ (by decide)]; simp [s1, l2]
  · rw [o1]; simp [s1]
  · intro x hx
    by_cases ht : x = .tot
    · subst ht; rw [n1, sum_zero]; simp [s1]
    · rw [x1 _ ht]; cases x <;> first | (exact absurd hx (by decide)) | simp [s1]
  · intro x hx
    rw [y1 _ (by rintro rfl; exact absurd hx (by decide))]
    cases x <;> first | (exact absurd hx (by decide)) | simp [s1]

/-- everything about m stands in its register -/
structure Loaded (m : Msg) (s : St) : Prop where
  ctx : Ctx m s
  ns : s.n .ns = m.ns.toNat
  rs : s.n .rs = m.rs.toNat
  ru : s.n .ru = m.ru.toNat
  ni : s.n .ni = m.ixs.length
  tot : s.n .tot = m.total
  hash : s.s .hash = m.hash
  out : s.out = []
  src : match m.ext with
    | .legacy => s.n .v < 128 ∧ ∃ r, s.s .ixs = (m.ixs.map encIx).flatten ++ r
    | .v0 _ => s.n .v = 128 ∧ ∃ r, s.s .ixs = (m.ixs.map encIx).flatten ++ r
    | .v1 c => s.n .v = 129 ∧ s.s .ixs = (m.ixs.map encHead).flatten ∧ s.s .pay0 = (m.ixs.map encBody).flatten ∧
        s.s .fee = encOpt 8 c.fee ∧ s.s .uni = encOpt 4 c.unit ∧ s.s .loa = encOpt 4 c.load ∧ s.s .hea = encOpt 4 c.heap
  shape : Shape m

theorem finC_run (s : St) : run finC s = if s.s .inp = [] then .ok s else .error 4 := by
  by_cases h : s.s .inp = [] <;> simp [finC, need, run_ite, run_nop, run_op, Op.run, Cond.eval, h]

end Reader
