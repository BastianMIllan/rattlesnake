import Reader.Spec
/-
`parse b = ok m` exactly when m is well formed and `encode m = b`.
-/
namespace Reader

/-- p reads exactly what e writes, for values with property W -/
def Lens {α : Type} (p : Bytes → Res α) (W : α → Prop) (e : α → Bytes) : Prop :=
  ∀ b a r, p b = .ok (a, r) ↔ W a ∧ b = e a ++ r

theorem bind_ok {α β : Type} (x : Except Nat α) (f : α → Except Nat β) (y : β) :
    (x >>= f) = .ok y ↔ ∃ z, x = .ok z ∧ f z = .ok y := by
  cases x with
  | error e => constructor
               · intro h; cases h
               · rintro ⟨z, h, _⟩; cases h
  | ok a => constructor
            · intro h; exact ⟨a, rfl, h⟩
            · rintro ⟨z, h, h2⟩; cases h; exact h2

theorem u8_eq_ofNat {a : UInt8} {n : Nat} (h : a.toNat = n) : a = UInt8.ofNat n := by
  subst h; simp

theorem ofNat_toNat {n : Nat} (h : n < 256) : (UInt8.ofNat n).toNat = n := by
  simp [UInt8.toNat_ofNat', Nat.mod_eq_of_lt h]

theorem byte_lens : Lens byte (fun _ => True) (fun x => [x]) := by
  intro b a r
  cases b with
  | nil => simp [byte]
  | cons x t => simp [byte]

theorem take_lens (n : Nat) : Lens (take n) (fun x => x.length = n) id := by
  intro b a r
  unfold take
  split
  · rename_i h
    simp only [Except.ok.injEq, Prod.mk.injEq, id]
    constructor
    · rintro ⟨rfl, rfl⟩
      exact ⟨by simp [Nat.min_eq_left h], (List.take_append_drop n b).symm⟩
    · rintro ⟨rfl, rfl⟩; simp
  · rename_i h
    simp only [reduceCtorEq, false_iff, id]
    rintro ⟨rfl, rfl⟩; simp at h

theorem enc1 (a : UInt8) (h1 : a.toNat < 128) : encCompact a.toNat = [a] := by simp [encCompact, h1]

theorem enc2 (a c : UInt8) (h1 : ¬ a.toNat < 128) (h2 : ¬ c.toNat = 0) (h3 : c.toNat < 128) :
    encCompact (a.toNat - 128 + 128 * c.toNat) = [a, c] := by
  have ha := a.toNat_lt
  have e1 : ¬ (a.toNat - 128 + 128 * c.toNat < 128) := by omega
  have e2 : a.toNat - 128 + 128 * c.toNat < 16384 := by omega
  have e3 : (a.toNat - 128 + 128 * c.toNat) % 128 + 128 = a.toNat := by omega
  have e4 : (a.toNat - 128 + 128 * c.toNat) / 128 = c.toNat := by omega
  unfold encCompact
  rw [ite_eq_right e1, ite_eq_left e2, e3, e4]; simp

theorem enc3 (a c d : UInt8) (h1 : ¬ a.toNat < 128) (h2 : ¬ c.toNat < 128) (h3 : ¬ d.toNat = 0) :
    encCompact (a.toNat - 128 + 128 * (c.toNat - 128) + 16384 * d.toNat) = [a, c, d] := by
  have ha := a.toNat_lt
  have hc := c.toNat_lt
  generalize hn : a.toNat - 128 + 128 * (c.toNat - 128) + 16384 * d.toNat = n
  have e1 : ¬ (n < 128) := by omega
  have e2 : ¬ n < 16384 := by omega
  have e3 : n % 128 + 128 = a.toNat := by omega
  have e4 : n / 128 % 128 + 128 = c.toNat := by omega
  have e5 : n / 16384 = d.toNat := by omega
  unfold encCompact
  rw [ite_eq_right e1, ite_eq_right e2, e3, e4, e5]; simp

theorem compact_lens : Lens compact (fun n => n < 65536) encCompact := by
  intro b n r
  constructor
  · intro h
    rcases b with _ | ⟨a, _ | ⟨c, _ | ⟨d, t⟩⟩⟩ <;> simp only [compact] at h <;> (repeat' split at h) <;>
      first
      | (cases h; done)
      | (simp only [Except.ok.injEq, Prod.mk.injEq] at h
         obtain ⟨rfl, rfl⟩ := h
         have := a.toNat_lt
         first
         | exact ⟨by omega, by rw [enc1 a (by assumption)]; rfl⟩
         | (have := c.toNat_lt
            first
            | exact ⟨by omega, by rw [enc2 a c (by assumption) (by assumption) (by assumption)]; rfl⟩
            | exact ⟨by omega, by rw [enc3 a c d (by assumption) (by assumption) (by assumption)]; rfl⟩))
  · rintro ⟨hn, rfl⟩
    unfold encCompact
    split
    · rename_i h1
      simp only [List.cons_append, List.nil_append, compact]
      rw [ofNat_toNat (by omega)]; simp [h1]
    · rename_i h1
      split
      · rename_i h2
        simp only [List.cons_append, List.nil_append, compact]
        rw [ofNat_toNat (by omega), ofNat_toNat (by omega)]
        rw [ite_eq_right (by omega), ite_eq_right (by omega), ite_eq_left (by omega)]
        congr 2; omega
      · rename_i h2
        simp only [List.cons_append, List.nil_append, compact]
        rw [ofNat_toNat (by omega), ofNat_toNat (by omega), ofNat_toNat (by omega)]
        rw [ite_eq_right (by omega), ite_eq_right (by omega), ite_eq_right (by omega), ite_eq_right (by omega), ite_eq_left (by omega)]
        congr 2; omega

theorem rep_lens {α : Type} {p : Bytes → Res α} {W e} (h : Lens p W e) (n : Nat) :
    Lens (rep p n) (fun l => l.length = n ∧ ∀ a ∈ l, W a) (fun l => (l.map e).flatten) := by
  induction n with
  | zero =>
    intro b l r
    simp only [rep, Except.ok.injEq, Prod.mk.injEq, List.length_eq_zero_iff]
    constructor
    · rintro ⟨rfl, rfl⟩; simp
    · rintro ⟨⟨rfl, -⟩, h⟩; simpa using h
  | succ n ih =>
    intro b l r
    simp only [rep, bind_ok, Prod.exists, Except.ok.injEq, Prod.mk.injEq]
    constructor
    · rintro ⟨a, b1, h1, l', b2, h2, rfl, rfl⟩
      obtain ⟨w1, rfl⟩ := (h _ _ _).1 h1
      obtain ⟨⟨w2, w3⟩, rfl⟩ := (ih _ _ _).1 h2
      refine ⟨⟨by simp [w2], ?_⟩, by simp⟩
      intro x hx
      rcases List.mem_cons.1 hx with rfl | hx
      · exact w1
      · exact w3 x hx
    · rintro ⟨⟨hl, hw⟩, rfl⟩
      match l, hl with
      | a :: l', hl =>
        refine ⟨a, (l'.map e).flatten ++ r, (h _ _ _).2 ⟨hw a (by simp), by simp⟩, l', r,
          (ih _ _ _).2 ⟨⟨by simpa using hl, fun x hx => hw x (by simp [hx])⟩, rfl⟩, rfl, rfl⟩

/-! numbers -/
theorem leVal_lt : ∀ b : Bytes, leVal b < 256 ^ b.length
  | [] => by simp [leVal]
  | x :: r => by
    have := leVal_lt r
    have := x.toNat_lt
    simp only [leVal, List.length_cons, Nat.pow_succ]; omega

theorem leBytes_length : ∀ w n, (leBytes w n).length = w
  | 0, _ => rfl
  | w+1, n => by simp [leBytes, leBytes_length w]

theorem leBytes_leVal : ∀ b : Bytes, leBytes b.length (leVal b) = b
  | [] => rfl
  | x :: r => by
    have := x.toNat_lt
    have e1 : (x.toNat + 256 * leVal r) % 256 = x.toNat := by omega
    have e2 : (x.toNat + 256 * leVal r) / 256 = leVal r := by omega
    simp [leBytes, leVal, e1, e2, leBytes_leVal r]

theorem leVal_leBytes : ∀ w n, n < 256 ^ w → leVal (leBytes w n) = n
  | 0, n, h => by simp at h; subst h; rfl
  | w+1, n, h => by
    have h' : n / 256 < 256 ^ w := by
      rw [Nat.pow_succ] at h; exact Nat.div_lt_of_lt_mul (by omega)
    simp only [leBytes, leVal, leVal_leBytes w _ h', ofNat_toNat (Nat.mod_lt n (by omega : 0 < 256))]
    omega

theorem optP_lens (on : Bool) (w : Nat) :
    Lens (optP on w) (fun o => o.isSome = on ∧ optFits w o) (encOpt w) := by
  intro b o r
  cases on with
  | false =>
    simp only [optP, Bool.false_eq_true, ite_false, Except.ok.injEq, Prod.mk.injEq]
    constructor
    · rintro ⟨rfl, rfl⟩; simp [encOpt, optFits]
    · rintro ⟨⟨h, -⟩, h2⟩
      cases o with
      | none => exact ⟨rfl, by simpa [encOpt] using h2⟩
      | some x => simp at h
  | true =>
    simp only [optP, ite_true, bind_ok, Prod.exists, Except.ok.injEq, Prod.mk.injEq]
    constructor
    · rintro ⟨x, b1, h, rfl, rfl⟩
      obtain ⟨hl, rfl⟩ := (take_lens _ _ _ _).1 h
      refine ⟨⟨rfl, ?_⟩, ?_⟩
      · simpa [optFits, hl] using leVal_lt x
      · subst hl; simp [encOpt, leBytes_leVal]
    · rintro ⟨⟨h, h2⟩, rfl⟩
      cases o with
      | none => simp at h
      | some n =>
        exact ⟨leBytes w n, r, (take_lens _ _ _ _).2 ⟨leBytes_length w n, rfl⟩,
          by rw [leVal_leBytes w n h2], rfl⟩

/-! instructions and tables -/
def IxFits (na : Nat) (i : Ix) : Prop := i.accs.length < na ∧ i.data.length < 65536

theorem ixP_lens : Lens ixP (IxFits 65536) encIx := by
  intro b i r
  simp only [ixP, bind_ok, Prod.exists, byte_lens _ _ _, take_lens _ _ _ _, compact_lens _ _ _,
    Except.ok.injEq, Prod.mk.injEq, id, true_and]
  constructor
  · rintro ⟨p, b1, rfl, na, b2, ⟨h1, rfl⟩, ac, b3, ⟨h2, rfl⟩, nd, b4, ⟨h3, rfl⟩, d, b5, ⟨h4, rfl⟩, rfl, rfl⟩
    subst h2 h4
    exact ⟨⟨h1, h3⟩, by simp [encIx]⟩
  · rintro ⟨⟨h1, h2⟩, rfl⟩
    simp only [encIx, List.cons_append, List.append_assoc]
    exact ⟨_, _, rfl, _, _, ⟨h1, rfl⟩, _, _, ⟨rfl, rfl⟩, _, _, ⟨h2, rfl⟩, _, _, ⟨rfl, rfl⟩, rfl, rfl⟩

def TabFits (t : Tab) : Prop := t.key.length = 32 ∧ t.wr.length < 65536 ∧ t.ro.length < 65536 ∧
  ¬ (t.wr.length = 0 ∧ t.ro.length = 0)

theorem tabP_lens : Lens tabP TabFits encTab := by
  intro b t r
  simp only [tabP, bind_ok, Prod.exists, take_lens _ _ _ _, compact_lens _ _ _, id]
  constructor
  · rintro ⟨k, b1, ⟨h0, rfl⟩, nw, b2, ⟨h1, rfl⟩, w, b3, ⟨h2, rfl⟩, nr, b4, ⟨h3, rfl⟩, o, b5, ⟨h4, rfl⟩, h⟩
    split at h
    · cases h
    · rename_i hz
      simp only [Except.ok.injEq, Prod.mk.injEq] at h
      obtain ⟨rfl, rfl⟩ := h
      subst h2 h4
      exact ⟨⟨h0, h1, h3, hz⟩, by simp [encTab]⟩
  · rintro ⟨⟨h0, h1, h2, h3⟩, rfl⟩
    simp only [encTab, List.append_assoc]
    exact ⟨_, _, ⟨h0, rfl⟩, _, _, ⟨h1, rfl⟩, _, _, ⟨rfl, rfl⟩, _, _, ⟨h2, rfl⟩, _, _, ⟨rfl, rfl⟩, by rw [ite_eq_right h3]⟩

theorem leVal_two {x : Bytes} (h : x.length = 2) : leBytes 2 (leVal x) = x := by
  rw [← h]; exact leBytes_leVal x

theorem ixsV1_lens (n : Nat) : ∀ (hs pay : Bytes) (is : List Ix) (r : Bytes), hs.length = 4 * n →
    (ixsV1 n hs pay = .ok (is, r) ↔ (is.length = n ∧ ∀ i ∈ is, IxFits 256 i) ∧
      hs = (is.map encHead).flatten ∧ pay = (is.map encBody).flatten ++ r) := by
  induction n with
  | zero =>
    intro hs pay is r hl
    have : hs = [] := by simpa using hl
    subst this
    simp only [ixsV1, Except.ok.injEq, Prod.mk.injEq, List.length_eq_zero_iff]
    constructor
    · rintro ⟨rfl, rfl⟩; simp
    · rintro ⟨⟨rfl, -⟩, -, h⟩; simpa using h
  | succ n ih =>
    intro hs pay is r hl
    simp only [ixsV1, bind_ok, Prod.exists, byte_lens _ _ _, take_lens _ _ _ _, id, true_and,
      Except.ok.injEq, Prod.mk.injEq]
    constructor
    · rintro ⟨p, h1, rfl, na, h2, rfl, nd, h3, ⟨hnd, rfl⟩, ac, b1, ⟨hac, rfl⟩, d, b2, ⟨hd, rfl⟩, is', b3, h, rfl, rfl⟩
      have hl' : h3.length = 4 * n := by simp [hnd] at hl; omega
      obtain ⟨⟨w1, w2⟩, rfl, rfl⟩ := (ih _ _ _ _ hl').1 h
      have := na.toNat_lt
      have := leVal_lt nd
      rw [hnd] at this
      refine ⟨⟨by simp [w1], ?_⟩, ?_, ?_⟩
      · intro x hx
        rcases List.mem_cons.1 hx with rfl | hx
        · exact ⟨by simp only; omega, by simp only; omega⟩
        · exact w2 x hx
      · simp [encHead, hac, hd, leVal_two hnd]
      · simp [encBody]
    · rintro ⟨⟨h1, h2⟩, h3, rfl⟩
      match is, h1 with
      | i :: is', h1 =>
        subst h3
        have hi := h2 i (by simp)
        have hl' : ((is'.map encHead).flatten).length = 4 * n := by
          simp [encHead, leBytes_length] at hl ⊢; omega
        simp only [List.map_cons, List.flatten_cons, encHead, encBody, List.cons_append, List.append_assoc]
        refine ⟨_, _, rfl, _, _, rfl, _, _, ⟨leBytes_length 2 _, rfl⟩, i.accs, _, ⟨?_, rfl⟩, i.data, _, ⟨?_, rfl⟩,
          is', r, (ih _ _ _ _ hl').2 ⟨⟨by simpa using h1, fun x hx => h2 x (by simp [hx])⟩, rfl, rfl⟩, rfl, rfl⟩
        · rw [ofNat_toNat hi.1]
        · rw [leVal_leBytes 2 _ (by have := hi.2; omega)]

/-! the mask of v1 -/
theorem bitOf_isSome (k : Nat) (o : Option Nat) : bitOf k o = if o.isSome then k else 0 := by
  cases o <;> rfl

theorem mask_of_bits (k : UInt8) (c : Conf) (h : k.toNat < 32) (h01 : bit k 0 = bit k 1)
    (h0 : c.fee.isSome = bit k 0) (h2 : c.unit.isSome = bit k 2) (h3 : c.load.isSome = bit k 3)
    (h4 : c.heap.isSome = bit k 4) : UInt8.ofNat c.mask = k := by
  simp only [Conf.mask, bitOf_isSome, h0, h2, h3, h4]
  have key : ∀ n < 32, bit (UInt8.ofNat n) 0 = bit (UInt8.ofNat n) 1 →
      UInt8.ofNat ((if bit (UInt8.ofNat n) 0 then 3 else 0) + (if bit (UInt8.ofNat n) 2 then 4 else 0) +
        (if bit (UInt8.ofNat n) 3 then 8 else 0) + (if bit (UInt8.ofNat n) 4 then 16 else 0)) = UInt8.ofNat n := by decide
  have := key k.toNat h
  simp only [UInt8.ofNat_toNat] at this
  exact this h01

theorem bits_of_mask (c : Conf) : (UInt8.ofNat c.mask).toNat < 32 ∧
    bit (UInt8.ofNat c.mask) 0 = bit (UInt8.ofNat c.mask) 1 ∧
    c.fee.isSome = bit (UInt8.ofNat c.mask) 0 ∧ c.unit.isSome = bit (UInt8.ofNat c.mask) 2 ∧
    c.load.isSome = bit (UInt8.ofNat c.mask) 3 ∧ c.heap.isSome = bit (UInt8.ofNat c.mask) 4 := by
  rcases c with ⟨_ | _, _ | _, _ | _, _ | _⟩ <;> simp only [Conf.mask, bitOf, Option.isSome] <;> decide

/-! whole messages -/
theorem keys_lens (n : Nat) : Lens (rep (take 32) n) (fun l => l.length = n ∧ ∀ k ∈ l, k.length = 32) List.flatten := by
  intro b a r
  have := rep_lens (take_lens 32) n b a r
  simpa using this

theorem bodyP_ok (b : Bytes) (rs ru ks h is r) : bodyP b = .ok ((rs, ru, ks, h, is), r) ↔
    (ks.length < 65536 ∧ (∀ k ∈ ks, k.length = 32) ∧ h.length = 32 ∧ is.length < 65536 ∧ ∀ i ∈ is, IxFits 65536 i) ∧
    b = rs :: ru :: (encCompact ks.length ++ (ks.flatten ++ (h ++ (encCompact is.length ++
      ((is.map encIx).flatten ++ r))))) := by
  simp only [bodyP, bind_ok, Prod.exists, byte_lens _ _ _, take_lens _ _ _ _, compact_lens _ _ _,
    keys_lens _ _ _ _, rep_lens ixP_lens _ _ _ _, Except.ok.injEq, Prod.mk.injEq, id, true_and]
  constructor
  · rintro ⟨_, _, rfl, _, _, rfl, _, _, ⟨h1, rfl⟩, _, _, ⟨⟨rfl, h2⟩, rfl⟩, _, _, ⟨h3, rfl⟩, _, _, ⟨h4, rfl⟩, _, _,
      ⟨⟨rfl, h5⟩, rfl⟩, ⟨rfl, rfl, rfl, rfl, rfl⟩, rfl⟩
    exact ⟨⟨h1, h2, h3, h4, h5⟩, by simp⟩
  · rintro ⟨⟨h1, h2, h3, h4, h5⟩, rfl⟩
    exact ⟨_, _, rfl, _, _, rfl, _, _, ⟨h1, rfl⟩, _, _, ⟨⟨rfl, h2⟩, rfl⟩, _, _, ⟨h3, rfl⟩, _, _, ⟨h4, rfl⟩, _, _,
      ⟨⟨rfl, h5⟩, rfl⟩, ⟨rfl, rfl, rfl, rfl, rfl⟩, rfl⟩

theorem endP_ok {α : Type} (a m : α) (b : Bytes) : endP a b = .ok m ↔ a = m ∧ b = [] := by
  unfold endP; split <;> simp_all

theorem v1P_ok (b : Bytes) (m : Msg) (r : Bytes) : v1P b = .ok (m, r) ↔
    ∃ c, m.ext = .v1 c ∧ Shape m ∧ (0x81 :: b) = encode m ++ r := by
  simp only [v1P, bind_ok, Prod.exists, byte_lens _ _ _, take_lens _ _ _ _, id, true_and]
  constructor
  · rintro ⟨ns, _, rfl, rs, _, rfl, ru, _, rfl, k, _, rfl, z, _, ⟨-, rfl⟩, h⟩
    split at h
    · cases h
    · rename_i hz
      simp only [not_or, Decidable.not_not] at hz
      obtain ⟨rfl, hk, h01⟩ := hz
      simp only [bind_ok, Prod.exists, byte_lens _ _ _, take_lens _ _ _ _, keys_lens _ _ _ _,
        optP_lens _ _ _ _ _, id, true_and, Except.ok.injEq, Prod.mk.injEq] at h
      obtain ⟨h, _, ⟨hh, rfl⟩, ni, _, rfl, nk, _, rfl, ks, _, ⟨⟨hnk, hks⟩, rfl⟩, fee, _, ⟨⟨f0, f1⟩, rfl⟩,
        unit, _, ⟨⟨u0, u1⟩, rfl⟩, load, _, ⟨⟨l0, l1⟩, rfl⟩, heap, _, ⟨⟨p0, p1⟩, rfl⟩, hs, _, ⟨hhs, rfl⟩, is, r', hi, rfl, rfl⟩ := h
      obtain ⟨⟨i1, i2⟩, rfl, rfl⟩ := (ixsV1_lens _ _ _ _ _ hhs).1 hi
      have hm := mask_of_bits k ⟨fee, unit, load, heap⟩ hk h01 f0 u0 l0 p0
      have := ni.toNat_lt
      have := nk.toNat_lt
      refine ⟨⟨fee, unit, load, heap⟩, rfl, ⟨hks, hh, by simp only; omega, by simp only; omega, i2, f1, u1, l1, p1⟩, ?_⟩
      simp [encode, hm, i1, hnk]
  · rintro ⟨c, hc, ⟨hks, hh, hs⟩, he⟩
    obtain ⟨ext, ns, rs, ru, ks, h, is⟩ := m
    simp only at hc hks hh hs he
    subst hc
    obtain ⟨h1, h2, h3, h4, h5, h6, h7⟩ := hs
    obtain ⟨g1, g2, g3, g4, g5, g6⟩ := bits_of_mask c
    simp only [encode, List.cons_append, List.append_assoc, List.cons.injEq, true_and] at he
    subst he
    refine ⟨_, _, rfl, _, _, rfl, _, _, rfl, _, _, rfl, [0,0,0], _, ⟨rfl, rfl⟩, ?_⟩
    rw [ite_eq_right (by simp only [not_or, Decidable.not_not]; exact ⟨trivial, g1, g2⟩)]
    simp only [bind_ok, Prod.exists, byte_lens _ _ _, take_lens _ _ _ _, keys_lens _ _ _ _,
        optP_lens _ _ _ _ _, id, true_and, Except.ok.injEq, Prod.mk.injEq]
    have hl : ((is.map encHead).flatten).length = 4 * is.length := by
      clear h2 h3
      induction is with
      | nil => rfl
      | cons i is ih => simp [encHead, leBytes_length] at ih ⊢; omega
    refine ⟨h, _, ⟨hh, rfl⟩, _, _, rfl, _, _, rfl, ks, _, ⟨⟨(ofNat_toNat h1).symm, hks⟩, rfl⟩, c.fee, _, ⟨⟨g3, h4⟩, rfl⟩,
      c.unit, _, ⟨⟨g4, h5⟩, rfl⟩, c.load, _, ⟨⟨g5, h6⟩, rfl⟩, c.heap, _, ⟨⟨g6, h7⟩, rfl⟩,
      (is.map encHead).flatten, _, ⟨by rw [ofNat_toNat h2]; exact hl, rfl⟩, is, r, ?_, rfl, rfl⟩
    rw [ofNat_toNat h2]
    exact (ixsV1_lens _ _ _ _ _ hl).2 ⟨⟨rfl, h3⟩, rfl, rfl⟩

theorem decode_ok (b : Bytes) (m : Msg) : decode b = .ok m ↔ Shape m ∧ encode m = b := by
  cases b with
  | nil =>
    simp only [decode, byte, bind, Except.bind, reduceCtorEq, false_iff, not_and]
    intro _ h
    unfold encode at h
    split at h <;> cases h
  | cons v b =>
    have hb : byte (v :: b) = .ok (v, b) := rfl
    have hbind : ∀ {β : Type} (f : UInt8 × Bytes → Except Nat β), ((Except.ok (v, b) : Res UInt8) >>= f) = f (v, b) :=
      fun f => rfl
    simp only [decode, hb, hbind]
    split
    · rename_i h1
      simp only [bind_ok, Prod.exists, bodyP_ok, endP_ok]
      constructor
      · rintro ⟨rs, ru, ks, h, is, r, ⟨⟨w1, w2, w3, w4, w5⟩, rfl⟩, rfl, rfl⟩
        exact ⟨⟨w2, w3, h1, w1, w4, w5⟩, by simp [encode]⟩
      · rintro ⟨⟨w2, w3, w⟩, he⟩
        obtain ⟨ext, ns, rs, ru, ks, h, is⟩ := m
        cases ext with
        | legacy =>
          obtain ⟨-, w1, w4, w5⟩ := w
          simp only [encode, List.cons.injEq] at he
          obtain ⟨rfl, rfl⟩ := he
          exact ⟨rs, ru, ks, h, is, [], ⟨⟨w1, w2, w3, w4, w5⟩, by simp⟩, rfl, rfl⟩
        | v0 ts => simp only [encode, List.cons.injEq] at he; rw [← he.1] at h1; exact absurd h1 (by decide)
        | v1 c => simp only [encode, List.cons.injEq] at he; rw [← he.1] at h1; exact absurd h1 (by decide)
    · rename_i h1
      split
      · rename_i h2
        have hv : v = 0x80 := by
          have := u8_eq_ofNat h2; simpa using this
        subst hv
        simp only [bind_ok, Prod.exists, bodyP_ok, endP_ok, byte_lens _ _ _, compact_lens _ _ _,
          rep_lens tabP_lens _ _ _ _, true_and]
        constructor
        · rintro ⟨ns, _, rfl, rs, ru, ks, h, is, r, ⟨⟨w1, w2, w3, w4, w5⟩, rfl⟩, nt, _, ⟨w6, rfl⟩, ts, _,
            ⟨⟨rfl, w7⟩, rfl⟩, rfl, rfl⟩
          exact ⟨⟨w2, w3, w1, w4, w5, w6, w7⟩, by simp [encode]⟩
        · rintro ⟨⟨w2, w3, w⟩, he⟩
          obtain ⟨ext, ns, rs, ru, ks, h, is⟩ := m
          cases ext with
          | legacy =>
            simp only [encode, List.cons.injEq] at he
            exact absurd w.1 (by simp only [he.1]; decide)
          | v0 ts =>
            obtain ⟨w1, w4, w5, w6, w7⟩ := w
            simp only [encode, List.cons.injEq, true_and] at he
            subst he
            exact ⟨ns, _, rfl, rs, ru, ks, h, is, _, ⟨⟨w1, w2, w3, w4, w5⟩, rfl⟩, _, _, ⟨w6, rfl⟩, ts, [],
              ⟨⟨rfl, w7⟩, by simp⟩, rfl, rfl⟩
          | v1 c => simp only [encode, List.cons.injEq] at he; exact absurd he.1 (by decide)
      · rename_i h2
        split
        · rename_i h3
          have hv : v = 0x81 := by
            have := u8_eq_ofNat h3; simpa using this
          subst hv
          simp only [bind_ok, Prod.exists, v1P_ok, endP_ok]
          constructor
          · rintro ⟨m', r, ⟨c, -, w, he⟩, rfl, rfl⟩
            exact ⟨w, by simpa using he.symm⟩
          · rintro ⟨w, he⟩
            refine ⟨m, [], ?_, rfl, rfl⟩
            obtain ⟨ext, ns, rs, ru, ks, h, is⟩ := m
            cases ext with
            | legacy =>
              simp only [encode, List.cons.injEq] at he
              exact absurd w.2.2.1 (by simp only [he.1]; decide)
            | v0 ts => simp only [encode, List.cons.injEq] at he; exact absurd he.1 (by decide)
            | v1 c => exact ⟨c, rfl, w, by simpa using he.symm⟩
        · rename_i h3
          simp only [reduceCtorEq, false_iff, not_and]
          intro w he
          obtain ⟨ext, ns, rs, ru, ks, h, is⟩ := m
          cases ext with
          | legacy =>
            simp only [encode, List.cons.injEq] at he
            exact h1 (he.1 ▸ w.2.2.1)
          | v0 ts => simp only [encode, List.cons.injEq] at he; exact h2 (by rw [← he.1]; decide)
          | v1 c => simp only [encode, List.cons.injEq] at he; exact h3 (by rw [← he.1]; decide)

/-! the rules -/
theorem checkIxs_ok (nk tot : Nat) (is : List Ix) : checkIxs nk tot is = .ok () ↔
    ∀ i ∈ is, 0 < i.prog.toNat ∧ i.prog.toNat < nk ∧ ∀ a ∈ i.accs, a.toNat < tot := by
  induction is with
  | nil => simp [checkIxs]
  | cons i is ih =>
    have h1 : checkIx nk tot i = .ok () ↔ 0 < i.prog.toNat ∧ i.prog.toNat < nk ∧ ∀ a ∈ i.accs, a.toNat < tot := by
      unfold checkIx
      split
      · rename_i h; simp only [reduceCtorEq, false_iff]; omega
      · rename_i h
        split
        · rename_i h2
          simp only [List.all_eq_true, decide_eq_true_eq] at h2
          exact ⟨fun _ => ⟨by omega, by omega, h2⟩, fun _ => rfl⟩
        · rename_i h2
          simp only [List.all_eq_true, decide_eq_true_eq] at h2
          simp only [reduceCtorEq, false_iff]
          exact fun h => h2 h.2.2
    simp only [checkIxs, bind_ok, List.forall_mem_cons, ← ih, ← h1]
    constructor
    · rintro ⟨_, h, h'⟩; exact ⟨h, h'⟩
    · rintro ⟨h, h'⟩; exact ⟨(), h, h'⟩

theorem check_ok (m : Msg) : check m = .ok () ↔ Rules m := by
  unfold check Rules
  split
  · rename_i h; simp only [reduceCtorEq, false_iff]; omega
  · rename_i h
    split
    · rename_i h2; simp only [reduceCtorEq, false_iff]; omega
    · rename_i h2
      rw [checkIxs_ok]
      constructor
      · intro h3; exact ⟨by omega, by omega, by omega, h3⟩
      · intro h3; exact h3.2.2.2

/-- The reader accepts exactly the bytes of well-formed messages, and gives exactly this message. -/
theorem parse_iff (b : Bytes) (m : Msg) : parse b = .ok m ↔ WellFormed m ∧ encode m = b := by
  unfold parse WellFormed
  split
  · rename_i h
    simp only [reduceCtorEq, false_iff]
    rintro ⟨⟨-, -, h2⟩, rfl⟩; omega
  · rename_i h
    simp only [bind_ok, decode_ok, Except.ok.injEq]
    constructor
    · rintro ⟨m', ⟨h1, rfl⟩, ⟨⟩, h2, rfl⟩
      exact ⟨⟨h1, (check_ok _).1 h2, by omega⟩, rfl⟩
    · rintro ⟨⟨h1, h2, h3⟩, rfl⟩
      exact ⟨m, ⟨h1, rfl⟩, (), (check_ok _).2 h2, rfl⟩

/-- Every byte string gets an answer: one message, or one refusal code. -/
theorem parse_total (b : Bytes) : (∃ m, parse b = .ok m) ∨ (∃ c, parse b = .error c) := by
  cases h : parse b with
  | ok m => exact .inl ⟨m, rfl⟩
  | error c => exact .inr ⟨c, rfl⟩

/-- One byte string never has two meanings. -/
theorem one_meaning (b : Bytes) (m m' : Msg) (h : WellFormed m) (h' : WellFormed m')
    (e : encode m = b) (e' : encode m' = b) : m = m' := by
  have h1 := (parse_iff b m).2 ⟨h, e⟩
  have h2 := (parse_iff b m').2 ⟨h', e'⟩
  rw [h1] at h2; exact Except.ok.inj h2

/-- What is written is read back. -/
theorem parse_encode (m : Msg) (h : WellFormed m) : parse (encode m) = .ok m := (parse_iff _ m).2 ⟨h, rfl⟩

end Reader
