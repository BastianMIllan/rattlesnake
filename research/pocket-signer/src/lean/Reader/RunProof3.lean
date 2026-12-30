import Reader.RunProof2
/- Part 3: one instruction in words, and the loops over all instructions. -/
namespace Reader

@[simp] theorem setS_n (s : St) (r x) : (s.setS r x).n = s.n := rfl
@[simp] theorem setS_out (s : St) (r x) : (s.setS r x).out = s.out := rfl
@[simp] theorem setN_s (s : St) (r x) : (s.setN r x).s = s.s := rfl
@[simp] theorem setN_out (s : St) (r x) : (s.setN r x).out = s.out := rfl
@[simp] theorem say_s (s : St) (x) : (s.say x).s = s.s := rfl
@[simp] theorem say_n (s : St) (x) : (s.say x).n = s.n := rfl
@[simp] theorem say_out (s : St) (x) : (s.say x).out = s.out ++ x := rfl
@[simp] theorem setS_same (s : St) (r x) : (s.setS r x).s r = x := by simp [St.setS, upd]
@[simp] theorem setS_ne (s : St) (r r' x) (h : r' ≠ r) : (s.setS r x).s r' = s.s r' := by simp [St.setS, upd, h]
@[simp] theorem setN_same (s : St) (r x) : (s.setN r x).n r = x := by simp [St.setN, upd]
@[simp] theorem setN_ne (s : St) (r r' x) (h : r' ≠ r) : (s.setN r x).n r' = s.n r' := by simp [St.setN, upd, h]
@[simp] theorem keep_out (s t : St) : (keep s t).out = t.out := rfl
@[simp] theorem keep_tot (s t : St) : (keep s t).n .tot = t.n .tot := by simp [keep, upd]
@[simp] theorem keep_n (s t : St) (r) (h : r ≠ .tot) : (keep s t).n r = s.n r := by simp [keep, upd, h]
@[simp] theorem keep_inp (s t : St) : (keep s t).s .inp = t.s .inp := by simp [keep, upd]
@[simp] theorem keep_pay (s t : St) : (keep s t).s .pay = t.s .pay := by simp [keep, upd]
@[simp] theorem keep_s (s t : St) (r) (h : r ≠ .inp) (h' : r ≠ .pay) : (keep s t).s r = s.s r := by simp [keep, upd, h, h']

theorem Ctx.mono {m : Msg} {s t : St} (c : Ctx m s) (h1 : t.n .nk = s.n .nk) (h2 : t.s .keys = s.s .keys)
    (h3 : t.n .nt = s.n .nt) (h4 : t.s .tabs = s.s .tabs) : Ctx m t := c.of h1 h2 h3 h4

theorem numbered_run (m : Msg) : ∀ (as : Bytes) (k : Nat) (s : St), Ctx m s → s.s .inp = as →
    ∃ t, turns (run (.op (.byt .a) ;; .op (.txt (T "\x03ACCOUNT ")) ;; .op (.addc .i 1) ;; .op (.decn .i) ;; acctC)) .i
      as.length k s = .ok t ∧ t.out = s.out ++ numbered m k as
  | [], k, s, _, _ => ⟨s, rfl, by simp [numbered]⟩
  | a :: as, k, s, c, hi => by
    let s1 : St := (((((s.setN .i k).setS .inp as).setN .a a.toNat).say (T "\x03ACCOUNT ")).setN .i (k+1)).say (dec 0 (k+1))
    have c1 : Ctx m s1 := c.of (by simp [s1]) (by simp [s1]) (by simp [s1]) (by simp [s1])
    have h2 := acctC_run m s1 c1
    rw [show s1.n .a = a.toNat by simp [s1]] at h2
    have e1 : run (.op (.byt .a) ;; .op (.txt (T "\x03ACCOUNT ")) ;; .op (.addc .i 1) ;; .op (.decn .i) ;; acctC)
        (s.setN .i k) = .ok (s1.say (acct m a.toNat)) := by
      rw [← h2]
      simp [run_seq, run_op, Op.run, hi, byte_cons, lift, s1]
    obtain ⟨t, e2, o2⟩ := numbered_run m as (k+1) (keep s (s1.say (acct m a.toNat)))
      (c.of (by simp) (by simp) (by simp) (by simp)) (by simp [s1])
    refine ⟨t, by simp only [List.length_cons, turns, e1, e2], ?_⟩
    rw [o2]; simp [s1, numbered]

theorem rawC_run (m : Msg) (i : Ix) (s : St) (c : Ctx m s) (ha : s.s .acc = i.accs) (hd : s.s .dat = i.data)
    (ht : s.s .t = m.keys.getD i.prog.toNat []) : run rawC s = .ok (s.say (raw m i)) := by
  let s1 : St := ((((s.say (T "\x03PROGRAM")).say [5]).say (b58 (s.s .t))).setS .inp i.accs).setN .b i.accs.length
  have c1 : Ctx m s1 := c.of (by simp [s1]) (by simp [s1]) (by simp [s1]) (by simp [s1])
  obtain ⟨t, e, o⟩ := numbered_run m i.accs 0 s1 c1 (by simp [s1])
  have fr : ∀ (n k : Nat) (f : St → Except Nat St) (s t : St), turns f .i n k s = .ok t → t.s .dat = s.s .dat := by
    intro n
    induction n with
    | zero => intro k f s t h; cases h; rfl
    | succ n ih =>
      intro k f s t h
      simp only [turns] at h
      split at h
      · cases h
      · rw [ih _ _ _ _ h]; simp
  have hd1 : t.s .dat = i.data := by rw [fr _ _ _ _ _ e]; simp [s1, hd]
  have h1 : run rawB s = .ok ((((t.say (T "\x03DATA BYTES: ")).setN .b i.data.length).say (dec 0 i.data.length)).say
      (if i.data = [] then [] else 7 :: hex i.data)) := by
    have hs : ∀ q, run (.op (.txt (T "\x03PROGRAM")) ;; .op (.txt [5]) ;; .op (.b58s .t) ;; .op (.movs .inp .acc) ;;
        .op (.len .b .inp) ;; q) s = run q s1 := by
      intro q; simp [run_seq, run_op, Op.run, s1, ha]
    rw [rawB, hs, run_seq, run_loop, show s1.n .b = i.accs.length by simp [s1], e]
    by_cases hz : i.data = []
    · simp [run_seq, run_op, run_ite, run_nop, Op.run, hd1, hz, Cond.eval, St.say]
    · simp [run_seq, run_op, run_ite, run_nop, Op.run, hd1, hz, Cond.eval, St.say]
  rw [rawC, run_call, h1]
  simp [St.say, o, s1, raw, ht]

theorem firstC_run (m : Msg) (i : Ix) (nm : Bytes) : ∀ (ts : List Tmpl) (s : St), Ctx m s → s.s .acc = i.accs →
    s.s .dat = i.data → s.s .t = m.keys.getD i.prog.toNat [] →
    run (firstC nm ts) s = .ok (s.say (firstFit m i nm ts))
  | [], s, c, ha, hd, ht => by
    have := rawC_run m i (((s.say (T "\x02UNKNOWN CALL")).say nm).say warn) (c.of rfl rfl rfl rfl) ha hd ht
    simp only [firstC, run_seq, run_op, Op.run, this, firstFit]
    simp [St.say]
  | t :: ts, s, c, ha, hd, ht => by
    obtain ⟨h1, h2⟩ := tmplC_run m t i s c ha hd
    simp only [firstC, run_orelse, firstFit]
    cases h : tmplP m t i with
    | ok x => rw [h2 x h]
    | error e =>
      obtain ⟨e', h3⟩ := h1 e h
      rw [h3]; exact firstC_run m i nm ts s c ha hd ht

theorem groupsC_run (m : Msg) (i : Ix) : ∀ (gs : List Group) (s : St), Ctx m s → s.s .acc = i.accs →
    s.s .dat = i.data → s.s .t = m.keys.getD i.prog.toNat [] →
    run (groupsC gs) s = .ok (s.say (showIx m i gs))
  | [], s, c, ha, hd, ht => by
    have := rawC_run m i ((s.say (T "\x02UNKNOWN PROGRAM")).say warn) (c.of rfl rfl rfl rfl) ha hd ht
    simp only [groupsC, run_seq, run_op, Op.run, this, showIx]
    simp [St.say]
  | g :: gs, s, c, ha, hd, ht => by
    simp only [groupsC, run_ite, Cond.eval, ht, showIx]
    split
    · rw [run_call, firstC_run m i g.name g.tmpls s c ha hd ht]; rfl
    · exact groupsC_run m i gs s c ha hd ht

theorem showIxC_run (m : Msg) (gs : List Group) (i : Ix) (s : St) (c : Ctx m s) (ha : s.s .acc = i.accs)
    (hd : s.s .dat = i.data) (hp : s.n .p = i.prog.toNat) (hk : i.prog.toNat < m.keys.length) :
    run (.look (showIxC gs)) s = .ok (s.say (showIx m i gs)) := by
  let s1 := s.setS .t (m.keys.getD i.prog.toNat [])
  have h := groupsC_run m i gs s1 (c.of rfl (by simp [s1]) rfl (by simp [s1])) (by simp [s1, ha]) (by simp [s1, hd]) (by simp [s1])
  have : run (showIxC gs) s = run (groupsC gs) s1 := by
    simp only [showIxC, run_seq, run_op, Op.run, c.keys, hp, getD_flatten _ _ c.k32 hk, s1]
  rw [run_look, this, h]; rfl

/-! ### The two forms in which instructions stand -/

def IxOk (m : Msg) (i : Ix) : Prop := match m.ext with
  | .v1 _ => IxFits 256 i
  | _ => IxFits 65536 i

/-- the cursors stand in front of the instructions `is` -/
def At (m : Msg) (is : List Ix) (s : St) : Prop := match m.ext with
  | .v1 _ => s.n .v = 129 ∧ s.s .inp = (is.map encHead).flatten ∧ s.s .pay = (is.map encBody).flatten
  | _ => s.n .v ≠ 129 ∧ ∃ r, s.s .inp = (is.map encIx).flatten ++ r

theorem At.of {m : Msg} {is} {s t : St} (a : At m is s) (h1 : t.n .v = s.n .v) (h2 : t.s .inp = s.s .inp)
    (h3 : t.s .pay = s.s .pay) : At m is t := by
  unfold At at a ⊢
  split at a <;> simp only [h1, h2, h3] <;> exact a

/-- a register that reading an instruction leaves alone -/
def quiet (x : NR) : Bool := x != .p && x != .a && x != .b
def quietS (x : SR) : Bool := x != .inp && x != .pay && x != .acc && x != .dat && x != .t

theorem rdIx_run (m : Msg) (i : Ix) (is : List Ix) (s : St) (a : At m (i :: is) s) (f : IxOk m i) :
    ∃ t, run rdIx s = .ok t ∧ t.n .p = i.prog.toNat ∧ t.s .acc = i.accs ∧ t.s .dat = i.data ∧ t.out = s.out ∧
      (∀ x, quiet x = true → t.n x = s.n x) ∧ (∀ x, quietS x = true → t.s x = s.s x) ∧ At m is t := by
  unfold At at a
  unfold IxOk at f
  have old : ∀ r, IxFits 65536 i → s.n .v ≠ 129 → s.s .inp = (List.map encIx (i :: is)).flatten ++ r →
      ∃ t, run rdIx s = .ok t ∧ t.n .p = i.prog.toNat ∧ t.s .acc = i.accs ∧ t.s .dat = i.data ∧ t.out = s.out ∧
      (∀ x, quiet x = true → t.n x = s.n x) ∧ (∀ x, quietS x = true → t.s x = s.s x) ∧
      (t.n .v ≠ 129 ∧ ∃ r, t.s .inp = (is.map encIx).flatten ++ r) := by
    intro r f hv hi
    simp only [List.map_cons, List.flatten_cons, List.append_assoc, encIx, List.cons_append] at hi
    refine ⟨_, by
      simp [rdIx, ixA, run_ite, run_seq, run_op, Op.run, Cond.eval, hv, hi, byte_cons, lift, compact_enc f.1, compact_enc f.2,
        take_app (rfl : i.accs.length = i.accs.length), take_app (rfl : i.data.length = i.data.length)]
      rfl, ?_, ?_, ?_, ?_, ?_, ?_, ?_, r, ?_⟩
    · simp
    · simp
    · simp
    · simp
    · intro x hx; cases x <;> first | (exact absurd hx (by decide)) | simp
    · intro x hx; cases x <;> first | (exact absurd hx (by decide)) | simp
    · simpa using hv
    · simp
  split at a
  · rename_i c hc
    simp only [hc] at f
    obtain ⟨hv, hi, hp⟩ := a
    simp only [List.map_cons, List.flatten_cons, encHead, encBody, List.cons_append, List.append_assoc] at hi hp
    have e1 : (UInt8.ofNat i.accs.length).toNat = i.accs.length := ofNat_toNat f.1
    have e2 : leVal (leBytes 2 i.data.length) = i.data.length := leVal_leBytes 2 _ (by have := f.2; omega)
    refine ⟨_, by
      simp [rdIx, ixB, run_ite, run_seq, run_op, Op.run, Cond.eval, hv, hi, hp, byte_cons, lift, e1, e2,
        take_app (leBytes_length 2 i.data.length),
        take_app (rfl : i.accs.length = i.accs.length), take_app (rfl : i.data.length = i.data.length)]
      rfl, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩
    · simp
    · simp
    · simp
    · simp
    · intro x hx; cases x <;> first | (exact absurd hx (by decide)) | simp
    · intro x hx; cases x <;> first | (exact absurd hx (by decide)) | simp
    · simp [At, hc, hv]
  · rename_i hc
    have f' : IxFits 65536 i := by
      split at f
      · rename_i c h; exact absurd h (hc c)
      · exact f
    obtain ⟨hv, r, hi⟩ := a
    obtain ⟨t, h1, h2, h3, h4, h5, h6, h7, h8⟩ := old r f' hv hi
    refine ⟨t, h1, h2, h3, h4, h5, h6, h7, ?_⟩
    unfold At
    split
    · rename_i c h; exact absurd h (hc c)
    · exact h8

/-- second pass: the same refusals as in the specification -/
theorem checkLoop (m : Msg) : ∀ (is : List Ix) (k : Nat) (s : St), At m is s → (∀ i ∈ is, IxOk m i) →
    (∀ e, checkIxs (s.n .nk) (s.n .tot) is = .error e →
      turns (run (rdIx ;; deny (.eqc .p 0) 6 ;; deny (.le .nk .p) 6 ;; need (.all .acc .tot) 7)) .i is.length k s = .error e) ∧
    (checkIxs (s.n .nk) (s.n .tot) is = .ok () →
      ∃ t, turns (run (rdIx ;; deny (.eqc .p 0) 6 ;; deny (.le .nk .p) 6 ;; need (.all .acc .tot) 7)) .i is.length k s = .ok t ∧
        t.out = s.out ∧ (∀ x, t.n x = s.n x) ∧ (∀ x, x ≠ .inp → x ≠ .pay → t.s x = s.s x))
  | [], k, s, _, _ => ⟨fun _ h => (by cases h), fun _ => ⟨s, rfl, rfl, fun _ => rfl, fun _ _ _ => rfl⟩⟩
  | i :: is, k, s, a, f => by
    obtain ⟨t, h1, h2, h3, h4, h5, h6, h7, h8⟩ := rdIx_run m i is (s.setN .i k) (a.of (by simp) rfl rfl) (f i (by simp))
    have ht : t.n .tot = s.n .tot := by rw [h6 _ (by decide)]; simp
    have hk : t.n .nk = s.n .nk := by rw [h6 _ (by decide)]; simp
    simp only [checkIxs, checkIx, List.length_cons, turns]
    by_cases c1 : i.prog.toNat = 0 ∨ s.n .nk ≤ i.prog.toNat
    · rw [ite_eq_left c1]
      have hr : run (rdIx ;; deny (.eqc .p 0) 6 ;; deny (.le .nk .p) 6 ;; need (.all .acc .tot) 7) (s.setN .i k) = .error 6 := by
        simp only [run_seq, h1, deny, run_ite, Cond.eval, h2, hk]
        by_cases c2 : i.prog.toNat = 0
        · simp [c2, run_op, Op.run]
        · have c3 : s.n .nk ≤ i.prog.toNat := by omega
          simp [c2, c3, h2, hk, run_op, run_nop, Op.run]
      rw [hr]
      exact ⟨fun e h => (by cases h; rfl), fun h => (by cases h)⟩
    · rw [ite_eq_right c1]
      have c2 : ¬ i.prog.toNat = 0 := by omega
      have c3 : ¬ s.n .nk ≤ i.prog.toNat := by omega
      have hr : run (rdIx ;; deny (.eqc .p 0) 6 ;; deny (.le .nk .p) 6 ;; need (.all .acc .tot) 7) (s.setN .i k) =
          if i.accs.all (fun a => decide (a.toNat < s.n .tot)) then .ok t else .error 7 := by
        simp only [run_seq, h1, deny, need, run_ite, Cond.eval, h2, hk, c2, c3, h3, ht, decide_false, Bool.false_eq_true,
          ite_false, run_nop]
        rfl
      rw [hr]
      split
      · obtain ⟨g1, g2⟩ := checkLoop m is (k+1) (keep s t) (h8.of (by simp [h6 .v (by decide)]) (by simp) (by simp))
          (fun x hx => f x (by simp [hx]))
        rw [keep_n _ _ _ (by decide), keep_tot, ht] at g1 g2
        refine ⟨fun e h => g1 e h, fun h => ?_⟩
        obtain ⟨u, e1, e2, e3, e4⟩ := g2 h
        refine ⟨u, e1, by rw [e2]; simpa using h5, fun x => ?_, fun x hx hx' => ?_⟩
        · rw [e3]
          by_cases hh : x = .tot
          · subst hh; simp [ht]
          · simp [hh]
        · rw [e4 x hx hx']; simp [hx, hx']
      · exact ⟨fun e h => (by cases h; rfl), fun h => (by cases h)⟩

/-- third pass -/
theorem showLoop (m : Msg) (gs : List Group) : ∀ (is : List Ix) (k : Nat) (s : St), At m is s → Ctx m s →
    (∀ i ∈ is, IxOk m i ∧ i.prog.toNat < m.keys.length) → s.n .ni = m.ixs.length →
    ∃ t, turns (run (rdIx ;; .op (.txt (T "\x01INSTRUCTION ")) ;; .op (.addc .i 1) ;; .op (.decn .i) ;; .op (.txt (T " OF ")) ;;
        .op (.decn .ni) ;; .look (showIxC gs))) .i is.length k s = .ok t ∧
      t.out = s.out ++ showIxs m gs k is ∧ (∀ x, t.n x = s.n x) ∧ (∀ x, x ≠ .inp → x ≠ .pay → t.s x = s.s x)
  | [], k, s, _, _, _, _ => ⟨s, rfl, by simp [showIxs], fun _ => rfl, fun _ _ _ => rfl⟩
  | i :: is, k, s, a, c, f, hn => by
    obtain ⟨t, h1, h2, h3, h4, h5, h6, h7, h8⟩ := rdIx_run m i is (s.setN .i k) (a.of (by simp) rfl rfl) (f i (by simp)).1
    have hi : t.n .i = k := by rw [h6 _ (by decide)]; simp
    have hni : t.n .ni = m.ixs.length := by rw [h6 _ (by decide)]; simp [hn]
    let s1 : St := ((((t.say (T "\x01INSTRUCTION ")).setN .i (k+1)).say (dec 0 (k+1))).say (T " OF ")).say (dec 0 m.ixs.length)
    have c1 : Ctx m s1 := c.of (by simp [s1, h6 .nk (by decide)]) (by simp [s1, h7 .keys (by decide)])
      (by simp [s1, h6 .nt (by decide)]) (by simp [s1, h7 .tabs (by decide)])
    have g := showIxC_run m gs i s1 c1 (by simp [s1, h3]) (by simp [s1, h4]) (by simp [s1, h2]) (f i (by simp)).2
    have e1 : run (rdIx ;; .op (.txt (T "\x01INSTRUCTION ")) ;; .op (.addc .i 1) ;; .op (.decn .i) ;; .op (.txt (T " OF ")) ;;
        .op (.decn .ni) ;; .look (showIxC gs)) (s.setN .i k) = .ok (s1.say (showIx m i gs)) := by
      rw [← g, run_seq, h1]
      simp only [run_seq, run_op, Op.run, say_n, setN_same, hi, setN_ne _ _ _ _ (by decide : NR.ni ≠ NR.i), hni, s1]
    obtain ⟨u, e2, o2, n2, v2⟩ := showLoop m gs is (k+1) (keep s (s1.say (showIx m i gs)))
      (h8.of (by simp [h6 .v (by decide)]) (by simp [s1]) (by simp [s1]))
      (c.of (by simp) (by simp) (by simp) (by simp)) (fun x hx => f x (by simp [hx])) (by simp [hn])
    refine ⟨u, by simp only [List.length_cons, turns, e1, e2], ?_, fun x => ?_, fun x hx hx' => ?_⟩
    · rw [o2]; simp [s1, h5, showIxs]
    · rw [n2]
      by_cases hh : x = .tot
      · subst hh; simp [s1, h6 .tot (by decide)]
      · simp [hh]
    · rw [v2 x hx hx']; simp [hx, hx']

end Reader
