import Reader.RunProof4
/- Part 5: the first pass as a whole. -/
namespace Reader

theorem legacyC_run (s : St) (hv : s.n .v < 128) (ho : s.out = []) (hnt : s.n .nt = 0) (htabs : s.s .tabs = []) :
    let q := (do
      let ((rs, ru, ks, h, is), b) ← bodyP (s.s .inp)
      endP (⟨.legacy, UInt8.ofNat (s.n .v), rs, ru, ks, h, is⟩ : Msg) b)
    (∀ e, q = .error e → run legacyC s = .error e) ∧ (∀ m, q = .ok m → ∃ t, run legacyC s = .ok t ∧ Loaded m t) := by
  simp only [bind, Except.bind]
  obtain ⟨g1, g2⟩ := headC_run (s.setN .ns (s.n .v))
  rw [setN_s] at g1 g2
  have hv8 : (UInt8.ofNat (s.n .v)).toNat = s.n .v := ofNat_toNat (by omega)
  cases h1 : bodyP (s.s .inp) with
  | error e => exact ⟨fun _ h => (by cases h; simp [legacyC, run_seq, run_op, Op.run, g1 e h1]), fun _ h => (by cases h)⟩
  | ok q =>
    obtain ⟨⟨rs, ru, ks, h, is⟩, r⟩ := q
    obtain ⟨t, e, i1, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10⟩ := g2 _ _ _ _ _ _ h1
    obtain ⟨⟨w1, w2, w3, w4, w5⟩, -⟩ := (bodyP_ok _ _ _ _ _ _ _).1 h1
    have hr : run legacyC s = if r = [] then .ok (t.setN .tot (t.n .nk)) else .error 4 := by
      simp only [legacyC, run_seq, run_op, Op.run, e, finC_run]
      simp [i1]
    simp only [endP, hr]
    split
    · refine ⟨fun _ h => (by cases h), fun _ h => ?_⟩
      cases h
      refine ⟨_, rfl, ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩⟩
      · exact ⟨by simp [a3], by simp [a5], w2, by simp [a9 .nt (by decide), hnt, Msg.tabs],
          ⟨[], by simp [a10 .tabs (by decide), htabs, Msg.tabs]⟩, by simp [Msg.tabs]⟩
      · simp [a9 .ns (by decide), hv8]
      · simp [a1]
      · simp [a2]
      · simp [a4]
      · simp [a3, Msg.total, Msg.tabs]
      · simp [a6]
      · simp [a8, ho]
      · exact ⟨by simp [a9 .v (by decide), hv], _, by simp [a7]; rfl⟩
      · exact ⟨w2, w3, by simp only [hv8]; exact hv, w1, w4, w5⟩
    · exact ⟨fun _ h => (by cases h; rfl), fun _ h => (by cases h)⟩

theorem v0C_run (s : St) (hv : s.n .v = 128) (ho : s.out = []) :
    let q := (do
      let (ns, b) ← byte (s.s .inp)
      let ((rs, ru, ks, h, is), b) ← bodyP b
      let (nt, b) ← compact b
      let (ts, b) ← rep tabP nt b
      endP (⟨.v0 ts, ns, rs, ru, ks, h, is⟩ : Msg) b)
    (∀ e, q = .error e → run v0C s = .error e) ∧ (∀ m, q = .ok m → ∃ t, run v0C s = .ok t ∧ Loaded m t) := by
  simp only [bind, Except.bind]
  cases h0 : byte (s.s .inp) with
  | error e => exact ⟨fun _ h => (by cases h; simp [v0C, run_seq, run_op, Op.run, lift, h0]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨ns, b0⟩ := q
  simp only []
  obtain ⟨g1, g2⟩ := headC_run ((s.setS .inp b0).setN .ns ns.toNat)
  rw [setN_s, setS_same] at g1 g2
  have hs : ∀ q, run (.op (.byt .ns) ;; q) s = run q ((s.setS .inp b0).setN .ns ns.toNat) := by
    intro q; simp [run_seq, run_op, Op.run, lift, h0]
  cases h1 : bodyP b0 with
  | error e => exact ⟨fun _ h => (by cases h; rw [v0C, hs, run_seq, g1 e h1]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨⟨rs, ru, ks, h, is⟩, b1⟩ := q
  obtain ⟨t, e, i1, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10⟩ := g2 _ _ _ _ _ _ h1
  obtain ⟨⟨w1, w2, w3, w4, w5⟩, -⟩ := (bodyP_ok _ _ _ _ _ _ _).1 h1
  simp only []
  cases h2 : compact b1 with
  | error e' => exact ⟨fun _ h => (by cases h; rw [v0C, hs, run_seq, e]; simp [run_seq, run_op, Op.run, lift, i1, h2]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨nt, b2⟩ := q
  simp only []
  let s1 : St := (((t.setN .tot ks.length).setS .inp b2).setN .nt nt).setS .tabs b2
  obtain ⟨f1, f2⟩ := loop_rep tabP tabC .j Tab.size tabC_run (by decide) nt 0 s1
  rw [show s1.s .inp = b2 by simp [s1]] at f1 f2
  have hs2 : run v0C s = match turns (run tabC) .j nt 0 s1 with
      | .error e => .error e
      | .ok u => run finC u := by
    rw [v0C, hs, run_seq, e]
    simp [run_seq, run_op, Op.run, lift, i1, h2, run_loop, s1, a3]
    split <;> rename_i hh <;> rw [hh]
  rw [hs2]
  cases h3 : rep tabP nt b2 with
  | error e' => exact ⟨fun _ h => (by cases h; rw [f1 e' h3]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨ts, b3⟩ := q
  obtain ⟨u, e2, i2, n2, o2, x2, y2⟩ := f2 _ _ h3
  obtain ⟨⟨l1, l3⟩, l2⟩ := (rep_lens tabP_lens nt _ _ _).1 h3
  have w6 := ((compact_lens _ _ _).1 h2).1
  simp only [e2, finC_run, i2, endP]
  split
  · refine ⟨fun _ h => (by cases h), fun _ h => ?_⟩
    cases h
    have nn : ∀ x, x ≠ .tot → x ≠ .nt → u.n x = t.n x := fun x h1 h2 => by rw [x2 x h1]; simp [s1, h1, h2]
    have ss : ∀ x, x ≠ .inp → x ≠ .tabs → u.s x = t.s x := fun x h1 h2 => by rw [y2 x h1]; simp [s1, h1, h2]
    refine ⟨u, rfl, ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩⟩
    · exact ⟨by rw [nn _ (by decide) (by decide), a3], by rw [ss _ (by decide) (by decide), a5], w2,
        by rw [x2 _ (by decide)]; simp [s1, Msg.tabs, l1], ⟨b3, by rw [y2 _ (by decide)]; simp [s1, Msg.tabs, l2]⟩, l3⟩
    · rw [nn _ (by decide) (by decide), a9 _ (by decide)]; simp
    · rw [nn _ (by decide) (by decide), a1]
    · rw [nn _ (by decide) (by decide), a2]
    · rw [nn _ (by decide) (by decide), a4]
    · rw [n2]; simp [s1, Msg.total, Msg.tabs]
    · rw [ss _ (by decide) (by decide), a6]
    · rw [o2]; simp [s1, a8, ho]
    · exact ⟨by rw [nn _ (by decide) (by decide), a9 _ (by decide)]; simp [hv], _, by rw [ss _ (by decide) (by decide), a7]⟩
    · exact ⟨w2, w3, w1, w4, w5, by rw [l1]; exact w6, l3⟩
  · exact ⟨fun _ h => (by cases h; rfl), fun _ h => (by cases h)⟩

/-! v1 -/
theorem loopB (n : Nat) : ∀ (k : Nat) (s : St), (s.s .inp).length = 4 * n →
    (∀ e, ixsV1 n (s.s .inp) (s.s .pay) = .error e → turns (run ixB) .i n k s = .error e) ∧
    (∀ is r, ixsV1 n (s.s .inp) (s.s .pay) = .ok (is, r) → ∃ t, turns (run ixB) .i n k s = .ok t ∧ t.s .pay = r ∧
      t.out = s.out ∧ (∀ x, t.n x = s.n x) ∧ (∀ x, x ≠ .inp → x ≠ .pay → t.s x = s.s x)) := by
  induction n with
  | zero =>
    intro k s _
    refine ⟨fun _ h => (by cases h), fun _ _ h => ?_⟩
    cases h
    exact ⟨s, rfl, rfl, rfl, fun _ => rfl, fun _ _ _ => rfl⟩
  | succ n ih =>
    intro k s hl
    match hi : s.s .inp, hl with
    | p :: a :: x :: y :: hs, hl =>
    have hl' : hs.length = 4 * n := by simp [hi] at hl; omega
    have t2 : take 2 (x :: y :: hs) = .ok ([x, y], hs) := by simp [take]
    simp only [ixsV1, byte_cons, t2, turns, bind, Except.bind]
    have hs1 : ∀ q, run (.op (.byt .p) ;; .op (.byt .a) ;; .op (.word .b) ;; .op (.movs .t .inp) ;; .op (.movs .inp .pay) ;; q)
        (s.setN .i k) = run q ((((((((s.setN .i k).setS .inp (a :: x :: y :: hs)).setN .p p.toNat).setS .inp (x :: y :: hs)).setN .a
          a.toNat).setS .inp hs).setN .b (leVal [x, y])).setS .t hs |>.setS .inp (s.s .pay)) := by
      intro q; simp [run_seq, run_op, Op.run, lift, hi, byte_cons, t2]
    cases h1 : take a.toNat (s.s .pay) with
    | error e => exact ⟨fun _ h => (by cases h; rw [ixB, hs1]; simp [run_seq, run_op, Op.run, lift, h1]), fun _ _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨ac, b1⟩ := q
    simp only []
    cases h2 : take (leVal [x, y]) b1 with
    | error e => exact ⟨fun _ h => (by cases h; rw [ixB, hs1]; simp [run_seq, run_op, Op.run, lift, h1, h2]), fun _ _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨d, b2⟩ := q
    simp only []
    have hr : ∃ t, run ixB (s.setN .i k) = .ok t ∧ t.s .inp = hs ∧ t.s .pay = b2 ∧ t.out = s.out ∧ t.n .tot = s.n .tot :=
      ⟨_, by rw [ixB, hs1]; simp [run_seq, run_op, Op.run, lift, h1, h2]; rfl, by simp, by simp, by simp, by simp⟩
    obtain ⟨t, e1, i1, p1, o1, n1⟩ := hr
    obtain ⟨g1, g2⟩ := ih (k+1) (keep s t) (by simp [i1, hl'])
    rw [keep_inp, keep_pay, i1, p1] at g1 g2
    rw [e1]
    simp only []
    cases h3 : ixsV1 n hs b2 with
    | error e => exact ⟨fun _ h => (by cases h; exact g1 e h3), fun _ _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨is, r⟩ := q
    refine ⟨fun _ h => (by cases h), fun _ _ h => ?_⟩
    cases h
    obtain ⟨u, e2, p2, o2, n2, y2⟩ := g2 _ _ h3
    refine ⟨u, e2, p2, by rw [o2]; simpa using o1, fun x => ?_, fun x hx hx' => ?_⟩
    · rw [n2]
      by_cases ht : x = .tot
      · subst ht; simp [n1]
      · simp [ht]
    · rw [y2 x hx hx']; simp [hx, hx']

theorem optC_run (k : Nat) (r : SR) (w : Nat) (s : St) (z : UInt8) (hz : s.n .a = z.toNat) (h0 : s.s r = []) (hr : r ≠ .inp) :
    (∀ e, optP (bit z k) w (s.s .inp) = .error e → run (optC k r w) s = .error e) ∧
    (∀ o b, optP (bit z k) w (s.s .inp) = .ok (o, b) → ∃ t, run (optC k r w) s = .ok t ∧ t.s .inp = b ∧ t.s r = encOpt w o ∧
      t.n = s.n ∧ t.out = s.out ∧ (∀ x, x ≠ .inp → x ≠ r → t.s x = s.s x)) := by
  have hc : Cond.eval s (.bitn .a k) = bit z k := by simp [Cond.eval, hz, bit]
  simp only [optC, run_ite, hc, optP]
  cases hb : bit z k with
  | false =>
    refine ⟨fun _ h => (by cases h), fun _ _ h => ?_⟩
    cases h
    exact ⟨s, rfl, rfl, by simp [h0, encOpt], rfl, rfl, fun _ _ _ => rfl⟩
  | true =>
    simp only [ite_true, bind, Except.bind]
    cases h1 : take w (s.s .inp) with
    | error e => exact ⟨fun _ h => (by cases h; simp [run_op, Op.run, lift, h1]), fun _ _ h => (by cases h)⟩
    | ok q =>
      obtain ⟨x, b⟩ := q
      refine ⟨fun _ h => (by cases h), fun _ _ h => ?_⟩
      cases h
      have hx := take_len h1
      refine ⟨_, by simp [run_op, Op.run, lift, h1]; rfl, by simp [hr.symm], ?_, by simp, by simp, fun y h1 h2 => by simp [h1, h2]⟩
      subst hx; simp [encOpt, leBytes_leVal]

theorem pre3 (z : Bytes) (h : z.length = 3) (s : St) : Cond.eval (s.setS .t z) (.pre .t [0,0,0]) = decide (z = [0,0,0]) := by
  simp only [Cond.eval, setS_same]; exact pre_eq h

theorem v1C_run (s : St) (hv : s.n .v = 129) (ho : s.out = []) (hnt : s.n .nt = 0) (htabs : s.s .tabs = [])
    (z1 : s.s .fee = []) (z2 : s.s .uni = []) (z3 : s.s .loa = []) (z4 : s.s .hea = []) :
    let q := (do
      let (m, b) ← v1P (s.s .inp)
      endP m b)
    (∀ e, q = .error e → run v1C s = .error e) ∧ (∀ m, q = .ok m → ∃ t, run v1C s = .ok t ∧ Loaded m t) := by
  simp only [v1P, bind, Except.bind]
  cases h1 : byte (s.s .inp) with
  | error e => exact ⟨fun _ h => (by cases h; simp [v1C, run_seq, run_op, Op.run, lift, h1]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨ns, b1⟩ := q
  simp only []
  cases h2 : byte b1 with
  | error e => exact ⟨fun _ h => (by cases h; simp [v1C, run_seq, run_op, Op.run, lift, h1, h2]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨rs, b2⟩ := q
  simp only []
  cases h3 : byte b2 with
  | error e => exact ⟨fun _ h => (by cases h; simp [v1C, run_seq, run_op, Op.run, lift, h1, h2, h3]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨ru, b3⟩ := q
  simp only []
  cases h4 : byte b3 with
  | error e => exact ⟨fun _ h => (by cases h; simp [v1C, run_seq, run_op, Op.run, lift, h1, h2, h3, h4]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨z, b4⟩ := q
  simp only []
  cases h5 : take 3 b4 with
  | error e => exact ⟨fun _ h => (by cases h; simp [v1C, run_seq, run_op, Op.run, lift, h1, h2, h3, h4, h5]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨zz, b5⟩ := q
  simp only []
  let s1 : St := ((((((((s.setS .inp b1).setN .ns ns.toNat).setS .inp b2).setN .rs rs.toNat).setS .inp b3).setN .ru ru.toNat).setS
    .inp b4).setN .a z.toNat).setS .inp b5 |>.setS .t zz
  have hs1 : ∀ q, run (.op (.byt .ns) ;; .op (.byt .rs) ;; .op (.byt .ru) ;; .op (.byt .a) ;; .op (.tkc .t 3) ;; q) s = run q s1 := by
    intro q; simp [run_seq, run_op, Op.run, lift, h1, h2, h3, h4, h5, s1]
  have c1 : Cond.eval s1 (.pre .t [0,0,0]) = decide (zz = [0,0,0]) := pre3 zz (take_len h5) _
  have c2 : Cond.eval s1 (.ltc .a 32) = decide (z.toNat < 32) := by simp [Cond.eval, s1]
  have c3 : Cond.eval s1 (.bitn .a 0) = bit z 0 := by simp [Cond.eval, s1, bit]
  have c4 : Cond.eval s1 (.bitn .a 1) = bit z 1 := by simp [Cond.eval, s1, bit]
  have hs2 : ∀ q, run (need (.pre .t [0,0,0]) 8 ;; need (.ltc .a 32) 8 ;;
      .ite (.bitn .a 0) (need (.bitn .a 1) 8) (deny (.bitn .a 1) 8) ;; q) s1 =
      if zz ≠ [0, 0, 0] ∨ ¬ z.toNat < 32 ∨ bit z 0 ≠ bit z 1 then .error 8 else run q s1 := by
    intro q
    simp only [run_seq, need, deny, run_ite, c1, c2, c3, c4, run_nop, run_op, Op.run]
    by_cases d1 : zz = [0,0,0] <;> by_cases d2 : z.toNat < 32 <;> cases d3 : bit z 0 <;> cases d4 : bit z 1 <;>
      simp [d1, d2, d3, d4, c1, c2, c3, c4]
  rw [v1C, hs1, hs2]
  by_cases hbits : zz ≠ [0, 0, 0] ∨ ¬ z.toNat < 32 ∨ bit z 0 ≠ bit z 1
  · rw [ite_eq_left hbits, ite_eq_left hbits]
    exact ⟨fun _ h => (by cases h; rfl), fun _ h => (by cases h)⟩
  · rw [ite_eq_right hbits, ite_eq_right hbits]
    simp only [not_or, Decidable.not_not] at hbits
    obtain ⟨-, k1, k2⟩ := hbits
    cases h6 : take 32 b5 with
    | error e => exact ⟨fun _ h => (by cases h; simp [run_seq, run_op, Op.run, lift, h6, s1]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨hh, b6⟩ := q
    simp only []
    cases h7 : byte b6 with
    | error e => exact ⟨fun _ h => (by cases h; simp [run_seq, run_op, Op.run, lift, h6, h7, s1]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨ni, b7⟩ := q
    simp only []
    cases h8 : byte b7 with
    | error e => exact ⟨fun _ h => (by cases h; simp [run_seq, run_op, Op.run, lift, h6, h7, h8, s1]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨nk, b8⟩ := q
    simp only []
    cases h9 : rep (take 32) nk.toNat b8 with
    | error e =>
      have h9 := (keys_flat nk.toNat b8).1 e h9
      exact ⟨fun _ h => (by cases h; simp [run_seq, run_op, Op.run, lift, h6, h7, h8, h9, s1]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨ks, b9⟩ := q
    have hks := ((keys_lens _ _ _ _).1 h9).1
    have h9 := (keys_flat nk.toNat b8).2 _ _ h9
    simp only []
    let s2 : St := (((((((s1.setS .inp b6).setS .hash hh).setS .inp b7).setN .ni ni.toNat).setS .inp b8).setN .nk nk.toNat).setS
      .inp b9).setS .keys ks.flatten |>.setN .tot nk.toNat
    have hs3 : ∀ q, run (.op (.tkc .hash 32) ;; .op (.byt .ni) ;; .op (.byt .nk) ;; .op (.tk .keys .nk 32) ;; .op (.movn .tot .nk) ;; q) s1 =
        run q s2 := by
      intro q; simp [run_seq, run_op, Op.run, lift, h6, h7, h8, h9, s1, s2]
    rw [hs3]
    have za : s2.n .a = z.toNat := by simp [s2, s1]
    obtain ⟨o1, o2⟩ := optC_run 0 .fee 8 s2 z za (by simp [s2, s1, z1]) (by decide)
    rw [show s2.s .inp = b9 by simp [s2]] at o1 o2
    cases g1 : optP (bit z 0) 8 b9 with
    | error e => exact ⟨fun _ h => (by cases h; rw [run_seq, o1 e g1]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨fee, c1'⟩ := q
    obtain ⟨t1, e1, i1, r1, n1, u1, f1⟩ := o2 _ _ g1
    simp only []
    rw [run_seq, e1]; simp only []
    obtain ⟨o1, o2⟩ := optC_run 2 .uni 4 t1 z (by rw [n1, za]) (by rw [f1 _ (by decide) (by decide)]; simp [s2, s1, z2]) (by decide)
    rw [i1] at o1 o2
    cases g2 : optP (bit z 2) 4 c1' with
    | error e => exact ⟨fun _ h => (by cases h; rw [run_seq, o1 e g2]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨uni, c2'⟩ := q
    obtain ⟨t2, e2, i2, r2, n2, u2, f2⟩ := o2 _ _ g2
    simp only []
    rw [run_seq, e2]; simp only []
    obtain ⟨o1, o2⟩ := optC_run 3 .loa 4 t2 z (by rw [n2, n1, za])
      (by rw [f2 _ (by decide) (by decide), f1 _ (by decide) (by decide)]; simp [s2, s1, z3]) (by decide)
    rw [i2] at o1 o2
    cases g3 : optP (bit z 3) 4 c2' with
    | error e => exact ⟨fun _ h => (by cases h; rw [run_seq, o1 e g3]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨loa, c3'⟩ := q
    obtain ⟨t3, e3, i3, r3, n3, u3, f3⟩ := o2 _ _ g3
    simp only []
    rw [run_seq, e3]; simp only []
    obtain ⟨o1, o2⟩ := optC_run 4 .hea 4 t3 z (by rw [n3, n2, n1, za])
      (by rw [f3 _ (by decide) (by decide), f2 _ (by decide) (by decide), f1 _ (by decide) (by decide)]; simp [s2, s1, z4]) (by decide)
    rw [i3] at o1 o2
    cases g4 : optP (bit z 4) 4 c3' with
    | error e => exact ⟨fun _ h => (by cases h; rw [run_seq, o1 e g4]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨hea, c4'⟩ := q
    obtain ⟨t4, e4, i4, r4, n4, u4, f4⟩ := o2 _ _ g4
    simp only []
    rw [run_seq, e4]; simp only []
    have nn : t4.n = s2.n := by rw [n4, n3, n2, n1]
    have hni : t4.n .ni = ni.toNat := by rw [nn]; simp [s2]
    cases h10 : take (4 * ni.toNat) c4' with
    | error e => exact ⟨fun _ h => (by cases h; simp [run_seq, run_op, Op.run, lift, i4, hni, h10]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨hs, pay⟩ := q
    simp only []
    let s3 : St := ((((t4.setS .inp pay).setS .ixs hs).setS .pay pay).setS .pay0 pay).setS .inp hs
    have hs4 : run (.op (.tk .ixs .ni 4) ;; .op (.movs .pay .inp) ;; .op (.movs .pay0 .inp) ;; .op (.movs .inp .ixs) ;;
        .loop .ni .i ixB ;; .op (.movs .inp .pay) ;; finC) t4 = match turns (run ixB) .i ni.toNat 0 s3 with
          | .error e => .error e
          | .ok t => run finC (t.setS .inp (t.s .pay)) := by
      simp [run_seq, run_op, Op.run, lift, i4, hni, h10, run_loop, s3]
      split <;> rename_i hh <;> rw [hh]
    rw [hs4]
    have hl := take_len h10
    obtain ⟨l1, l2⟩ := loopB ni.toNat 0 s3 (by simp [s3, hl])
    rw [show s3.s .inp = hs by simp [s3], show s3.s .pay = pay by simp [s3]] at l1 l2
    cases h11 : ixsV1 ni.toNat hs pay with
    | error e => exact ⟨fun _ h => (by cases h; rw [l1 e h11]), fun _ h => (by cases h)⟩
    | ok q =>
    obtain ⟨is, r⟩ := q
    obtain ⟨t, e5, p5, o5, n5, y5⟩ := l2 _ _ h11
    obtain ⟨⟨w1, w2⟩, w3, w4⟩ := (ixsV1_lens _ _ _ _ _ hl).1 h11
    rw [e5]
    simp only [finC_run, setS_same, p5, endP]
    split
    · rename_i hr
      subst hr
      refine ⟨fun _ h => (by cases h), fun _ h => ?_⟩
      cases h
      have ss : ∀ x, x ≠ .inp → x ≠ .pay → x ≠ .ixs → x ≠ .pay0 → x ≠ .fee → x ≠ .uni → x ≠ .loa → x ≠ .hea →
          (t.setS .inp []).s x = s2.s x := by
        intro x a1 a2 a3 a4 a5 a6 a7 a8
        rw [setS_ne _ _ _ _ a1, y5 x a1 a2]
        simp only [s3]
        rw [setS_ne _ _ _ _ a1, setS_ne _ _ _ _ a4, setS_ne _ _ _ _ a2, setS_ne _ _ _ _ a3, setS_ne _ _ _ _ a1,
          f4 x a1 a8, f3 x a1 a7, f2 x a1 a6, f1 x a1 a5]
      have ns' : ∀ x, (t.setS .inp []).n x = s2.n x := by
        intro x; rw [setS_n, n5]; simp only [s3, setS_n, nn]
      have hk := nk.toNat_lt
      have hnn := ni.toNat_lt
      obtain ⟨-, fit1⟩ := ((optP_lens _ _ _ _ _).1 g1).1
      obtain ⟨-, fit2⟩ := ((optP_lens _ _ _ _ _).1 g2).1
      obtain ⟨-, fit3⟩ := ((optP_lens _ _ _ _ _).1 g3).1
      obtain ⟨-, fit4⟩ := ((optP_lens _ _ _ _ _).1 g4).1
      refine ⟨_, rfl, ⟨?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩⟩
      · refine ⟨?_, ?_, hks.2, ?_, ⟨[], ?_⟩, by simp [Msg.tabs]⟩
        · rw [ns']; simp [s2, hks.1]
        · rw [ss] <;> first | decide | simp [s2]
        · rw [ns']; simp [s2, s1, hnt, Msg.tabs]
        · rw [ss] <;> first | decide | simp [s2, s1, htabs, Msg.tabs]
      · rw [ns']; simp [s2, s1]
      · rw [ns']; simp [s2, s1]
      · rw [ns']; simp [s2, s1]
      · rw [ns']; simp [s2, w1]
      · rw [ns']; simp [s2, Msg.total, Msg.tabs, hks.1]
      · rw [ss] <;> first | decide | simp [s2]
      · rw [setS_out, o5]; simp only [s3, setS_out]; rw [u4, u3, u2, u1]; simp [s2, s1, ho]
      · refine ⟨by rw [ns']; simp [s2, s1, hv], ?_, ?_, ?_, ?_, ?_, ?_⟩
        · rw [setS_ne _ _ _ _ (by decide), y5 _ (by decide) (by decide)]; simp [s3, w3]
        · rw [setS_ne _ _ _ _ (by decide), y5 _ (by decide) (by decide)]; simp [s3, w4]
        · rw [setS_ne _ _ _ _ (by decide), y5 _ (by decide) (by decide)]; simp [s3]
          rw [f4 _ (by decide) (by decide), f3 _ (by decide) (by decide), f2 _ (by decide) (by decide), r1]
        · rw [setS_ne _ _ _ _ (by decide), y5 _ (by decide) (by decide)]; simp [s3]
          rw [f4 _ (by decide) (by decide), f3 _ (by decide) (by decide), r2]
        · rw [setS_ne _ _ _ _ (by decide), y5 _ (by decide) (by decide)]; simp [s3]
          rw [f4 _ (by decide) (by decide), r3]
        · rw [setS_ne _ _ _ _ (by decide), y5 _ (by decide) (by decide)]; simp [s3]
          rw [r4]
      · exact ⟨hks.2, take_len h6, by simp only [hks.1]; omega, by simp only [w1]; omega, w2, fit1, fit2, fit3, fit4⟩
    · exact ⟨fun _ h => (by cases h; rfl), fun _ h => (by cases h)⟩

theorem formC_run (s : St) (ho : s.out = []) (hnt : s.n .nt = 0) (htabs : s.s .tabs = [])
    (z1 : s.s .fee = []) (z2 : s.s .uni = []) (z3 : s.s .loa = []) (z4 : s.s .hea = []) :
    (∀ e, decode (s.s .inp) = .error e → run formC s = .error e) ∧
    (∀ m, decode (s.s .inp) = .ok m → ∃ t, run formC s = .ok t ∧ Loaded m t) := by
  simp only [decode]
  cases h1 : byte (s.s .inp) with
  | error e => exact ⟨fun _ h => (by cases h; simp [formC, run_seq, run_op, Op.run, lift, h1]), fun _ h => (by cases h)⟩
  | ok q =>
  obtain ⟨v, b⟩ := q
  have hb : ∀ {β : Type} (f : UInt8 × Bytes → Except Nat β), ((Except.ok (v, b) : Res UInt8) >>= f) = f (v, b) := fun f => rfl
  simp only [hb]
  let s1 := (s.setS .inp b).setN .v v.toNat
  have hs : ∀ q, run (.op (.byt .v) ;; q) s = run q s1 := by
    intro q; simp [run_seq, run_op, Op.run, lift, h1, s1]
  have hv : s1.n .v = v.toNat := by simp [s1]
  have hi : s1.s .inp = b := by simp [s1]
  rw [formC, hs]
  simp only [run_ite, Cond.eval, hv, decide_eq_true_eq]
  split
  · rename_i h2
    have := legacyC_run s1 (by rw [hv]; exact h2) (by simp [s1, ho]) (by simp [s1, hnt]) (by simp [s1, htabs])
    rw [hi, hv, UInt8.ofNat_toNat] at this
    exact this
  · split
    · rename_i h2
      have := v0C_run s1 (by rw [hv]; exact h2) (by simp [s1, ho])
      rw [hi] at this
      exact this
    · split
      · rename_i h2
        have := v1C_run s1 (by rw [hv]; exact h2) (by simp [s1, ho]) (by simp [s1, hnt]) (by simp [s1, htabs])
          (by simp [s1, z1]) (by simp [s1, z2]) (by simp [s1, z3]) (by simp [s1, z4])
        rw [hi] at this
        exact this
      · exact ⟨fun _ h => (by cases h; rfl), fun _ h => (by cases h)⟩

end Reader
