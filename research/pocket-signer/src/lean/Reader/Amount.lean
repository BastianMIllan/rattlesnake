import Reader.Show
/- The printed amounts have the right value. -/
namespace Reader

/-- the number a row of digits stands for, first digit highest -/
def num (l : List Nat) : Nat := l.foldl (fun a d => 10 * a + d) 0

theorem num_go : ∀ (l : List Nat) (a : Nat), l.foldl (fun a d => 10 * a + d) a = a * 10 ^ l.length + num l
  | [], a => by simp [num]
  | d :: l, a => by
    have h1 := num_go l (10 * a + d)
    have h2 := num_go l d
    simp only [num, List.foldl_cons, List.length_cons, Nat.mul_zero, Nat.zero_add] at *
    rw [h1, h2, Nat.pow_succ, Nat.add_mul, ← Nat.add_assoc]
    congr 2
    rw [Nat.mul_comm 10 a, Nat.mul_assoc, Nat.mul_comm 10]

theorem num_append (a b : List Nat) : num (a ++ b) = num a * 10 ^ b.length + num b := by
  rw [num, List.foldl_append, num_go]; rfl

theorem num_zeros : ∀ k, num (List.replicate k 0) = 0
  | 0 => rfl
  | k+1 => by rw [List.replicate_succ', num_append, num_zeros k]; simp [num]

theorem digitsLE_num : ∀ (f n : Nat), n ≤ f → num (digitsLE 10 f n).reverse = n ∧ ∀ d ∈ digitsLE 10 f n, d < 10
  | 0, n, h => by
    have : n = 0 := by omega
    subst this; exact ⟨rfl, by simp [digitsLE]⟩
  | f+1, n, h => by
    unfold digitsLE
    split
    · rename_i h0; subst h0; exact ⟨rfl, by simp⟩
    · obtain ⟨h1, h2⟩ := digitsLE_num f (n / 10) (by omega)
      constructor
      · rw [List.reverse_cons, num_append, h1]; simp [num]; omega
      · intro d hd
        rcases List.mem_cons.1 hd with rfl | hd
        · omega
        · exact h2 d hd

theorem digs_num (n : Nat) : num (digs 10 n) = n := (digitsLE_num n n (Nat.le_refl n)).1
theorem digs_lt (n : Nat) : ∀ d ∈ digs 10 n, d < 10 := by
  intro d h; exact (digitsLE_num n n (Nat.le_refl n)).2 d (by simpa [digs] using h)

theorem trim_zeros (l : List Nat) : ∃ k, l = trim l ++ List.replicate k 0 := by
  refine ⟨(l.reverse.takeWhile (· == 0)).length, ?_⟩
  have h : l.reverse.takeWhile (· == 0) = List.replicate (l.reverse.takeWhile (· == 0)).length 0 := by
    apply List.eq_replicate_iff.2
    refine ⟨rfl, fun x hx => ?_⟩
    have := List.all_eq_true.1 (List.all_takeWhile (l := l.reverse) (p := (· == 0))) x hx
    simpa using this
  have h2 := congrArg List.reverse (List.takeWhile_append_dropWhile (p := (· == 0)) (l := l.reverse))
  rw [List.reverse_append, List.reverse_reverse, h, List.reverse_replicate] at h2
  exact h2.symm

theorem padded_lt (d n : Nat) : ∀ x ∈ padded d n, x < 10 := by
  intro x h
  rcases List.mem_append.1 h with h | h
  · rw [(List.mem_replicate.1 h).2]; omega
  · exact digs_lt n x h

/-- the digits before the point and the d places after it, the missing places being zeros, are the number itself -/
theorem parts_value (d n : Nat) : intPart d n ≠ [] ∧ (fracPart d n).length ≤ d ∧
    num (intPart d n) * 10 ^ d + num (fracPart d n) * 10 ^ (d - (fracPart d n).length) = n := by
  have hl : d + 1 ≤ (padded d n).length := by simp [padded]; omega
  have hv : num (padded d n) = n := by rw [padded, num_append, num_zeros, digs_num]; simp
  have hd : ((padded d n).drop ((padded d n).length - d)).length = d := by simp; omega
  obtain ⟨k, hk⟩ := trim_zeros ((padded d n).drop ((padded d n).length - d))
  have hf : (fracPart d n).length + k = d := by
    have := congrArg List.length hk
    rw [hd] at this; simp at this; simpa [fracPart] using this.symm
  refine ⟨?_, by omega, ?_⟩
  · intro h
    have := congrArg List.length h
    simp [intPart] at this; omega
  · have h1 : num (fracPart d n) * 10 ^ (d - (fracPart d n).length) =
        num ((padded d n).drop ((padded d n).length - d)) := by
      rw [show d - (fracPart d n).length = k by omega, hk, num_append, num_zeros]
      simp [fracPart]
    have h2 := num_append ((padded d n).take ((padded d n).length - d)) ((padded d n).drop ((padded d n).length - d))
    rw [List.take_append_drop, hv, hd] at h2
    rw [h1, intPart]; exact h2.symm

/-- how a person reads a number with a point, as a count of units of 10^-d; text that is not such a number has no value -/
def digitOf (c : UInt8) : Option Nat := if 48 ≤ c.toNat ∧ c.toNat < 58 then some (c.toNat - 48) else none
def readDec (d : Nat) (t : Bytes) : Option Nat :=
  match (t.takeWhile (· != 0x2E)).mapM digitOf, ((t.dropWhile (· != 0x2E)).drop 1).mapM digitOf with
  | some i, some f => if i = [] ∨ d < f.length then none else some (num i * 10 ^ d + num f * 10 ^ (d - f.length))
  | _, _ => none

theorem digitOf_dig {x : Nat} (h : x < 10) : digitOf (dig10 x) = some x ∧ (dig10 x != 0x2E) = true := by
  have : ∀ y : Fin 10, digitOf (dig10 y.val) = some y.val ∧ (dig10 y.val != 0x2E) = true := by decide
  exact this ⟨x, h⟩

theorem mapM_dig : ∀ (l : List Nat), (∀ x ∈ l, x < 10) → (l.map dig10).mapM digitOf = some l
  | [], _ => rfl
  | x :: l, h => by
    rw [List.map_cons, List.mapM_cons, (digitOf_dig (h x (by simp))).1, mapM_dig l (fun y hy => h y (by simp [hy]))]
    rfl

theorem split_dig : ∀ (l : List Nat) (r : Bytes), (∀ x ∈ l, x < 10) →
    (l.map dig10 ++ r).takeWhile (· != 0x2E) = l.map dig10 ++ r.takeWhile (· != 0x2E) ∧
    (l.map dig10 ++ r).dropWhile (· != 0x2E) = r.dropWhile (· != 0x2E)
  | [], r, _ => ⟨rfl, rfl⟩
  | x :: l, r, h => by
    obtain ⟨h1, h2⟩ := split_dig l r (fun y hy => h y (by simp [hy]))
    have := (digitOf_dig (h x (by simp))).2
    simp only [List.map_cons, List.cons_append, List.takeWhile_cons, List.dropWhile_cons, this, ite_true, h1, h2, and_self]

/-- Reading the printed amount gives back the amount, for every number and every count of decimals. -/
theorem dec_value (d n : Nat) : readDec d (dec d n) = some n := by
  obtain ⟨h1, h2, h3⟩ := parts_value d n
  have li : ∀ x ∈ intPart d n, x < 10 := fun x h => padded_lt d n x (List.mem_of_mem_take h)
  have lf : ∀ x ∈ fracPart d n, x < 10 := by
    intro x h
    obtain ⟨k, hk⟩ := trim_zeros ((padded d n).drop ((padded d n).length - d))
    exact padded_lt d n x (List.mem_of_mem_drop (by rw [hk]; exact List.mem_append_left _ h))
  have hh : ¬ (intPart d n = [] ∨ d < (fracPart d n).length) := by
    rintro (h | h)
    · exact h1 h
    · omega
  unfold readDec dec
  obtain ⟨s1, s2⟩ := split_dig (intPart d n) (if fracPart d n = [] then [] else 0x2E :: (fracPart d n).map dig10) li
  rw [s1, s2]
  by_cases hf : fracPart d n = []
  · rw [hf] at h3 hh
    simp only [hf, ite_true, List.takeWhile_nil, List.dropWhile_nil, List.append_nil, List.drop_nil, mapM_dig _ li]
    rw [show ([] : Bytes).mapM digitOf = some [] from rfl]
    simp only [hh, ite_false, h3]
  · simp only [hf, ite_false]
    rw [show (0x2E :: (fracPart d n).map dig10 : Bytes).takeWhile (· != 0x2E) = [] from rfl,
      show (0x2E :: (fracPart d n).map dig10 : Bytes).dropWhile (· != 0x2E) = 0x2E :: (fracPart d n).map dig10 from rfl]
    simp only [List.append_nil, List.drop_succ_cons, List.drop_zero, mapM_dig _ li, mapM_dig _ lf, hh, ite_false, h3]

/-- two different amounts never look the same -/
theorem dec_inj {d n k : Nat} (h : dec d n = dec d k) : n = k := by
  have h1 := dec_value d n
  rw [h, dec_value] at h1
  exact (Option.some.inj h1).symm

end Reader
