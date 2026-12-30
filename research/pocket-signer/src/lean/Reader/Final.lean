import Reader.RunProof5
/- Part 6: rules, words, and the theorem about the whole program. -/
namespace Reader

theorem Loaded.of {m : Msg} {s t : St} (l : Loaded m s) (h1 : ∀ x, t.n x = s.n x)
    (h2 : ∀ x, x ≠ .inp → x ≠ .pay → t.s x = s.s x) (h3 : t.out = s.out) : Loaded m t := by
  obtain ⟨c, a1, a2, a3, a4, a5, a6, a7, a8, a9⟩ := l
  refine ⟨c.of (h1 _) (h2 _ (by decide) (by decide)) (h1 _) (h2 _ (by decide) (by decide)), by rw [h1, a1], by rw [h1, a2],
    by rw [h1, a3], by rw [h1, a4], by rw [h1, a5], by rw [h2 _ (by decide) (by decide), a6], by rw [h3, a7], ?_, a9⟩
  split at a8
  · rename_i h; simp only [h, h1, h2 .ixs (by decide) (by decide)]; exact a8
  · rename_i h; simp only [h, h1, h2 .ixs (by decide) (by decide)]; exact a8
  · rename_i h
    simp only [h, h1, h2 .ixs (by decide) (by decide), h2 .pay0 (by decide) (by decide), h2 .fee (by decide) (by decide),
      h2 .uni (by decide) (by decide), h2 .loa (by decide) (by decide), h2 .hea (by decide) (by decide)]
    exact a8

theorem ixOk_of_shape {m : Msg} (h : Shape m) : ∀ i ∈ m.ixs, IxOk m i := by
  intro i hi
  obtain ⟨-, -, h⟩ := h
  unfold IxOk
  split at h <;> rename_i he <;> simp only [he]
  · exact h.2.2.2 i hi
  · exact h.2.2.1 i hi
  · exact h.2.2.1 i hi

/-- the cursors set to the first instruction -/
def cur (s : St) : St := (s.setS .inp (s.s .ixs)).setS .pay (s.s .pay0)

theorem at_start {m : Msg} {s : St} (l : Loaded m s) : At m m.ixs (cur s) := by
  have h := l.src
  unfold At cur
  split at h <;> rename_i he <;> simp only [he]
  · obtain ⟨h1, r, h2⟩ := h
    exact ⟨by simp only [setS_n]; omega, r, by simp [h2]⟩
  · obtain ⟨h1, r, h2⟩ := h
    exact ⟨by simp only [setS_n]; omega, r, by simp [h2]⟩
  · obtain ⟨h1, h2, h3, -⟩ := h
    exact ⟨h1, by simp [h2], by simp [h3]⟩

theorem checkC_run (m : Msg) (s : St) (l : Loaded m s) :
    (∀ e, check m = .error e → run checkC s = .error e) ∧
    (check m = .ok () → ∃ t, run checkC s = .ok t ∧ Loaded m t) := by
  let s1 : St := (s.setN .a m.ns.toNat).setN .a (m.ns.toNat + m.ru.toNat)
  have l1 : ∀ x, x ≠ .a → s1.n x = s.n x := fun x h => by simp [s1, h]
  have e0 : ∀ q, run (.op (.movn .a .ns) ;; .op (.addn .a .ru) ;; q) s = run q s1 := by
    intro q; simp [run_seq, run_op, Op.run, l.ns, l.ru, s1]
  have c1 : Cond.eval s1 (.le .a .nk) = decide (m.ns.toNat + m.ru.toNat ≤ m.keys.length) := by
    simp [Cond.eval, s1, l.ctx.nk]
  have c2 : Cond.eval s1 (.le .ns .rs) = decide (m.ns.toNat ≤ m.rs.toNat) := by simp [Cond.eval, s1, l.ns, l.rs]
  have c3 : Cond.eval s1 (.ltc .tot 257) = decide (m.total < 257) := by simp [Cond.eval, s1, l.tot]
  have L1 : Loaded m s1 := by
    obtain ⟨c, a1, a2, a3, a4, a5, a6, a7, a8, a9⟩ := l
    exact ⟨c.of (l1 _ (by decide)) rfl (l1 _ (by decide)) rfl, by rw [l1 _ (by decide), a1], by rw [l1 _ (by decide), a2],
      by rw [l1 _ (by decide), a3], by rw [l1 _ (by decide), a4], by rw [l1 _ (by decide), a5], a6, a7,
      by simp only [l1 .v (by decide)]; exact a8, a9⟩
  obtain ⟨g1, g2⟩ := checkLoop m m.ixs 0 (cur s1) (at_start L1) (ixOk_of_shape l.shape)
  rw [show (cur s1).n .nk = m.keys.length from L1.ctx.nk, show (cur s1).n .tot = m.total from L1.tot] at g1 g2
  have e1 : run checkC s = if m.keys.length < m.ns.toNat + m.ru.toNat ∨ m.ns.toNat ≤ m.rs.toNat then .error 5 else
      if 256 < m.total then .error 11 else
        turns (run (rdIx ;; deny (.eqc .p 0) 6 ;; deny (.le .nk .p) 6 ;; need (.all .acc .tot) 7)) .i m.ixs.length 0 (cur s1) := by
    rw [checkC, e0]
    simp only [run_seq, need, deny, run_ite]
    by_cases d1 : m.ns.toNat + m.ru.toNat ≤ m.keys.length
    · by_cases d2 : m.ns.toNat ≤ m.rs.toNat
      · simp [c1, c2, d1, d2, run_nop, run_op, Op.run]
      · have d1' : ¬ m.keys.length < m.ns.toNat + m.ru.toNat := by omega
        by_cases d3 : m.total < 257
        · have d3' : ¬ 256 < m.total := by omega
          have hn : s1.n .ni = m.ixs.length := L1.ni
          simp only [c1, c2, c3, d1, d2, d3, d1', d3', run_nop, run_op, run_loop, Op.run, decide_true, decide_false, ite_true, ite_false,
            Bool.false_eq_true, or_self, setS_n, hn, setS_ne _ _ _ _ (by decide : SR.pay0 ≠ SR.inp)]
          rfl
        · have d3' : 256 < m.total := by omega
          simp [c1, c2, c3, d1, d2, d3, d1', d3', run_nop, run_op, Op.run]
    · have d1' : m.keys.length < m.ns.toNat + m.ru.toNat := by omega
      simp [c1, d1, d1', run_op, Op.run]
  rw [e1]
  unfold check
  split
  · exact ⟨fun _ h => (by cases h; rfl), fun h => (by cases h)⟩
  · split
    · exact ⟨fun _ h => (by cases h; rfl), fun h => (by cases h)⟩
    · refine ⟨g1, fun h => ?_⟩
      obtain ⟨t, h1, h2, h3, h4⟩ := g2 h
      exact ⟨t, h1, L1.of (fun x => by rw [h3]; rfl) (fun x hx hx' => by rw [h4 x hx hx']; simp [cur, hx, hx']) (by rw [h2]; rfl)⟩

/-! the words -/
theorem entries_loop : ∀ (l : Bytes) (k : Nat) (s : St), s.s .inp = l →
    ∃ t, turns (run (.op (.byt .a) ;; .op (.decn .a) ;; .op (.txt [0x20]))) .i l.length k s = .ok t ∧ t.out = s.out ++ entries l
  | [], k, s, _ => ⟨s, rfl, by simp [entries]⟩
  | a :: l, k, s, h => by
    let s1 : St := ((((s.setN .i k).setS .inp l).setN .a a.toNat).say (dec 0 a.toNat)).say [0x20]
    have e1 : run (.op (.byt .a) ;; .op (.decn .a) ;; .op (.txt [0x20])) (s.setN .i k) = .ok s1 := by
      simp [run_seq, run_op, Op.run, lift, h, byte_cons, s1]
    obtain ⟨t, e2, o2⟩ := entries_loop l (k+1) (keep s s1) (by simp [s1])
    exact ⟨t, by simp only [List.length_cons, turns, e1, e2], by rw [o2]; simp [s1, entries]⟩

theorem entriesC_run (r : SR) (n : NR) (s : St) (h : s.n n = (s.s r).length) :
    run (entriesC r n) s = .ok (s.say (entries (s.s r))) := by
  obtain ⟨t, e, o⟩ := entries_loop (s.s r) 0 (s.setS .inp (s.s r)) (by simp)
  simp only [entriesC, run_look, run_seq, run_op, Op.run, run_loop, setS_n, h, e, o]
  rfl

theorem tabs_loop : ∀ (ts : List Tab) (r : Bytes) (k : Nat) (s : St), (∀ t ∈ ts, TabFits t) →
    s.s .inp = (ts.map encTab).flatten ++ r →
    ∃ t, turns (run tabTextC) .j ts.length k s = .ok t ∧ t.out = s.out ++ showTabs k ts
  | [], r, k, s, _, _ => ⟨s, rfl, by simp [showTabs]⟩
  | tb :: ts, r, k, s, hf, hi => by
    simp only [List.map_cons, List.flatten_cons, List.append_assoc] at hi
    obtain ⟨t, e1, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, -⟩ := rdTab_run (s.setN .j k) tb _ (hf tb (by simp)) hi
    have hj : t.n .j = k := by rw [a9]; simp
    let s1 : St := (((((t.say (T "\x01LOOKUP TABLE ")).setN .j (k+1)).say (dec 0 (k+1))).say [5]).say (b58 tb.key)).say
      (T "\x03WRITABLE ENTRIES\x04")
    have e2 := entriesC_run .t .a s1 (by simp [s1, a1, a2])
    rw [show s1.s .t = tb.wr by simp [s1, a1]] at e2
    let s2 : St := (s1.say (entries tb.wr)).say (T "\x03READ-ONLY ENTRIES\x04")
    have e3 := entriesC_run .u .b s2 (by simp [s2, s1, a3, a4])
    rw [show s2.s .u = tb.ro by simp [s2, s1, a3]] at e3
    have e4 : run tabTextC (s.setN .j k) = .ok (s2.say (entries tb.ro)) := by
      have : ∀ q, run (.op (.txt (T "\x01LOOKUP TABLE ")) ;; .op (.addc .j 1) ;; .op (.decn .j) ;; .op (.txt [5]) ;; .op (.b58s .hea) ;;
          .op (.txt (T "\x03WRITABLE ENTRIES\x04")) ;; q) t = run q s1 := by
        intro q; simp [run_seq, run_op, Op.run, hj, a5, s1]
      rw [tabTextC, run_seq, e1]
      simp only []
      rw [this, run_seq, e2]
      simp only []
      rw [run_seq, run_op]
      simp only [Op.run]
      exact e3
    obtain ⟨u, e5, o5⟩ := tabs_loop ts r (k+1) (keep s (s2.say (entries tb.ro))) (fun x hx => hf x (by simp [hx]))
      (by simp [s2, s1, a6])
    refine ⟨u, by simp only [List.length_cons, turns, e4, e5], ?_⟩
    rw [o5]; simp [s2, s1, a10, showTabs]

theorem keyC_run (s : St) (k r : Bytes) (h : k.length = 32) (hi : s.s .inp = k ++ r) :
    ∃ t, run keyC s = .ok t ∧ t.s .inp = r ∧ t.s .pay = s.s .pay ∧ t.n .tot = s.n .tot ∧
      t.out = s.out ++ (T "\x03KEY " ++ dec 0 (s.n .j) ++ role (s.n .ns) (s.n .rs) (s.n .ru) (s.n .nk) (s.n .j) ++ 5 :: b58 k) := by
  let s1 : St := (((((s.setS .inp r).setS .t k).say (T "\x03KEY ")).say (dec 0 (s.n .j))).setN .a (s.n .j)).setN .a (s.n .j + 1)
  have e1 : ∀ q, run (.op (.tkc .t 32) ;; .op (.txt (T "\x03KEY ")) ;; .op (.decn .j) ;; .op (.movn .a .j) ;; .op (.addc .a 1) ;; q) s =
      run q s1 := by
    intro q; simp [run_seq, run_op, Op.run, lift, hi, take_app h, s1]
  have c1 : Cond.eval s1 (.le .a .ns) = decide (s.n .j < s.n .ns) := by simp [Cond.eval, s1, Nat.lt_iff_add_one_le]
  rw [keyC, e1]
  simp only [run_seq, run_ite, c1, role]
  by_cases h1 : s.n .j < s.n .ns
  · let s2 := s1.setN .a (s.n .j + 1 + s.n .rs)
    have c2 : Cond.eval s2 (.le .a .ns) = decide (s.n .j + s.n .rs < s.n .ns) := by
      simp only [Cond.eval, s2, s1, setN_same, ne_eq, reduceCtorEq, not_false_eq_true, setN_ne, say_n, setS_n]
      congr 1; apply propext; omega
    have : run (.op (.addn .a .rs)) s1 = .ok s2 := by simp [run_op, Op.run, s1, s2]
    simp only [h1, decide_true, ite_true, this, c2]
    by_cases h2 : s.n .j + s.n .rs < s.n .ns
    · refine ⟨_, by simp only [h2, decide_true, ite_true, run_op, Op.run]; rfl, ?_, ?_, ?_, ?_⟩ <;> simp [s2, s1, h2]
    · refine ⟨_, by simp only [h2, decide_false, ite_false, Bool.false_eq_true, run_op, Op.run]; rfl, ?_, ?_, ?_, ?_⟩ <;> simp [s2, s1, h2]
  · let s2 := s1.setN .a (s.n .j + 1 + s.n .ru)
    have c2 : Cond.eval s2 (.le .a .nk) = decide (s.n .j + s.n .ru < s.n .nk) := by
      simp only [Cond.eval, s2, s1, setN_same, ne_eq, reduceCtorEq, not_false_eq_true, setN_ne, say_n, setS_n]
      congr 1; apply propext; omega
    have : run (.op (.addn .a .ru)) s1 = .ok s2 := by simp [run_op, Op.run, s1, s2]
    simp only [h1, decide_false, ite_false, Bool.false_eq_true, this, c2]
    by_cases h2 : s.n .j + s.n .ru < s.n .nk
    · refine ⟨_, by simp only [h2, decide_true, ite_true, run_op, Op.run]; rfl, ?_, ?_, ?_, ?_⟩ <;> simp [s2, s1, h2]
    · refine ⟨_, by simp only [h2, decide_false, ite_false, Bool.false_eq_true, run_op, Op.run]; rfl, ?_, ?_, ?_, ?_⟩ <;> simp [s2, s1, h2]

theorem keys_loop : ∀ (ks : List Bytes) (k : Nat) (s : St), (∀ x ∈ ks, x.length = 32) → s.s .inp = ks.flatten →
    ∃ t, turns (run keyC) .j ks.length k s = .ok t ∧
      t.out = s.out ++ showKeys (s.n .ns) (s.n .rs) (s.n .ru) (s.n .nk) k ks ∧ (∀ x, t.n x = s.n x) ∧
      (∀ x, x ≠ .inp → t.s x = s.s x)
  | [], k, s, _, _ => ⟨s, rfl, by simp [showKeys], fun _ => rfl, fun _ _ => rfl⟩
  | key :: ks, k, s, h, hi => by
    obtain ⟨t, e1, i1, p1, n1, o1⟩ := keyC_run (s.setN .j k) key ks.flatten (h key (by simp)) (by simpa using hi)
    obtain ⟨u, e2, o2, n2, s2⟩ := keys_loop ks (k+1) (keep s t) (fun x hx => h x (by simp [hx])) (by simp [i1])
    refine ⟨u, by simp only [List.length_cons, turns, e1, e2], ?_, fun x => ?_, fun x hx => ?_⟩
    · rw [o2]; simp [o1, showKeys]
    · rw [n2]
      by_cases ht : x = .tot
      · subst ht; simp [n1]
      · simp [ht]
    · rw [s2 x hx]
      by_cases hp : x = .pay
      · subst hp; simp [p1]
      · simp [hx, hp]

theorem optTextC_run (r : SR) (lab : Bytes) (d w : Nat) (suf : Bytes) (o : Option Nat) (s : St) (h : s.s r = encOpt (w+1) o)
    (hf : optFits (w+1) o) : run (optTextC r lab d suf) s = .ok (s.say (optText lab d suf o)) := by
  cases o with
  | none =>
    have hc : Cond.eval s (.empty r) = true := by simp [Cond.eval, h, encOpt]
    simp [optTextC, run_ite, hc, run_nop, optText, St.say]
  | some n =>
    have hc : Cond.eval s (.empty r) = false := by simp [Cond.eval, h, encOpt, leBytes]
    simp only [optTextC, run_ite, hc, Bool.false_eq_true, ite_false, run_seq, run_op, Op.run, say_s, h, encOpt,
      leVal_leBytes _ _ hf]
    simp [St.say, optText]

theorem confC_run (m : Msg) (s : St) (l : Loaded m s) (s' : St) (h1 : s'.n .v = s.n .v) (h2 : ∀ x, x ≠ .t → s'.s x = s.s x) :
    run confC s' = .ok (s'.say (confText m)) := by
  have h := l.src
  have hs := l.shape.2.2
  unfold confText
  split at h <;> rename_i he <;> simp only [he]
  · have hc : Cond.eval s' (.eqc .v 129) = false := by simp [Cond.eval, h1]; omega
    simp [confC, run_ite, hc, run_nop, St.say]
  · have hc : Cond.eval s' (.eqc .v 129) = false := by simp [Cond.eval, h1]; omega
    simp [confC, run_ite, hc, run_nop, St.say]
  · rename_i c
    simp only [he] at hs
    obtain ⟨-, -, -, f1, f2, f3, f4⟩ := hs
    obtain ⟨h0, -, -, z1, z2, z3, z4⟩ := h
    have hc : Cond.eval s' (.eqc .v 129) = true := by simp [Cond.eval, h1, h0]
    simp only [confC, run_ite, hc, ite_true, run_seq]
    rw [optTextC_run .fee _ 9 7 _ c.fee s' (by rw [h2 _ (by decide), z1]) f1]
    simp only []
    rw [optTextC_run .uni _ 0 3 _ c.unit _ (by rw [say_s, h2 _ (by decide), z2]) f2]
    simp only []
    rw [optTextC_run .loa _ 0 3 _ c.load _ (by rw [say_s, say_s, h2 _ (by decide), z3]) f3]
    simp only []
    rw [optTextC_run .hea _ 0 3 _ c.heap _ (by rw [say_s, say_s, say_s, h2 _ (by decide), z4]) f4]
    simp [St.say]

theorem showC_run (gs : List Group) (m : Msg) (s : St) (l : Loaded m s) (hr : Rules m) :
    ∃ t, run (showC gs) s = .ok t ∧ t.out = showMsg gs m := by
  -- head
  have hA : run (.ite (.ltc .v 128) (.op (.txt (T "\x01LEGACY TRANSACTION")))
      (.ite (.eqc .v 128) (.op (.txt (T "\x01V0 TRANSACTION"))) (.op (.txt (T "\x01V1 TRANSACTION"))))) s =
      .ok (s.say (headText m)) := by
    have h := l.src
    unfold headText
    split at h <;> rename_i he <;> simp only [he]
    · simp [run_ite, Cond.eval, h.1, run_op, Op.run]
    · simp [run_ite, Cond.eval, h.1, run_op, Op.run]
    · simp [run_ite, Cond.eval, h.1, run_op, Op.run]
  have hk : 0 < m.keys.length := by have := hr.1; have := hr.2.1; omega
  let s1 : St := (((((s.say (headText m)).say (T "\x03FEE PAYER")).setN .a 0).setS .t (m.keys.getD 0 [])).say [5]).say
    (b58 (m.keys.getD 0 []))
  have hB : ∀ q, run (.op (.txt (T "\x03FEE PAYER")) ;; .op (.setn .a 0) ;; .op (.nth32 .t .keys .a) ;; .op (.txt [5]) ;;
      .op (.b58s .t) ;; q) (s.say (headText m)) = run q s1 := by
    intro q
    have := getD_flatten m.keys 0 l.ctx.k32 hk
    simp only [Nat.mul_zero] at this
    simp only [run_seq, run_op, Op.run, setN_same, setN_s, say_s, l.ctx.keys, Nat.mul_zero, this, setS_same, s1]
  have hC := confC_run m s l s1 (by simp [s1]) (fun x hx => by simp [s1, hx])
  let s2 := s1.say (confText m)
  have n2 : ∀ x, x ≠ .a → s2.n x = s.n x := fun x hx => by simp [s2, s1, hx]
  have v2 : ∀ x, x ≠ .t → s2.s x = s.s x := fun x hx => by simp [s2, s1, hx]
  let s3 := cur s2
  have a3 : At m m.ixs s3 := (at_start l).of (by simp [s3, cur, n2 .v (by decide)])
    (by simp [s3, cur, v2 .ixs (by decide)]) (by simp [s3, cur, v2 .pay0 (by decide)])
  have c3 : Ctx m s3 := l.ctx.of (by simp [s3, cur, n2 .nk (by decide)]) (by simp [s3, cur, v2 .keys (by decide)])
    (by simp [s3, cur, n2 .nt (by decide)]) (by simp [s3, cur, v2 .tabs (by decide)])
  have n3 : ∀ x, x ≠ .a → s3.n x = s.n x := fun x hx => by simp only [s3, cur, setS_n, n2 x hx]
  obtain ⟨t4, e4, o4, n4, v4⟩ := showLoop m gs m.ixs 0 s3 a3 c3
    (fun i hi => ⟨ixOk_of_shape l.shape i hi, (hr.2.2.2 i hi).2.1⟩) (by rw [n3 _ (by decide), l.ni])
  let s5 : St := ((((t4.say (T "\x01DETAILS\x03SIGNATURES NEEDED\x04")).say (dec 0 m.ns.toNat)).say
    (T "\x03BLOCKHASH OR NONCE\x05")).say (b58 m.hash)).setS .inp m.keys.flatten
  have hns : t4.n .ns = m.ns.toNat := by rw [n4, n3 _ (by decide), l.ns]
  have hhash : t4.s .hash = m.hash := by rw [v4 _ (by decide) (by decide)]; simp [s3, cur, v2 .hash (by decide), l.hash]
  have hkeys : t4.s .keys = m.keys.flatten := by
    rw [v4 _ (by decide) (by decide)]; simp [s3, cur, v2 .keys (by decide), l.ctx.keys]
  have hE : ∀ q, run (.op (.txt (T "\x01DETAILS\x03SIGNATURES NEEDED\x04")) ;; .op (.decn .ns) ;;
      .op (.txt (T "\x03BLOCKHASH OR NONCE\x05")) ;; .op (.b58s .hash) ;; .op (.movs .inp .keys) ;; q) t4 = run q s5 := by
    intro q; simp [run_seq, run_op, Op.run, hns, hhash, hkeys, s5]
  have n5 : ∀ x, x ≠ .a → s5.n x = s.n x := fun x hx => by
    show t4.n x = _; rw [n4, n3 x hx]
  obtain ⟨t6, e6, o6, n6, v6⟩ := keys_loop m.keys 0 s5 l.ctx.k32 (by simp [s5])
  rw [n5 _ (by decide), n5 _ (by decide), n5 _ (by decide), n5 _ (by decide), l.ns, l.rs, l.ru, l.ctx.nk] at o6
  obtain ⟨r, hr2⟩ := l.ctx.tabs
  have htabs : t6.s .tabs = (m.tabs.map encTab).flatten ++ r := by
    rw [v6 _ (by decide)]
    have : s5.s .tabs = t4.s .tabs := by simp [s5]
    rw [this, v4 _ (by decide) (by decide)]
    simp [s3, cur, v2 .tabs (by decide), hr2]
  obtain ⟨t7, e7, o7⟩ := tabs_loop m.tabs r 0 (t6.setS .inp (t6.s .tabs)) l.ctx.fits (by simp [htabs])
  refine ⟨t7.say (T "\x01END OF MESSAGE"), ?_, ?_⟩
  · rw [showC, run_seq, hA]
    simp only []
    rw [hB, run_seq, hC]
    simp only []
    have q1 : ∀ q, run (.op (.movs .inp .ixs) ;; .op (.movs .pay .pay0) ;; q) s2 = run q s3 := by
      intro q; simp [run_seq, run_op, Op.run, s3, cur]
    rw [q1, run_seq, run_loop, show s3.n .ni = m.ixs.length by rw [n3 _ (by decide), l.ni], e4]
    simp only []
    rw [hE, run_seq, run_loop, show s5.n .nk = m.keys.length by rw [n5 _ (by decide), l.ctx.nk], e6]
    simp only []
    have q2 : ∀ q, run (.op (.movs .inp .tabs) ;; q) t6 = run q (t6.setS .inp (t6.s .tabs)) := fun q => rfl
    have hnt : (t6.setS .inp (t6.s .tabs)).n .nt = m.tabs.length := by
      rw [setS_n, n6, n5 _ (by decide), l.ctx.nt]
    rw [q2, run_seq, run_loop, hnt, e7]
    rfl
  · rw [say_out, o7, setS_out, o6]
    simp only [s5, setS_out, say_out, o4]
    simp [s3, cur, s2, s1, l.out, showMsg]

theorem mainC_run (gs : List Group) (b : Bytes) :
    (∀ e, parse b = .error e → run (mainC gs) (startSt b) = .error e) ∧
    (∀ m, parse b = .ok m → ∃ t, run (mainC gs) (startSt b) = .ok t ∧ t.out = showMsg gs m) := by
  let s0 := (startSt b).setN .a b.length
  have hi : (startSt b).s .inp = b := by simp [startSt]
  have e0 : ∀ q, run (.op (.len .a .inp) ;; need (.ltc .a 4097) 9 ;; q) (startSt b) =
      if 4096 < b.length then .error 9 else run q s0 := by
    intro q
    have hc : Cond.eval s0 (.ltc .a 4097) = decide (b.length < 4097) := by simp [Cond.eval, s0]
    simp only [run_seq, run_op, Op.run, hi, need, run_ite]
    rw [show (startSt b).setN .a b.length = s0 from rfl, hc]
    by_cases h : 4096 < b.length
    · have : ¬ b.length < 4097 := by omega
      simp [h, this]
    · have : b.length < 4097 := by omega
      simp [h, this, run_nop]
  rw [mainC, e0]
  unfold parse
  split
  · exact ⟨fun _ h => (by cases h; rfl), fun _ h => (by cases h)⟩
  · have z : ∀ x, x ≠ .inp → s0.s x = [] := fun x hx => by simp [s0, startSt, zeroSt, hx]
    obtain ⟨f1, f2⟩ := formC_run s0 rfl (by simp [s0, startSt, zeroSt]) (z _ (by decide)) (z _ (by decide)) (z _ (by decide))
      (z _ (by decide)) (z _ (by decide))
    rw [show s0.s .inp = b by simp [s0, hi]] at f1 f2
    cases h1 : decode b with
    | error e => exact ⟨fun _ h => (by cases h; rw [run_seq, f1 e h1]), fun _ h => (by cases h)⟩
    | ok m =>
      obtain ⟨t, e1, l1⟩ := f2 m h1
      obtain ⟨g1, g2⟩ := checkC_run m t l1
      rw [run_seq, e1]
      simp only [bind, Except.bind]
      cases h2 : check m with
      | error e => exact ⟨fun _ h => (by cases h; rw [run_seq, g1 e h2]), fun _ h => (by cases h)⟩
      | ok u =>
        cases u
        obtain ⟨t2, e2, l2⟩ := g2 h2
        obtain ⟨t3, e3, o3⟩ := showC_run gs m t2 l2 ((check_ok m).1 h2)
        refine ⟨fun _ h => (by cases h), fun _ h => ?_⟩
        cases h
        exact ⟨t3, by rw [run_seq, e2]; exact e3, o3⟩

theorem reasonsC_run (c : Nat) : ∀ (l : List (Nat × Bytes)) (s : St), s.n .e = c →
    run (reasonsC l) s = .ok (s.say (reasonOf c l))
  | [], s, _ => by simp [reasonsC, run_nop, reasonOf, St.say]
  | (n, t) :: l, s, h => by
    have := reasonsC_run c l s h
    by_cases hn : c = n
    · subst hn; simp [reasonsC, run_ite, Cond.eval, h, run_op, Op.run, reasonOf]
    · simp [reasonsC, run_ite, Cond.eval, h, hn, this, reasonOf]

/-- For every byte string and every table of known programs: the program of the reading machine gives the same status and
the same text as the specification. -/
theorem device_eq_spec (gs : List Group) (b : Bytes) : device gs b = readText gs b := by
  obtain ⟨h1, h2⟩ := mainC_run gs b
  unfold device readText
  cases h : parse b with
  | ok m =>
    obtain ⟨t, e, o⟩ := h2 m h
    simp only [e, o]
  | error c =>
    have hr : run refuseC (zeroSt.setN .e c) = .ok (((zeroSt.setN .e c).say (T "\x06REFUSED\x06DO NOT SIGN\x03REASON")).say
        (reasonOf c reasons)) := by
      rw [refuseC, run_seq]
      simp only [run_op, Op.run]
      exact reasonsC_run c reasons _ (by simp)
    simp only [h1 c h, hr]
    simp [St.say, zeroSt, St.setN, refusal]

end Reader
