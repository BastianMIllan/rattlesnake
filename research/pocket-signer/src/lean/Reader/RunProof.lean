import Reader.Program
import Reader.ParseProof
/-
The program of the reading machine writes exactly the text of the specification. Part 1: accounts and fields.
-/
namespace Reader

/-- one symbolic step -/
macro "ex" : tactic => `(tactic| simp [run, Op.run, lift, St.setN, St.setS, St.say, upd, Cond.eval, need, deny, *])
macro "exat" h:ident : tactic => `(tactic| simp [run, Op.run, lift, St.setN, St.setS, St.say, upd, Cond.eval, need, deny] at $h:ident)

theorem run_nop (s : St) : run .nop s = .ok s := rfl
theorem run_op (o : Op) (s : St) : run (.op o) s = o.run s := rfl
theorem run_seq (a b : P) (s : St) : run (a ;; b) s = match run a s with
    | .error e => .error e
    | .ok t => run b t := rfl
theorem run_ite (c : Cond) (a b : P) (s : St) : run (.ite c a b) s = if c.eval s then run a s else run b s := rfl
theorem run_scope (a : P) (s : St) : run (.scope a) s = match run a s with
    | .error e => .error e
    | .ok t => .ok (keep s t) := rfl
theorem run_look (a : P) (s : St) : run (.look a) s = match run a s with
    | .error e => .error e
    | .ok t => .ok { s with out := t.out } := rfl
theorem run_call (k : Nat) (a : P) (s : St) : run (.call k a) s = match run a s with
    | .error e => .error e
    | .ok t => .ok { s with out := t.out } := rfl
theorem run_loop (n i : NR) (a : P) (s : St) : run (.loop n i a) s = turns (run a) i (s.n n) 0 s := rfl
theorem run_orelse (a b : P) (s : St) : run (.orelse a b) s = match run a s with
    | .ok t => .ok t
    | .error _ => run b s := rfl

/-! reading what was written -/
theorem byte_cons (x : UInt8) (r : Bytes) : byte (x :: r) = .ok (x, r) := rfl
theorem take_app {x : Bytes} {n : Nat} (h : x.length = n) (r : Bytes) : take n (x ++ r) = .ok (x, r) :=
  (take_lens n _ _ _).2 ⟨h, rfl⟩
theorem compact_enc {n : Nat} (h : n < 65536) (r : Bytes) : compact (encCompact n ++ r) = .ok (n, r) :=
  (compact_lens _ _ _).2 ⟨h, rfl⟩

theorem getD_flatten : ∀ (ks : List Bytes) (a : Nat), (∀ k ∈ ks, k.length = 32) → a < ks.length →
    (ks.flatten.drop (32 * a)).take 32 = ks.getD a []
  | [], a, _, h => by simp at h
  | k :: ks, 0, hk, _ => by
    have := hk k (by simp)
    simp [this]
  | k :: ks, a+1, hk, h => by
    have h0 := hk k (by simp)
    have e : 32 * (a + 1) = k.length + 32 * a := by omega
    have := getD_flatten ks a (fun x hx => hk x (by simp [hx])) (by simpa using h)
    simp only [List.flatten_cons, List.getD_cons_succ]
    rw [e, List.drop_append]
    rw [List.drop_of_length_le (by omega), Nat.add_sub_cancel_left]
    simpa using this

/-- what the account texts need: keys and tables of the message in their registers -/
structure Ctx (m : Msg) (s : St) : Prop where
  nk : s.n .nk = m.keys.length
  keys : s.s .keys = m.keys.flatten
  k32 : ∀ k ∈ m.keys, k.length = 32
  nt : s.n .nt = m.tabs.length
  tabs : ∃ r, s.s .tabs = (m.tabs.map encTab).flatten ++ r
  fits : ∀ t ∈ m.tabs, TabFits t

theorem Ctx.of {m : Msg} {s t : St} (c : Ctx m s) (h1 : t.n .nk = s.n .nk) (h2 : t.s .keys = s.s .keys)
    (h3 : t.n .nt = s.n .nt) (h4 : t.s .tabs = s.s .tabs) : Ctx m t :=
  ⟨h1 ▸ c.nk, h2 ▸ c.keys, c.k32, h3 ▸ c.nt, h4 ▸ c.tabs, c.fits⟩

theorem stepC_run (s : St) (l : Bytes) (ht : s.s .t = l) (ha : s.n .a = l.length) :
    ∃ t, run stepC s = .ok t ∧ t.out = s.out ++ (step l (s.n .j) (s.n .tot)).1 ∧
      t.n .tot = (step l (s.n .j) (s.n .tot)).2 ∧ t.s .inp = s.s .inp ∧ t.s .pay = s.s .pay := by
  unfold stepC step
  by_cases h0 : s.n .tot = 0
  · refine ⟨s, ?_, ?_, ?_, rfl, rfl⟩ <;> ex
  · by_cases h1 : s.n .tot ≤ l.length
    · refine ⟨_, by ex; rfl, ?_, ?_, ?_, ?_⟩ <;> simp [h0, h1, upd]
    · refine ⟨_, by ex; rfl, ?_, ?_, ?_, ?_⟩ <;> simp [h0, h1, upd]

theorem rdTab_run (s : St) (t : Tab) (r : Bytes) (h : TabFits t) (hi : s.s .inp = encTab t ++ r) :
    ∃ s', run rdTab s = .ok s' ∧ s'.s .t = t.wr ∧ s'.n .a = t.wr.length ∧ s'.s .u = t.ro ∧ s'.n .b = t.ro.length ∧
      s'.s .hea = t.key ∧ s'.s .inp = r ∧ s'.s .pay = s.s .pay ∧ s'.n .tot = s.n .tot ∧ s'.n .j = s.n .j ∧ s'.out = s.out ∧
      s'.n .nt = s.n .nt := by
  obtain ⟨h0, h1, h2, h3⟩ := h
  simp only [encTab, List.append_assoc] at hi
  refine ⟨_, by simp [rdTab, run, Op.run, lift, St.setN, St.setS, upd, hi, take_app h0, compact_enc h1, compact_enc h2,
    take_app (rfl : t.wr.length = t.wr.length), take_app (rfl : t.ro.length = t.ro.length)]; rfl, ?_⟩
  simp [upd]

/-- the two passes over the tables -/
theorem walk_run (sel : Tab → Bytes) (body : P)
    (hb : ∀ (s : St) (t : Tab) (r : Bytes), TabFits t → s.s .inp = encTab t ++ r →
      ∃ t', run body s = .ok t' ∧ t'.out = s.out ++ (step (sel t) (s.n .j) (s.n .tot)).1 ∧
        t'.n .tot = (step (sel t) (s.n .j) (s.n .tot)).2 ∧ t'.s .inp = r ∧ t'.s .pay = s.s .pay) :
    ∀ (ts : List Tab) (r : Bytes) (k : Nat) (s : St), (∀ t ∈ ts, TabFits t) → s.s .inp = (ts.map encTab).flatten ++ r →
      ∃ t', turns (run body) .j ts.length k s = .ok t' ∧ t'.out = s.out ++ (walk sel ts k (s.n .tot)).1 ∧
        t'.n .tot = (walk sel ts k (s.n .tot)).2 ∧ (∀ x, x ≠ .tot → t'.n x = s.n x) ∧
        (∀ x, x ≠ .inp → t'.s x = s.s x)
  | [], r, k, s, _, _ => ⟨s, rfl, by simp [walk], rfl, fun _ _ => rfl, fun _ _ => rfl⟩
  | t :: ts, r, k, s, hf, hi => by
    simp only [List.map_cons, List.flatten_cons, List.append_assoc] at hi
    obtain ⟨t1, e1, o1, n1, i1, p1⟩ := hb (s.setN .j k) t _ (hf t (by simp)) (by simpa [St.setN] using hi)
    obtain ⟨t2, e2, o2, n2, x2, y2⟩ := walk_run sel body hb ts r (k+1) (keep s t1) (fun x hx => hf x (by simp [hx]))
      (by simpa [keep, upd] using i1)
    refine ⟨t2, ?_, ?_, ?_, ?_, ?_⟩
    · simp only [List.length_cons, turns, e1, e2]
    · rw [o2]; simp [keep, upd, walk, o1, n1, St.setN]
    · rw [n2]; simp [keep, upd, walk, n1, St.setN]
    · intro x hx; rw [x2 x hx]; simp [keep, upd, hx]
    · intro x hx; rw [y2 x hx]
      by_cases hp : x = .pay
      · subst hp; simp [keep, upd, p1, St.setN]
      · simp [keep, upd, hx, hp]

theorem acctC_run (m : Msg) (s : St) (c : Ctx m s) : run acctC s = .ok (s.say (acct m (s.n .a))) := by
  have hW : ∀ (s : St) (t : Tab) (r : Bytes), TabFits t → s.s .inp = encTab t ++ r →
      ∃ t', run (rdTab ;; stepC) s = .ok t' ∧ t'.out = s.out ++ (step t.wr (s.n .j) (s.n .tot)).1 ∧
        t'.n .tot = (step t.wr (s.n .j) (s.n .tot)).2 ∧ t'.s .inp = r ∧ t'.s .pay = s.s .pay := by
    intro s t r hf hi
    obtain ⟨s1, e1, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, -⟩ := rdTab_run s t r hf hi
    obtain ⟨s2, e2, b1, b2, b3, b4⟩ := stepC_run s1 _ a1 a2
    exact ⟨s2, by simp only [run_seq, e1, e2], by rw [b1, a8, a9, a10], by rw [b2, a8, a9], by rw [b3, a6], by rw [b4, a7]⟩
  have hR : ∀ (s : St) (t : Tab) (r : Bytes), TabFits t → s.s .inp = encTab t ++ r →
      ∃ t', run (rdTab ;; .op (.movs .t .u) ;; .op (.movn .a .b) ;; stepC) s = .ok t' ∧
        t'.out = s.out ++ (step t.ro (s.n .j) (s.n .tot)).1 ∧
        t'.n .tot = (step t.ro (s.n .j) (s.n .tot)).2 ∧ t'.s .inp = r ∧ t'.s .pay = s.s .pay := by
    intro s t r hf hi
    obtain ⟨s1, e1, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, -⟩ := rdTab_run s t r hf hi
    obtain ⟨s2, e2, b1, b2, b3, b4⟩ := stepC_run ((s1.setS .t (s1.s .u)).setN .a (s1.n .b)) t.ro
      (by simp [St.setS, St.setN, upd, a3]) (by simp [St.setS, St.setN, upd, a4])
    refine ⟨s2, by simp only [run_seq, run_op, e1, Op.run]; exact e2, ?_, ?_, ?_, ?_⟩
    · rw [b1]; simp [St.setS, St.setN, upd, a8, a9, a10]
    · rw [b2]; simp [St.setS, St.setN, upd, a8, a9]
    · rw [b3]; simp [St.setS, St.setN, upd, a6]
    · rw [b4]; simp [St.setS, St.setN, upd, a7]
  obtain ⟨r, hr⟩ := c.tabs
  by_cases h : m.keys.length ≤ s.n .a
  · have h' : ¬ s.n .a < m.keys.length := by omega
    let s0 : St := ((((s.setN .tot (s.n .a)).setN .tot (s.n .a - s.n .nk)).setN .tot (s.n .a - s.n .nk + 1)).setS .inp (s.s .tabs))
    obtain ⟨t1, e1, o1, n1, x1, y1⟩ := walk_run Tab.wr _ hW m.tabs r 0 s0 c.fits
      (by simp [s0, St.setS, St.setN, upd, hr])
    obtain ⟨t2, e2, o2, n2, x2, y2⟩ := walk_run Tab.ro _ hR m.tabs r 0 (t1.setS .inp (t1.s .tabs)) c.fits
      (by simp [St.setS, upd, y1, s0, St.setN, hr])
    have hn1 : t1.n .nt = m.tabs.length := by rw [x1 _ (by decide)]; simp [s0, St.setS, St.setN, upd, c.nt]
    have hn0 : s0.n .nt = m.tabs.length := by simp [s0, St.setS, St.setN, upd, c.nt]
    have hrun : run walkC s = .ok t2 := by
      simp only [walkC, run_seq, run_op, run_loop, Op.run]
      have : (((s.setN .tot (s.n .a)).setN .tot ((s.setN .tot (s.n .a)).n .tot - (s.setN .tot (s.n .a)).n .nk))) =
        ((s.setN .tot (s.n .a)).setN .tot (s.n .a - s.n .nk)) := by simp [St.setN, upd]
      rw [this]
      have : (((s.setN .tot (s.n .a)).setN .tot (s.n .a - s.n .nk)).setN .tot
          (((s.setN .tot (s.n .a)).setN .tot (s.n .a - s.n .nk)).n .tot + 1)).setS .inp
          ((((s.setN .tot (s.n .a)).setN .tot (s.n .a - s.n .nk)).setN .tot
          (((s.setN .tot (s.n .a)).setN .tot (s.n .a - s.n .nk)).n .tot + 1)).s .tabs) = s0 := by
        simp [s0, St.setN, St.setS, upd]
      rw [this, hn0, e1]
      simp only []
      have : (t1.setS .inp (t1.s .tabs)).n .nt = m.tabs.length := by simpa [St.setS] using hn1
      rw [this, e2]
    have hc : Cond.eval s (.le .nk .a) = true := by simp [Cond.eval, c.nk, h]
    simp only [acctC, acctB, run_call, run_ite, hc, ite_true, hrun, St.say]
    congr 2
    rw [o2]
    simp only [St.setS, o1, n1]
    simp [s0, St.setS, St.setN, upd, acct, h', c.nk]
  · have h' : s.n .a < m.keys.length := by omega
    have hc : Cond.eval s (.le .nk .a) = false := by simp [Cond.eval, c.nk]; omega
    simp [acctC, acctB, run, hc, Op.run, St.setS, St.say, upd, acct, h', c.keys, getD_flatten _ _ c.k32 h']

theorem rest_run (m : Msg) : ∀ (as : Bytes) (k : Nat) (s : St), Ctx m s → s.s .inp = as →
    ∃ t, turns (run (.op (.txt (T "\x03OTHER ACCOUNT")) ;; .op (.byt .a) ;; acctC)) .i as.length k s = .ok t ∧
      t.out = s.out ++ as.flatMap (fun a => T "\x03OTHER ACCOUNT" ++ acct m a.toNat)
  | [], k, s, _, _ => ⟨s, rfl, by simp⟩
  | a :: as, k, s, c, hi => by
    let s1 : St := (((s.setN .i k).say (T "\x03OTHER ACCOUNT")).setS .inp as).setN .a a.toNat
    have c1 : Ctx m s1 := c.of (by simp [s1, St.setN, St.setS, St.say, upd]) (by simp [s1, St.setN, St.setS, St.say, upd])
      (by simp [s1, St.setN, St.setS, St.say, upd]) (by simp [s1, St.setN, St.setS, St.say, upd])
    have e1 : run (.op (.txt (T "\x03OTHER ACCOUNT")) ;; .op (.byt .a) ;; acctC) (s.setN .i k) =
        .ok (s1.say (acct m a.toNat)) := by
      have : (s.setN .i k).s .inp = a :: as := by simpa [St.setN] using hi
      have h2 := acctC_run m s1 c1
      simp only [run_seq, run_op, Op.run, St.say, this, byte_cons, lift] at h2 ⊢
      rw [show s1.n .a = a.toNat by simp [s1, St.setN, upd]] at h2
      exact h2
    obtain ⟨t, e2, o2⟩ := rest_run m as (k+1) (keep s (s1.say (acct m a.toNat)))
      (c.of (by simp [keep, upd]) (by simp [keep, upd]) (by simp [keep, upd]) (by simp [keep, upd]))
      (by simp [keep, upd, s1, St.say, St.setS, St.setN])
    refine ⟨t, by simp only [List.length_cons, turns, e1, e2], ?_⟩
    rw [o2]; simp [keep, s1, St.say, St.setS, St.setN]

theorem restC_run (m : Msg) (s : St) (c : Ctx m s) : run restC s =
    .ok (s.say ((s.s .inp).flatMap (fun a => T "\x03OTHER ACCOUNT" ++ acct m a.toNat))) := by
  obtain ⟨t, e, o⟩ := rest_run m (s.s .inp) 0 (s.setN .b (s.s .inp).length)
    (c.of (by simp [St.setN, upd]) (by simp [St.setN, upd]) (by simp [St.setN, upd]) (by simp [St.setN, upd]))
    (by simp [St.setN])
  have : (s.setN .b (s.s .inp).length).n .b = (s.s .inp).length := by simp [St.setN, upd]
  simp only [restC, restB, run_call, run_seq, run_op, run_loop, Op.run, this, e, o, St.say]
  simp [St.setN]

theorem acctsC_run (m : Msg) : ∀ (ls : List Bytes) (s : St), Ctx m s →
    ∃ t, run (acctsC ls) s = .ok t ∧ t.out = s.out ++ acctsText m ls (s.s .inp)
  | [], s, c => ⟨_, by simp only [acctsC]; exact restC_run m s c, by simp [St.say, acctsText]⟩
  | l :: ls, s, c => by
    cases hi : s.s .inp with
    | nil => exact ⟨s, by simp [acctsC, run, Cond.eval, hi], by simp [acctsText]⟩
    | cons a as =>
      let s1 : St := ((s.say l).setS .inp as).setN .a a.toNat
      have c1 : Ctx m s1 := c.of (by simp [s1, St.setN, St.setS, St.say, upd]) (by simp [s1, St.setN, St.setS, St.say, upd])
        (by simp [s1, St.setN, St.setS, St.say, upd]) (by simp [s1, St.setN, St.setS, St.say, upd])
      have h2 := acctC_run m s1 c1
      rw [show s1.n .a = a.toNat by simp [s1, St.setN, upd]] at h2
      obtain ⟨t, e, o⟩ := acctsC_run m ls (s1.say (acct m a.toNat)) (c1.of rfl rfl rfl rfl)
      refine ⟨t, ?_, ?_⟩
      · have : (s.say l).s .inp = a :: as := by simpa [St.say] using hi
        have hc : Cond.eval s (.empty .inp) = false := by simp [Cond.eval, hi]
        simp only [acctsC, run_ite, run_seq, run_op, Op.run, hc, Bool.false_eq_true, ite_false, this, byte_cons, lift]
        rw [show ((s.say l).setS .inp as).setN .a a.toNat = s1 from rfl, h2]
        exact e
      · rw [o]; simp [s1, St.say, St.setS, St.setN, upd, acctsText]

end Reader
