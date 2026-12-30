/-
What a Solana message is, how it is written (`encode`), how it is read (`parse`).
Rules as in Agave (solana-message 6.0.0, solana-short-vec 3.3.0).
-/
namespace Reader

abbrev Bytes := List UInt8
/-- answer of a piece of the reader: value and the bytes that are left, or a refusal code -/
notation:max "Res" α:max => Except Nat (α × Bytes)

/-! ### The message -/

structure Ix where
  prog : UInt8
  accs : Bytes
  data : Bytes
deriving DecidableEq, Repr

structure Tab where
  key : Bytes
  wr  : Bytes
  ro  : Bytes
deriving DecidableEq, Repr

/-- limits that stand in a v1 message -/
structure Conf where
  fee  : Option Nat
  unit : Option Nat
  load : Option Nat
  heap : Option Nat
deriving DecidableEq, Repr

inductive Ext where
  | legacy
  | v0 (tabs : List Tab)
  | v1 (conf : Conf)
deriving DecidableEq, Repr

structure Msg where
  ext  : Ext
  ns   : UInt8            -- signers
  rs   : UInt8            -- read-only signers
  ru   : UInt8            -- read-only others
  keys : List Bytes
  hash : Bytes
  ixs  : List Ix
deriving DecidableEq, Repr

/-! ### Numbers as bytes -/

def leVal : Bytes → Nat
  | [] => 0
  | b :: r => b.toNat + 256 * leVal r

def leBytes : Nat → Nat → Bytes
  | 0, _ => []
  | w+1, n => UInt8.ofNat (n % 256) :: leBytes w (n / 256)

/-- compact-u16, shortest form -/
def encCompact (n : Nat) : Bytes :=
  if n < 128 then [UInt8.ofNat n]
  else if n < 16384 then [UInt8.ofNat (n % 128 + 128), UInt8.ofNat (n / 128)]
  else [UInt8.ofNat (n % 128 + 128), UInt8.ofNat (n / 128 % 128 + 128), UInt8.ofNat (n / 16384)]

/-! ### Writing -/

def encIx (i : Ix) : Bytes :=
  i.prog :: (encCompact i.accs.length ++ (i.accs ++ (encCompact i.data.length ++ i.data)))

def encTab (t : Tab) : Bytes :=
  t.key ++ (encCompact t.wr.length ++ (t.wr ++ (encCompact t.ro.length ++ t.ro)))

def encHead (i : Ix) : Bytes := i.prog :: UInt8.ofNat i.accs.length :: leBytes 2 i.data.length
def encBody (i : Ix) : Bytes := i.accs ++ i.data

def encOpt (w : Nat) : Option Nat → Bytes
  | none => []
  | some n => leBytes w n

def bitOf (k : Nat) : Option Nat → Nat
  | none => 0
  | some _ => k

def Conf.mask (c : Conf) : Nat := bitOf 3 c.fee + bitOf 4 c.unit + bitOf 8 c.load + bitOf 16 c.heap

def encode (m : Msg) : Bytes :=
  match m.ext with
  | .legacy =>
      m.ns :: m.rs :: m.ru :: (encCompact m.keys.length ++ (m.keys.flatten ++ (m.hash ++
        (encCompact m.ixs.length ++ (m.ixs.map encIx).flatten))))
  | .v0 tabs =>
      0x80 :: m.ns :: m.rs :: m.ru :: (encCompact m.keys.length ++ (m.keys.flatten ++ (m.hash ++
        (encCompact m.ixs.length ++ ((m.ixs.map encIx).flatten ++
          (encCompact tabs.length ++ (tabs.map encTab).flatten))))))
  | .v1 c =>
      0x81 :: m.ns :: m.rs :: m.ru :: UInt8.ofNat c.mask :: 0 :: 0 :: 0 :: (m.hash ++
        (UInt8.ofNat m.ixs.length :: UInt8.ofNat m.keys.length :: (m.keys.flatten ++
          (encOpt 8 c.fee ++ (encOpt 4 c.unit ++ (encOpt 4 c.load ++ (encOpt 4 c.heap ++
            ((m.ixs.map encHead).flatten ++ (m.ixs.map encBody).flatten))))))))

/-! ### Reading -/

def byte : Bytes → Res UInt8
  | [] => .error 1
  | x :: r => .ok (x, r)

def take (n : Nat) (b : Bytes) : Res Bytes :=
  if n ≤ b.length then .ok (b.take n, b.drop n) else .error 1

def compact : Bytes → Res Nat
  | [] => .error 1
  | a :: r =>
    if a.toNat < 128 then .ok (a.toNat, r) else
    match r with
    | [] => .error 1
    | b :: r =>
      if b.toNat = 0 then .error 2
      else if b.toNat < 128 then .ok (a.toNat - 128 + 128 * b.toNat, r) else
      match r with
      | [] => .error 1
      | c :: r =>
        if c.toNat = 0 then .error 2
        else if c.toNat < 4 then
          .ok (a.toNat - 128 + 128 * (b.toNat - 128) + 16384 * c.toNat, r)
        else .error 2

def rep {α : Type} (p : Bytes → Res α) : Nat → Bytes → Res (List α)
  | 0, b => .ok ([], b)
  | n+1, b => do
    let (a, b) ← p b
    let (as, b) ← rep p n b
    .ok (a :: as, b)

def ixP (b : Bytes) : Res Ix := do
  let (p, b) ← byte b
  let (na, b) ← compact b
  let (ac, b) ← take na b
  let (nd, b) ← compact b
  let (d, b) ← take nd b
  .ok (⟨p, ac, d⟩, b)

def tabP (b : Bytes) : Res Tab := do
  let (k, b) ← take 32 b
  let (nw, b) ← compact b
  let (w, b) ← take nw b
  let (nr, b) ← compact b
  let (r, b) ← take nr b
  if nw = 0 ∧ nr = 0 then .error 10 else .ok (⟨k, w, r⟩, b)

/-- the instructions of v1: the heads stand together, the accounts and the data behind them -/
def ixsV1 : Nat → Bytes → Bytes → Res (List Ix)
  | 0, _, pay => .ok ([], pay)
  | n+1, hs, pay => do
    let (p, hs) ← byte hs
    let (na, hs) ← byte hs
    let (nd, hs) ← take 2 hs
    let (ac, pay) ← take na.toNat pay
    let (d, pay) ← take (leVal nd) pay
    let (is, pay) ← ixsV1 n hs pay
    .ok (⟨p, ac, d⟩ :: is, pay)

def optP (on : Bool) (w : Nat) (b : Bytes) : Res (Option Nat) :=
  if on then do
    let (x, b) ← take w b
    .ok (some (leVal x), b)
  else .ok (none, b)

def endP {α : Type} (a : α) (b : Bytes) : Except Nat α :=
  if b = [] then .ok a else .error 4

/-- keys, blockhash and instructions as they stand in legacy and v0 -/
def bodyP (b : Bytes) : Res (UInt8 × UInt8 × List Bytes × Bytes × List Ix) := do
  let (rs, b) ← byte b
  let (ru, b) ← byte b
  let (nk, b) ← compact b
  let (ks, b) ← rep (take 32) nk b
  let (h, b) ← take 32 b
  let (ni, b) ← compact b
  let (is, b) ← rep ixP ni b
  .ok ((rs, ru, ks, h, is), b)

def bit (n : UInt8) (k : Nat) : Bool := n.toNat / 2^k % 2 = 1

def v1P (b : Bytes) : Res Msg := do
  let (ns, b) ← byte b
  let (rs, b) ← byte b
  let (ru, b) ← byte b
  let (k, b) ← byte b
  let (z, b) ← take 3 b
  if z ≠ [0, 0, 0] ∨ ¬ k.toNat < 32 ∨ bit k 0 ≠ bit k 1 then .error 8 else
  let (h, b) ← take 32 b
  let (ni, b) ← byte b
  let (nk, b) ← byte b
  let (ks, b) ← rep (take 32) nk.toNat b
  let (fee, b) ← optP (bit k 0) 8 b
  let (unit, b) ← optP (bit k 2) 4 b
  let (load, b) ← optP (bit k 3) 4 b
  let (heap, b) ← optP (bit k 4) 4 b
  let (hs, b) ← take (4 * ni.toNat) b
  let (is, b) ← ixsV1 ni.toNat hs b
  .ok (⟨.v1 ⟨fee, unit, load, heap⟩, ns, rs, ru, ks, h, is⟩, b)

def decode (b : Bytes) : Except Nat Msg := do
  let (v, b) ← byte b
  if v.toNat < 128 then do
    let ((rs, ru, ks, h, is), b) ← bodyP b
    endP ⟨.legacy, v, rs, ru, ks, h, is⟩ b
  else if v.toNat = 128 then do
    let (ns, b) ← byte b
    let ((rs, ru, ks, h, is), b) ← bodyP b
    let (nt, b) ← compact b
    let (ts, b) ← rep tabP nt b
    endP ⟨.v0 ts, ns, rs, ru, ks, h, is⟩ b
  else if v.toNat = 129 then do
    let (m, b) ← v1P b
    endP m b
  else .error 3

/-! ### Rules that are not about the form -/

def Msg.tabs (m : Msg) : List Tab :=
  match m.ext with
  | .v0 ts => ts
  | _ => []

def Tab.size (t : Tab) : Nat := t.wr.length + t.ro.length

/-- number of accounts, those out of lookup tables included -/
def Msg.total (m : Msg) : Nat := m.keys.length + (m.tabs.map Tab.size).sum

def checkIx (nk tot : Nat) (i : Ix) : Except Nat Unit :=
  if i.prog.toNat = 0 ∨ nk ≤ i.prog.toNat then .error 6
  else if i.accs.all (fun a => a.toNat < tot) then .ok ()
  else .error 7

def checkIxs (nk tot : Nat) : List Ix → Except Nat Unit
  | [] => .ok ()
  | i :: is => do checkIx nk tot i; checkIxs nk tot is

def check (m : Msg) : Except Nat Unit :=
  if m.keys.length < m.ns.toNat + m.ru.toNat ∨ m.ns.toNat ≤ m.rs.toNat then .error 5
  else if 256 < m.total then .error 11
  else checkIxs m.keys.length m.total m.ixs

/-- the reader: a message or a refusal code, for every byte string -/
def parse (b : Bytes) : Except Nat Msg :=
  if 4096 < b.length then .error 9 else do
    let m ← decode b
    check m
    .ok m

/-! ### Well formed, said without the reader -/

def optFits (w : Nat) : Option Nat → Prop
  | none => True
  | some n => n < 256 ^ w

/-- the form: everything has its size -/
def Shape (m : Msg) : Prop :=
  (∀ k ∈ m.keys, k.length = 32) ∧ m.hash.length = 32 ∧
  match m.ext with
  | .legacy => m.ns.toNat < 128 ∧ m.keys.length < 65536 ∧ m.ixs.length < 65536 ∧
      ∀ i ∈ m.ixs, i.accs.length < 65536 ∧ i.data.length < 65536
  | .v0 ts => m.keys.length < 65536 ∧ m.ixs.length < 65536 ∧
      (∀ i ∈ m.ixs, i.accs.length < 65536 ∧ i.data.length < 65536) ∧
      ts.length < 65536 ∧ ∀ t ∈ ts, t.key.length = 32 ∧ t.wr.length < 65536 ∧
        t.ro.length < 65536 ∧ ¬ (t.wr.length = 0 ∧ t.ro.length = 0)
  | .v1 c => m.keys.length < 256 ∧ m.ixs.length < 256 ∧
      (∀ i ∈ m.ixs, i.accs.length < 256 ∧ i.data.length < 65536) ∧
      optFits 8 c.fee ∧ optFits 4 c.unit ∧ optFits 4 c.load ∧ optFits 4 c.heap

/-- the rules of Agave's `sanitize` -/
def Rules (m : Msg) : Prop :=
  m.ns.toNat + m.ru.toNat ≤ m.keys.length ∧ m.rs.toNat < m.ns.toNat ∧ m.total ≤ 256 ∧
  ∀ i ∈ m.ixs, 0 < i.prog.toNat ∧ i.prog.toNat < m.keys.length ∧ ∀ a ∈ i.accs, a.toNat < m.total

def WellFormed (m : Msg) : Prop := Shape m ∧ Rules m ∧ (encode m).length ≤ 4096

end Reader
