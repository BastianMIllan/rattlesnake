-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/-
  The bytes of an epoch stakes account: a decoder, and the proofs that it finds exactly the snapshot whose bytes these
  are, that there is never a second one, and that every field is at the byte offset that the text's tables give.
-/
import Rule
namespace EpochStakes

def slice (d : Bytes) (o n : Nat) : Bytes := (d.drop o).take n

/-! ## Numbers -/

@[simp] theorem le_length (n x : Nat) : (le n x).length = n := by
  induction n generalizing x with
  | zero => rfl
  | succ n ih => simp [le, ih]

@[simp] theorem zeros_length (n : Nat) : (zeros n).length = n := by simp [zeros]

theorem unle_le (n x : Nat) (h : x < 256 ^ n) : unle (le n x) = x := by
  induction n generalizing x with
  | zero => simp [le, unle] at *; omega
  | succ n ih =>
    have : x / 256 < 256 ^ n := by rw [Nat.pow_succ] at h; omega
    simp only [le, unle, ih _ this, UInt8.toNat_ofNat']
    omega

theorem le_unle (b : Bytes) : le b.length (unle b) = b := by
  induction b with
  | nil => rfl
  | cons x xs ih =>
    have hx := x.toNat_lt
    have h1 : (x.toNat + 256 * unle xs) / 256 = unle xs := by omega
    have h2 : UInt8.ofNat (x.toNat + 256 * unle xs) = x := by
      apply UInt8.toNat_inj.mp
      simp only [UInt8.toNat_ofNat']
      omega
    simp only [List.length_cons, unle, le, h1, h2, ih]

theorem unle_lt (b : Bytes) : unle b < 256 ^ b.length := by
  induction b with
  | nil => simp [unle]
  | cons x xs ih =>
    have hx := x.toNat_lt
    simp only [unle, List.length_cons, Nat.pow_succ]
    omega

theorem le_unle_of {b : Bytes} {n : Nat} (h : b.length = n) : le n (unle b) = b := by subst h; exact le_unle b

/-! ## Pieces -/

theorem slice_head {a b : Bytes} {n : Nat} (h : a.length = n) : slice (a ++ b) 0 n = a := by
  subst h; simp [slice]

theorem slice_skip {a b : Bytes} {k o n : Nat} (h : a.length = k) : slice (a ++ b) (k + o) n = slice b o n := by
  subst h; simp [slice, List.drop_length_add_append]

theorem slice_last {a : Bytes} {n : Nat} (h : a.length = n) : slice a 0 n = a := by
  subst h; simp [slice]

theorem slice_length {d : Bytes} {o n : Nat} (h : o + n ≤ d.length) : (slice d o n).length = n := by
  simp [slice]; omega

theorem drop_split (d : Bytes) (o n : Nat) : d.drop o = slice d o n ++ d.drop (o + n) := by
  simp [slice, ← List.drop_drop]

/-! ## One entry -/

def Entry.decode (b : Bytes) : Option Entry :=
  if b.length = 248 ∧ slice b 86 10 = zeros 10 ∧ slice b 244 4 = zeros 4 then some {
    vote := slice b 0 32, node := slice b 32 32, stake := unle (slice b 64 8), accumulated := unle (slice b 72 8)
    inflationBps := unle (slice b 80 2), blockBps := unle (slice b 82 2), signer := unle (slice b 84 2)
    bls := slice b 96 48, pending := unle (slice b 144 8), lastEpoch := unle (slice b 152 8)
    previous := unle (slice b 160 8), inflationCollector := slice b 168 32, blockCollector := slice b 200 32
    location := slice b 232 12 }
  else none

theorem Entry.encode_length (e : Entry) (h : e.Fits) : e.encode.length = 248 := by
  simp [Entry.encode, h.vote, h.node, h.bls, h.inflationCollector, h.blockCollector, h.location]

/-- The table of the entry fields: field after field at its byte offset, and the padding is zero. -/
theorem entry_offsets (e : Entry) (h : e.Fits) :
    slice e.encode 0 32 = e.vote ∧ slice e.encode 32 32 = e.node ∧ slice e.encode 64 8 = le 8 e.stake
    ∧ slice e.encode 72 8 = le 8 e.accumulated ∧ slice e.encode 80 2 = le 2 e.inflationBps
    ∧ slice e.encode 82 2 = le 2 e.blockBps ∧ slice e.encode 84 2 = le 2 e.signer ∧ slice e.encode 86 10 = zeros 10
    ∧ slice e.encode 96 48 = e.bls ∧ slice e.encode 144 8 = le 8 e.pending ∧ slice e.encode 152 8 = le 8 e.lastEpoch
    ∧ slice e.encode 160 8 = le 8 e.previous ∧ slice e.encode 168 32 = e.inflationCollector
    ∧ slice e.encode 200 32 = e.blockCollector ∧ slice e.encode 232 12 = e.location ∧ slice e.encode 244 4 = zeros 4 := by
  have hv := h.vote; have hn := h.node; have hb := h.bls; have hi := h.inflationCollector
  have hc := h.blockCollector; have hl := h.location
  unfold Entry.encode
  refine ⟨slice_head hv, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_, ?_⟩
  · rw [show 32 = 32 + 0 from rfl, slice_skip hv, slice_head hn]
  · rw [show 64 = 32 + (32 + 0) from rfl, slice_skip hv, slice_skip hn, slice_head (le_length _ _)]
  · rw [show 72 = 32 + (32 + (8 + 0)) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_head (le_length _ _)]
  · rw [show 80 = 32 + (32 + (8 + (8 + 0))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_head (le_length _ _)]
  · rw [show 82 = 32 + (32 + (8 + (8 + (2 + 0)))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_head (le_length _ _)]
  · rw [show 84 = 32 + (32 + (8 + (8 + (2 + (2 + 0))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_head (le_length _ _)]
  · rw [show 86 = 32 + (32 + (8 + (8 + (2 + (2 + (2 + 0)))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_head (zeros_length _)]
  · rw [show 96 = 32 + (32 + (8 + (8 + (2 + (2 + (2 + (10 + 0))))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (zeros_length _), slice_head hb]
  · rw [show 144 = 32 + (32 + (8 + (8 + (2 + (2 + (2 + (10 + (48 + 0)))))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (zeros_length _), slice_skip hb, slice_head (le_length _ _)]
  · rw [show 152 = 32 + (32 + (8 + (8 + (2 + (2 + (2 + (10 + (48 + (8 + 0))))))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (zeros_length _), slice_skip hb, slice_skip (le_length _ _), slice_head (le_length _ _)]
  · rw [show 160 = 32 + (32 + (8 + (8 + (2 + (2 + (2 + (10 + (48 + (8 + (8 + 0)))))))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (zeros_length _), slice_skip hb, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_head (le_length _ _)]
  · rw [show 168 = 32 + (32 + (8 + (8 + (2 + (2 + (2 + (10 + (48 + (8 + (8 + (8 + 0))))))))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (zeros_length _), slice_skip hb, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_head hi]
  · rw [show 200 = 32 + (32 + (8 + (8 + (2 + (2 + (2 + (10 + (48 + (8 + (8 + (8 + (32 + 0)))))))))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (zeros_length _), slice_skip hb, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip hi, slice_head hc]
  · rw [show 232 = 32 + (32 + (8 + (8 + (2 + (2 + (2 + (10 + (48 + (8 + (8 + (8 + (32 + (32 + 0))))))))))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (zeros_length _), slice_skip hb, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip hi, slice_skip hc, slice_head hl]
  · rw [show 244 = 32 + (32 + (8 + (8 + (2 + (2 + (2 + (10 + (48 + (8 + (8 + (8 + (32 + (32 + (12 + 0)))))))))))))) from rfl, slice_skip hv, slice_skip hn, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (zeros_length _), slice_skip hb, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip hi, slice_skip hc, slice_skip hl, slice_last (zeros_length _)]

theorem Entry.decode_encode (e : Entry) (h : e.Fits) : Entry.decode e.encode = some e := by
  obtain ⟨h1, h2, h3, h4, h5, h6, h7, h8, h9, h10, h11, h12, h13, h14, h15, h16⟩ := entry_offsets e h
  have p8 : (256 : Nat) ^ 8 = 2 ^ 64 := by decide
  have p2 : (256 : Nat) ^ 2 = 2 ^ 16 := by decide
  simp only [Entry.decode, e.encode_length h, h1, h2, h3, h4, h5, h6, h7, h8, h9, h10, h11, h12, h13, h14, h15, h16,
    and_self, ite_true,
    unle_le 8 _ (p8 ▸ h.stake), unle_le 8 _ (p8 ▸ h.accumulated), unle_le 2 _ (p2 ▸ h.inflationBps),
    unle_le 2 _ (p2 ▸ h.blockBps), unle_le 2 _ (p2 ▸ h.signer), unle_le 8 _ (p8 ▸ h.pending),
    unle_le 8 _ (p8 ▸ h.lastEpoch), unle_le 8 _ (p8 ▸ h.previous)]

theorem unle_slice_lt {d : Bytes} {o n : Nat} (h : o + n ≤ d.length) : unle (slice d o n) < 256 ^ n := by
  have := unle_lt (slice d o n); rwa [slice_length h] at this

theorem Entry.encode_decode {b : Bytes} {e : Entry} (h : Entry.decode b = some e) : e.Fits ∧ b = e.encode := by
  unfold Entry.decode at h
  split at h
  case isFalse => contradiction
  case isTrue c =>
    obtain ⟨hl, hp, ht⟩ := c
    have he := (Option.some.inj h).symm
    have L : ∀ o n, o + n ≤ 248 → (slice b o n).length = n := fun o n hn => slice_length (hl ▸ hn)
    have U : ∀ o n, o + n ≤ 248 → unle (slice b o n) < 256 ^ n := fun o n hn => unle_slice_lt (hl ▸ hn)
    subst he
    refine ⟨⟨L 0 32 (by omega), L 32 32 (by omega), U 64 8 (by omega), U 72 8 (by omega), U 80 2 (by omega),
      U 82 2 (by omega), U 84 2 (by omega), L 96 48 (by omega), U 144 8 (by omega), U 152 8 (by omega), U 160 8 (by omega),
      L 168 32 (by omega), L 200 32 (by omega), L 232 12 (by omega)⟩, ?_⟩
    simp only [Entry.encode, le_unle_of (L 64 8 (by omega)), le_unle_of (L 72 8 (by omega)), le_unle_of (L 80 2 (by omega)),
      le_unle_of (L 82 2 (by omega)), le_unle_of (L 84 2 (by omega)), le_unle_of (L 144 8 (by omega)),
      le_unle_of (L 152 8 (by omega)), le_unle_of (L 160 8 (by omega)), ← hp, ← ht]
    have e244 : b.drop 244 = slice b 244 4 := by
      rw [drop_split b 244 4, List.drop_eq_nil_of_le (by omega : b.length ≤ 244 + 4), List.append_nil]
    rw [← e244, ← drop_split b 232 12, ← drop_split b 200 32, ← drop_split b 168 32, ← drop_split b 160 8,
      ← drop_split b 152 8, ← drop_split b 144 8, ← drop_split b 96 48, ← drop_split b 86 10, ← drop_split b 84 2,
      ← drop_split b 82 2, ← drop_split b 80 2, ← drop_split b 72 8, ← drop_split b 64 8, ← drop_split b 32 32,
      ← drop_split b 0 32, List.drop_zero]

/-! ## The whole account -/

def decodeAll : Nat → Bytes → Option (List Entry)
  | 0, d => if d.isEmpty then some [] else none
  | n + 1, d => match Entry.decode (d.take 248) with
    | none => none
    | some e => match decodeAll n (d.drop 248) with
      | none => none
      | some es => some (e :: es)

theorem decodeAll_iff (n : Nat) (d : Bytes) (es : List Entry) :
    decodeAll n d = some es ↔ es.length = n ∧ (∀ e ∈ es, e.Fits) ∧ d = (es.map Entry.encode).flatten := by
  induction n generalizing d es with
  | zero =>
    simp only [decodeAll]
    constructor
    · intro h; split at h
      · have := Option.some.inj h; subst this; simp_all
      · contradiction
    · rintro ⟨h1, _, h3⟩
      have : es = [] := List.eq_nil_of_length_eq_zero h1
      subst this; simp_all
  | succ n ih =>
    simp only [decodeAll]
    constructor
    · intro h
      split at h
      · contradiction
      · next e he =>
        split at h
        · contradiction
        · next es' hes =>
          have := Option.some.inj h; subst this
          obtain ⟨h1, h2, h3⟩ := (ih _ _).mp hes
          obtain ⟨f1, f2⟩ := Entry.encode_decode he
          refine ⟨by simp [h1], ?_, ?_⟩
          · intro x hx; rcases List.mem_cons.mp hx with rfl | hx
            · exact f1
            · exact h2 x hx
          · simp only [List.map_cons, List.flatten_cons, ← h3, ← f2, List.take_append_drop]
    · rintro ⟨h1, h2, h3⟩
      match es, h1, h2, h3 with
      | e :: es, h1, h2, h3 =>
        have fe := h2 e (by simp)
        have hl := e.encode_length fe
        have t : d.take 248 = e.encode := by rw [h3]; simp [← hl]
        have r : d.drop 248 = (es.map Entry.encode).flatten := by rw [h3]; simp [← hl]
        have := (ih (d.drop 248) es).mpr ⟨by simpa using h1, fun x hx => h2 x (by simp [hx]), r⟩
        simp only [t, Entry.decode_encode e fe, this]

/-- "The data length MUST be exactly `32 + num_entries * 248` bytes" -/
theorem encode_length (s : Snapshot) (h : ∀ e ∈ s.entries, e.Fits) : s.encode.length = 32 + 248 * s.entries.length := by
  have : ∀ es : List Entry, (∀ e ∈ es, e.Fits) → ((es.map Entry.encode).flatten).length = 248 * es.length := by
    intro es hes
    induction es with
    | nil => rfl
    | cons e es ih =>
      simp only [List.map_cons, List.flatten_cons, List.length_append, List.length_cons,
        e.encode_length (hes e (by simp)), ih (fun x hx => hes x (by simp [hx]))]
      omega
  simp [Snapshot.encode, this _ h]
  omega

/-- The table of the header fields. -/
theorem header_offsets (s : Snapshot) : slice s.encode 0 4 = le 4 1 ∧ slice s.encode 4 4 = le 4 s.entries.length
    ∧ slice s.encode 8 8 = le 8 s.epoch ∧ slice s.encode 16 8 = le 8 s.total ∧ slice s.encode 24 8 = zeros 8
    ∧ s.encode.drop 32 = (s.entries.map Entry.encode).flatten := by
  unfold Snapshot.encode
  refine ⟨slice_head (le_length _ _), ?_, ?_, ?_, ?_, ?_⟩
  · rw [show slice _ 4 4 = slice _ (4 + 0) 4 from rfl, slice_skip (le_length _ _), slice_head (le_length _ _)]
  · rw [show slice _ 8 8 = slice _ (4 + (4 + 0)) 8 from rfl, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_head (le_length _ _)]
  · rw [show 16 = 4 + (4 + (8 + 0)) from rfl, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_head (le_length _ _)]
  · rw [show 24 = 4 + (4 + (8 + (8 + 0))) from rfl, slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_skip (le_length _ _), slice_head (zeros_length _)]
  · have dropSkip : ∀ (a b : Bytes) (k o : Nat), a.length = k → (a ++ b).drop (k + o) = b.drop o := by
      intro a b k o h; subst h; simp [List.drop_append]
    rw [show 32 = 4 + (4 + (8 + (8 + (8 + 0)))) from rfl, dropSkip _ _ _ _ (le_length _ _), dropSkip _ _ _ _ (le_length _ _),
      dropSkip _ _ _ _ (le_length _ _), dropSkip _ _ _ _ (le_length _ _), dropSkip _ _ _ _ (zeros_length _), List.drop_zero]

def decode (d : Bytes) : Option Snapshot :=
  let n := unle (slice d 4 4)
  if d.length = 32 + 248 * n ∧ slice d 0 4 = le 4 1 ∧ slice d 24 8 = zeros 8 then
    match decodeAll n (d.drop 32) with
    | none => none
    | some es => some { epoch := unle (slice d 8 8), total := unle (slice d 16 8), entries := es }
  else none

/-- **The decoder finds exactly the snapshot whose bytes these are.** -/
theorem decode_iff (d : Bytes) (s : Snapshot) : decode d = some s ↔ Is d s := by
  have p8 : (256 : Nat) ^ 8 = 2 ^ 64 := by decide
  have p4 : (256 : Nat) ^ 4 = 2 ^ 32 := by decide
  constructor
  · intro h
    simp only [decode] at h
    split at h
    case isFalse => contradiction
    case isTrue c =>
      obtain ⟨hl, hv, hz⟩ := c
      split at h
      · contradiction
      · next es hes =>
        have := (Option.some.inj h).symm; subst this
        obtain ⟨h1, h2, h3⟩ := (decodeAll_iff _ _ _).mp hes
        have L : ∀ o n, o + n ≤ 32 → (slice d o n).length = n := fun o n hn => slice_length (by omega)
        refine ⟨⟨p8 ▸ unle_slice_lt (by omega), p8 ▸ unle_slice_lt (by omega), ?_, h2⟩, ?_⟩
        · simp only [h1]; exact p4 ▸ unle_slice_lt (by omega)
        · simp only [Snapshot.encode, h1, ← h3, le_unle_of (L 8 8 (by omega)), le_unle_of (L 16 8 (by omega)),
            le_unle_of (L 4 4 (by omega)), ← hv, ← hz]
          rw [← drop_split d 24 8, ← drop_split d 16 8, ← drop_split d 8 8, ← drop_split d 4 4, ← drop_split d 0 4, List.drop_zero]
  · rintro ⟨f, rfl⟩
    obtain ⟨h1, h2, h3, h4, h5, h6⟩ := header_offsets s
    have hn : unle (slice s.encode 4 4) = s.entries.length := by rw [h2, unle_le 4 _ (p4 ▸ f.number)]
    have hes := (decodeAll_iff s.entries.length _ s.entries).mpr ⟨rfl, f.entries, rfl⟩
    simp only [decode, hn, encode_length s f.entries, h1, h5, h6, hes, and_self, ite_true, h3, h4,
      unle_le 8 _ (p8 ▸ f.epoch), unle_le 8 _ (p8 ▸ f.total)]

/-- **decode (encode x) = some x** -/
theorem decode_encode (s : Snapshot) (h : s.Fits) : decode s.encode = some s := (decode_iff _ _).mpr ⟨h, rfl⟩

/-- **The encoding is unique**: bytes are at most one snapshot, and a snapshot has exactly one row of bytes. -/
theorem one_encoding {d d' : Bytes} {s s' : Snapshot} (h : Is d s) : (Is d s' → s = s') ∧ (Is d' s → d = d') :=
  ⟨fun h' => Option.some.inj (((decode_iff _ _).mpr h).symm.trans ((decode_iff _ _).mpr h')), fun h' => h.2.trans h'.2.symm⟩

end EpochStakes
