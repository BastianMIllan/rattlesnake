import Reader.RunProof
/- Part 2: fields, known instructions, everything else. -/
namespace Reader

theorem pre_eq {z x : Bytes} (h : x.length = z.length) : z.isPrefixOf x = decide (x = z) := by
  rw [Bool.eq_iff_iff, List.isPrefixOf_iff_prefix, decide_eq_true_eq]
  constructor
  · intro p; exact (p.eq_of_length h.symm).symm
  · rintro rfl; exact List.prefix_refl _

theorem take_len {n : Nat} {b x r : Bytes} (h : take n b = .ok (x, r)) : x.length = n :=
  ((take_lens n _ _ _).1 h).1

theorem take_all (b : Bytes) : take b.length b = .ok (b, []) := by simp [take]

theorem namesC_run : ∀ (ns : List Bytes) (k i : Nat) (s : St), s.n .a = k + i →
    run (namesC ns k) s = match ns[i]? with
      | some nm => .ok (s.say nm)
      | none => .error 20
  | [], k, i, s, _ => rfl
  | nm :: ns, k, 0, s, h => by
    have : s.n .a = k := h
    simp [namesC, run_ite, Cond.eval, this, run_op, Op.run]
  | nm :: ns, k, i+1, s, h => by
    have h1 : ¬ s.n .a = k := by omega
    have := namesC_run ns (k+1) i s (by omega)
    simp [namesC, run_ite, Cond.eval, h1, this]

macro "fin" : tactic => `(tactic| (refine ⟨_, by (simp [fieldC, run, Op.run, lift, St.setN, St.setS, St.say, upd, Cond.eval, need, deny, *]; try rfl), ?_, ?_, ?_, ?_⟩ <;> simp [upd]))
macro "bad" : tactic => `(tactic| exact ⟨_, by simp [fieldC, run, Op.run, lift, St.setN, St.setS, St.say, upd, Cond.eval, need, deny, *]; try rfl⟩)

theorem fieldC_run (k : Kind) (s : St) :
    (∀ e, fieldP k (s.s .inp) = .error e → ∃ e', run (fieldC k) s = .error e') ∧
    (∀ tx r, fieldP k (s.s .inp) = .ok (tx, r) →
      ∃ t, run (fieldC k) s = .ok t ∧ t.out = s.out ++ tx ∧ t.s .inp = r ∧ t.s .pay = s.s .pay ∧ t.n .tot = s.n .tot) := by
  cases k with
  | num w d suf =>
    simp only [fieldP]
    cases h1 : take w (s.s .inp) with
    | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
    | ok p =>
      obtain ⟨x, b⟩ := p
      refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
      cases h
      fin
  | pos suf =>
    simp only [fieldP]
    cases h1 : take 8 (s.s .inp) with
    | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
    | ok p =>
      obtain ⟨x, b⟩ := p
      simp only [bind, Except.bind]
      split
      · rename_i h2
        have h3 : ¬ (x[7]?.getD 0).toNat < 128 := by simpa using h2
        exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
      · rename_i h2
        have h3 : (x[7]?.getD 0).toNat < 128 := by simpa using h2
        refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
        cases h
        fin
  | numd suf =>
    simp only [fieldP]
    cases h1 : take 8 (s.s .inp) with
    | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
    | ok p =>
      obtain ⟨x, b⟩ := p
      simp only [bind, Except.bind]
      cases h2 : byte b with
      | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
      | ok p =>
        obtain ⟨y, c⟩ := p
        refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
        cases h
        fin
  | key =>
    simp only [fieldP]
    cases h1 : take 32 (s.s .inp) with
    | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
    | ok p =>
      obtain ⟨x, b⟩ := p
      refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
      cases h
      fin
  | okey =>
    simp only [fieldP]
    cases h1 : byte (s.s .inp) with
    | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
    | ok p =>
      obtain ⟨x, b⟩ := p
      simp only [bind, Except.bind]
      split
      · rename_i h2
        refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
        cases h
        fin
      · rename_i h2
        split
        · rename_i h3
          cases h4 : take 32 b with
          | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
          | ok p =>
            obtain ⟨y, c⟩ := p
            refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
            cases h
            fin
        · rename_i h3
          exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
  | str =>
    simp only [fieldP]
    cases h1 : take 2 (s.s .inp) with
    | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
    | ok p =>
      obtain ⟨x, b⟩ := p
      simp only [bind, Except.bind]
      cases h2 : take 6 b with
      | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
      | ok p =>
        obtain ⟨z, c⟩ := p
        have hz : (List.isPrefixOf [0,0,0,0,0,0] z) = decide (z = [0,0,0,0,0,0]) := pre_eq (take_len h2)
        simp only []
        split
        · rename_i h3
          have h3 : ¬ z = [0,0,0,0,0,0] := h3
          exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
        · rename_i h3
          have h3 : z = [0,0,0,0,0,0] := by simpa using h3
          cases h4 : take (leVal x) c with
          | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
          | ok p =>
            obtain ⟨y, d⟩ := p
            refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
            cases h
            fin
  | rest =>
    refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
    cases h
    have h1 := take_all (s.s .inp)
    fin
  | enum w ns =>
    simp only [fieldP]
    cases h1 : byte (s.s .inp) with
    | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
    | ok p =>
      obtain ⟨x, b⟩ := p
      simp only [bind, Except.bind]
      cases h2 : take (w-1) b with
      | error e => exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
      | ok p =>
        obtain ⟨z, c⟩ := p
        have hz : (List.isPrefixOf (List.replicate (w-1) 0) z) = decide (z = List.replicate (w-1) 0) :=
          pre_eq (by rw [take_len h2]; simp)
        simp only []
        split
        · rename_i h3
          have h3 : ¬ z = List.replicate (w-1) 0 := h3
          exact ⟨fun _ _ => by bad, fun _ _ h => by cases h⟩
        · rename_i h3
          have hz : (List.isPrefixOf (List.replicate (w-1) 0) z) = true := by rw [hz]; simpa using h3
          clear h3
          let s1 : St := ((((s.setS .inp b).setN .a x.toNat).setS .inp c).setS .t z).say [4]
          have hn := namesC_run ns 0 x.toNat s1 (by simp [s1, St.setN, St.setS, St.say, upd])
          have hr : run (fieldC (.enum w ns)) s = run (namesC ns 0) s1 := by
            have h0 : (s.setS .inp b).setN .a x.toNat = (s.setS .inp b).setN .a x.toNat := rfl
            simp only [fieldC, run_seq, run_op, Op.run, lift, h1]
            have : ((s.setS .inp b).setN .a x.toNat).s .inp = b := by simp [St.setS, St.setN, upd]
            simp only [this, h2]
            have : Cond.eval ((((s.setS .inp b).setN .a x.toNat).setS .inp c).setS .t z) (.pre .t (List.replicate (w-1) 0)) = true := by
              simp [Cond.eval, St.setS, St.setN, upd, hz]
            simp only [need, run_ite, this, ite_true, run_nop]
            rfl
          rw [hr, hn]
          cases h4 : ns[x.toNat]? with
          | none => exact ⟨fun _ _ => ⟨_, rfl⟩, fun _ _ h => by cases h⟩
          | some nm =>
            refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
            cases h
            refine ⟨_, rfl, ?_, ?_, ?_, ?_⟩ <;> simp [s1, St.setN, St.setS, St.say, upd]

theorem fieldsC_run : ∀ (fs : List (Bytes × Kind)) (s : St),
    (∀ e, fieldsP fs (s.s .inp) = .error e → ∃ e', run (fieldsC fs) s = .error e') ∧
    (∀ tx r, fieldsP fs (s.s .inp) = .ok (tx, r) →
      ∃ t, run (fieldsC fs) s = .ok t ∧ t.out = s.out ++ tx ∧ t.s .inp = r ∧
        (∀ x, x ≠ .inp → t.s x = s.s x) ∧ (∀ x, t.n x = s.n x))
  | [], s => by
    refine ⟨fun _ h => (by cases h), fun tx r h => ?_⟩
    cases h
    exact ⟨s, rfl, by simp, rfl, fun _ _ => rfl, fun _ => rfl⟩
  | (lab, k) :: fs, s => by
    obtain ⟨f1, f2⟩ := fieldC_run k (s.say lab)
    have hi : (s.say lab).s .inp = s.s .inp := rfl
    rw [hi] at f1 f2
    simp only [fieldsP]
    cases h1 : fieldP k (s.s .inp) with
    | error e =>
      obtain ⟨e', h2⟩ := f1 e h1
      exact ⟨fun _ _ => ⟨e', by simp only [fieldsC, run_seq, run_op, Op.run, run_scope, h2]⟩, fun _ _ h => by cases h⟩
    | ok p =>
      obtain ⟨tx, r⟩ := p
      obtain ⟨t, h2, o2, i2, p2, n2⟩ := f2 tx r h1
      obtain ⟨g1, g2⟩ := fieldsC_run fs (keep (s.say lab) t)
      have hi : (keep (s.say lab) t).s .inp = r := by simp [keep, upd, i2]
      rw [hi] at g1 g2
      simp only [bind, Except.bind]
      cases h3 : fieldsP fs r with
      | error e =>
        obtain ⟨e', h4⟩ := g1 e h3
        exact ⟨fun _ _ => ⟨e', by simp only [fieldsC, run_seq, run_op, Op.run, run_scope, h2, h4]⟩, fun _ _ h => by cases h⟩
      | ok p =>
        obtain ⟨tx', r'⟩ := p
        obtain ⟨u, h4, o4, i4, s4, n4⟩ := g2 tx' r' h3
        refine ⟨fun _ h => (by cases h), fun _ _ h => ?_⟩
        cases h
        refine ⟨u, by simp only [fieldsC, run_seq, run_op, Op.run, run_scope, h2, h4], ?_, i4, ?_, ?_⟩
        · rw [o4]; simp [keep, o2, St.say]
        · intro x hx; rw [s4 x hx]
          by_cases hp : x = .pay
          · subst hp; simp [keep, upd, p2, St.say]
          · simp [keep, upd, hx, hp, St.say]
        · intro x; rw [n4]
          by_cases hp : x = .tot
          · subst hp; simp [keep, upd, n2, St.say]
          · simp [keep, upd, hp, St.say]

/-- one pattern: it fits in the machine exactly when it fits in the specification, and then writes the same -/
theorem tmplC_run (m : Msg) (t : Tmpl) (i : Ix) (s : St) (c : Ctx m s) (ha : s.s .acc = i.accs) (hd : s.s .dat = i.data) :
    (∀ e, tmplP m t i = .error e → ∃ e', run (tmplC t) s = .error e') ∧
    (∀ x, tmplP m t i = .ok x → run (tmplC t) s = .ok (s.say x)) := by
  unfold tmplP
  split
  · rename_i h1
    have h1 : t.tag.isPrefixOf i.data = false := Bool.eq_false_iff.2 h1
    refine ⟨fun _ _ => ⟨20, ?_⟩, fun _ h => by cases h⟩
    simp [tmplC, run, Cond.eval, need, hd, h1, Op.run]
  · rename_i h1
    have h1 : t.tag.isPrefixOf i.data = true := Decidable.not_not.1 h1
    split
    · rename_i h2
      refine ⟨fun _ _ => ⟨20, ?_⟩, fun _ h => by cases h⟩
      simp [tmplC, run, Cond.eval, need, deny, hd, h1, Op.run, St.setN, upd, ha, h2]
    · rename_i h2
      have hlen : t.tag.length ≤ i.data.length := (List.isPrefixOf_iff_prefix.1 h1).length_le
      have htake : take t.tag.length i.data = .ok (i.data.take t.tag.length, i.data.drop t.tag.length) := by
        simp [take, hlen]
      let s1 : St := ((((s.setN .a i.accs.length).setS .inp i.data).setS .inp (i.data.drop t.tag.length)).setS .t
        (i.data.take t.tag.length)).say t.title
      have hstart : ∀ q, run (.op (.movs .inp .dat) ;; .op (.tkc .t t.tag.length) ;; .op (.txt t.title) ;; q)
          (s.setN .a i.accs.length) = run q s1 := by
        intro q
        have e1 : (s.setN .a i.accs.length).s .dat = i.data := by simpa [St.setN] using hd
        have e2 : ((s.setN .a i.accs.length).setS .inp i.data).s .inp = i.data := by simp [St.setS, upd]
        simp only [run_seq, run_op, Op.run, e1, e2, lift, htake]
        rfl
      have hrun : ∀ q, run (need (.pre .dat t.tag) 20 ;; .op (.len .a .acc) ;; deny (.ltc .a t.accs.length) 20 ;; q) s =
          run q (s.setN .a i.accs.length) := by
        intro q
        have e1 : Cond.eval s (.pre .dat t.tag) = true := by simp [Cond.eval, hd, h1]
        have e2 : Cond.eval (s.setN .a i.accs.length) (.ltc .a t.accs.length) = false := by
          simp [Cond.eval, St.setN, upd]; omega
        simp only [run_seq, need, deny, run_ite, e1, ite_true, run_nop, run_op, Op.run, ha, e2, Bool.false_eq_true, ite_false]
      have hi1 : s1.s .inp = i.data.drop t.tag.length := by simp [s1, St.say, St.setS, upd]
      obtain ⟨g1, g2⟩ := fieldsC_run t.fields s1
      rw [hi1] at g1 g2
      cases h3 : fieldsP t.fields (i.data.drop t.tag.length) with
      | error e =>
        obtain ⟨e', h4⟩ := g1 e h3
        refine ⟨fun _ _ => ⟨e', ?_⟩, fun _ h => by cases h⟩
        rw [tmplC, run_look, hrun, hstart, run_seq, h4]
      | ok p =>
        obtain ⟨tx, r⟩ := p
        obtain ⟨u, h4, o4, i4, s4, n4⟩ := g2 tx r h3
        simp only [bind, Except.bind]
        split
        · rename_i h5
          refine ⟨fun _ _ => ⟨20, ?_⟩, fun _ h => by cases h⟩
          have e1 : Cond.eval u (.empty .inp) = false := by simp [Cond.eval, i4, h5]
          rw [tmplC, run_look, hrun, hstart, run_seq, h4]
          simp only [run_seq, need, run_ite, e1, Bool.false_eq_true, ite_false, run_op, Op.run]
        · rename_i h5
          refine ⟨fun _ h => (by cases h), fun _ h => ?_⟩
          cases h
          have e1 : Cond.eval u (.empty .inp) = true := by simp [Cond.eval, i4] at h5 ⊢; exact h5
          have e2 : u.s .acc = i.accs := by rw [s4 _ (by decide)]; simp [s1, St.say, St.setS, St.setN, upd, ha]
          have c2 : Ctx m (u.setS .inp i.accs) := by
            refine c.of ?_ ?_ ?_ ?_
            · simp [St.setS, n4, s1, St.say, St.setN, upd]
            · simp [St.setS, upd]; rw [s4 _ (by decide)]; simp [s1, St.say, St.setS, St.setN, upd]
            · simp [St.setS, n4, s1, St.say, St.setN, upd]
            · simp [St.setS, upd]; rw [s4 _ (by decide)]; simp [s1, St.say, St.setS, St.setN, upd]
          obtain ⟨w, h6, o6⟩ := acctsC_run m t.accs _ c2
          rw [tmplC, run_look, hrun, hstart, run_seq, h4]
          simp only [run_seq, need, run_ite, e1, ite_true, run_nop, run_op, Op.run, e2, h6]
          have : w.out = s.out ++ (t.title ++ tx ++ acctsText m t.accs i.accs) := by
            rw [o6]; simp [St.setS, upd, o4, s1, St.say, St.setN]
          simp only [this, St.say]

end Reader
