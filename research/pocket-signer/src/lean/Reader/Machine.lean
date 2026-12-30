import Reader.Show
/-
The reading machine: number registers, registers for pieces of the message, one text output.
`run` is its meaning, `code` turns a program into the bytes that stand in the cartridge.
On the Game Boy a piece (`Bytes`) is an address and a length inside the message.
-/
namespace Reader

inductive NR where
  | p | a | b | v | ns | rs | ru | nk | ni | nt | tot | i | j | e
deriving DecidableEq, Repr
inductive SR where
  | inp | pay | pay0 | keys | hash | ixs | tabs | acc | dat | t | u | fee | uni | loa | hea
deriving DecidableEq, Repr

structure St where
  n : NR → Nat
  s : SR → Bytes
  out : Bytes

def upd {α β : Type} [DecidableEq α] (f : α → β) (k : α) (x : β) : α → β := fun y => if y = k then x else f y

def St.setN (s : St) (r : NR) (x : Nat) : St := { s with n := upd s.n r x }
def St.setS (s : St) (r : SR) (x : Bytes) : St := { s with s := upd s.s r x }
def St.say (s : St) (x : Bytes) : St := { s with out := s.out ++ x }

inductive Cond where
  | ltc (n : NR) (k : Nat)
  | eqc (n : NR) (k : Nat)
  | le (n m : NR)
  | all (s : SR) (n : NR)
  | empty (s : SR)
  | pre (s : SR) (b : Bytes)
  | bitn (n : NR) (k : Nat)

def Cond.eval (st : St) : Cond → Bool
  | .ltc n k => decide (st.n n < k)
  | .eqc n k => decide (st.n n = k)
  | .le n m => decide (st.n n ≤ st.n m)
  | .all s n => (st.s s).all (fun a => decide (a.toNat < st.n n))
  | .empty s => decide (st.s s = [])
  | .pre s b => b.isPrefixOf (st.s s)
  | .bitn n k => decide (st.n n / 2^k % 2 = 1)

inductive Op where
  | tk (d : SR) (n : NR) (k : Nat)     -- d := the next n*k bytes
  | tkc (d : SR) (k : Nat)             -- d := the next k bytes
  | byt (d : NR)
  | co (d : NR)                        -- compact-u16
  | word (d : NR)
  | movs (d s : SR)
  | movn (d s : NR)
  | setn (d : NR) (k : Nat)
  | addn (d s : NR)
  | addc (d : NR) (k : Nat)
  | subn (d s : NR)
  | len (d : NR) (s : SR)
  | nth32 (d s : SR) (n : NR)          -- d := the n-th 32 bytes of s
  | nthb (d : NR) (s : SR) (n : NR)    -- d := byte number n of s
  | txt (b : Bytes)
  | b58s (s : SR)
  | hexs (s : SR)
  | escs (s : SR)
  | decs (s : SR) (k : Nat)            -- the number in s, k decimals
  | decr (s : SR) (n : NR)             -- the same, decimals out of a register
  | decn (n : NR)
  | fail (e : Nat)

def lift {α : Type} (s : St) (r : Res α) (f : St → α → St) : Except Nat St :=
  match r with
  | .error e => .error e
  | .ok (a, b) => .ok (f (s.setS .inp b) a)

def Op.run (s : St) : Op → Except Nat St
  | .tk d n k => lift s (Reader.take (k * s.n n) (s.s .inp)) (·.setS d ·)
  | .tkc d k => lift s (Reader.take k (s.s .inp)) (·.setS d ·)
  | .byt d => lift s (Reader.byte (s.s .inp)) (fun s x => s.setN d x.toNat)
  | .co d => lift s (Reader.compact (s.s .inp)) (·.setN d ·)
  | .word d => lift s (Reader.take 2 (s.s .inp)) (fun s x => s.setN d (leVal x))
  | .movs d r => .ok (s.setS d (s.s r))
  | .movn d r => .ok (s.setN d (s.n r))
  | .setn d k => .ok (s.setN d k)
  | .addn d r => .ok (s.setN d (s.n d + s.n r))
  | .addc d k => .ok (s.setN d (s.n d + k))
  | .subn d r => .ok (s.setN d (s.n d - s.n r))
  | .len d r => .ok (s.setN d (s.s r).length)
  | .nth32 d r n => .ok (s.setS d (((s.s r).drop (32 * s.n n)).take 32))
  | .nthb d r n => .ok (s.setN d ((s.s r).getD (s.n n) 0).toNat)
  | .txt b => .ok (s.say b)
  | .b58s r => .ok (s.say (Reader.b58 (s.s r)))
  | .hexs r => .ok (s.say (Reader.hex (s.s r)))
  | .escs r => .ok (s.say (Reader.esc (s.s r)))
  | .decs r k => .ok (s.say (Reader.dec k (leVal (s.s r))))
  | .decr r n => .ok (s.say (Reader.dec (s.n n) (leVal (s.s r))))
  | .decn n => .ok (s.say (Reader.dec 0 (s.n n)))
  | .fail e => .error e

inductive P where
  | nop
  | op (o : Op)
  | seq (a b : P)
  | ite (c : Cond) (a b : P)
  | scope (a : P)                 -- afterwards only inp, pay, tot and the text are new
  | look (a : P)                  -- afterwards only the text is new
  | call (k : Nat) (a : P)        -- the same as look; the code of a stands once, as subroutine k
  | loop (n i : NR) (a : P)       -- i = 0, 1, .. ; every turn is a scope
  | orelse (a b : P)              -- if a fails, everything is as before and b runs

infixr:65 " ;; " => P.seq
instance : Coe Op P := ⟨P.op⟩

/-- `s` with the lasting registers of `t` -/
def keep (s t : St) : St :=
  { n := upd s.n .tot (t.n .tot)
    s := upd (upd s.s .inp (t.s .inp)) .pay (t.s .pay)
    out := t.out }

def turns (f : St → Except Nat St) (i : NR) : Nat → Nat → St → Except Nat St
  | 0, _, s => .ok s
  | c+1, k, s => match f (s.setN i k) with
    | .error e => .error e
    | .ok t => turns f i c (k+1) (keep s t)

def run : P → St → Except Nat St
  | .nop, s => .ok s
  | .op o, s => o.run s
  | .seq a b, s => match run a s with
    | .error e => .error e
    | .ok t => run b t
  | .ite c a b, s => if c.eval s then run a s else run b s
  | .scope a, s => match run a s with
    | .error e => .error e
    | .ok t => .ok (keep s t)
  | .look a, s => match run a s with
    | .error e => .error e
    | .ok t => .ok { s with out := t.out }
  | .call _ a, s => match run a s with
    | .error e => .error e
    | .ok t => .ok { s with out := t.out }
  | .loop n i a, s => turns (run a) i (s.n n) 0 s
  | .orelse a b, s => match run a s with
    | .ok t => .ok t
    | .error _ => run b s

/-! ### Bytes for the cartridge -/

def NR.no : NR → UInt8
  | .p => 0 | .a => 1 | .b => 2 | .v => 3 | .ns => 4 | .rs => 5 | .ru => 6 | .nk => 7 | .ni => 8 | .nt => 9
  | .tot => 10 | .i => 11 | .j => 12 | .e => 13
def SR.no : SR → UInt8
  | .inp => 0 | .pay => 1 | .pay0 => 2 | .keys => 3 | .hash => 4 | .ixs => 5 | .tabs => 6 | .acc => 7 | .dat => 8
  | .t => 9 | .u => 10 | .fee => 11 | .uni => 12 | .loa => 13 | .hea => 14

/-- a register is given by the low byte of its address: numbers at $C100, pieces (address, length) at $C120 -/
def NR.at (r : NR) : UInt8 := 2 * r.no
def SR.at (r : SR) : UInt8 := 0x20 + 4 * r.no

def u16 (n : Nat) : Bytes := [UInt8.ofNat (n % 256), UInt8.ofNat (n / 256)]

def Op.code : Op → Bytes
  | .tk d n k => [1, d.at, n.at, UInt8.ofNat k]
  | .tkc d k => [2, d.at, UInt8.ofNat k]
  | .byt d => [3, d.at]
  | .co d => [4, d.at]
  | .word d => [5, d.at]
  | .movs d s => [6, d.at, s.at]
  | .movn d s => [7, d.at, s.at]
  | .setn d k => [8, d.at] ++ u16 k
  | .addn d s => [9, d.at, s.at]
  | .addc d k => [10, d.at] ++ u16 k
  | .subn d s => [11, d.at, s.at]
  | .len d s => [12, d.at, s.at]
  | .nth32 d s n => [13, d.at, s.at, n.at]
  | .nthb d s n => [14, d.at, s.at, n.at]
  | .txt b => [15, UInt8.ofNat b.length] ++ b
  | .b58s s => [16, s.at]
  | .hexs s => [17, s.at]
  | .escs s => [18, s.at]
  | .decs s k => [19, s.at, UInt8.ofNat k]
  | .decr s n => [20, s.at, n.at]
  | .decn n => [21, n.at]
  | .fail e => [22, UInt8.ofNat e]

def Cond.code : Cond → Bytes
  | .ltc n k => [23, n.at] ++ u16 k
  | .eqc n k => [24, n.at] ++ u16 k
  | .le n m => [25, n.at, m.at]
  | .all s n => [26, s.at, n.at]
  | .empty s => [27, s.at]
  | .pre s b => [28, s.at, UInt8.ofNat b.length] ++ b
  | .bitn n k => [29, n.at, UInt8.ofNat (2^k)]

/-- 0 = end, 30 = jump, 31 scope, 32 its end, 33 look, 34 its end, 35 loop, 36 its end, 37 orelse, 38 its end,
39 call of a subroutine, 40 its end -/
def code : P → Bytes
  | .nop => []
  | .op o => o.code
  | .seq a b => code a ++ code b
  | .ite c a b =>
      let x := code a; let y := code b
      if y = [] then c.code ++ u16 x.length ++ x
      else c.code ++ u16 (x.length + 3) ++ x ++ [30] ++ u16 y.length ++ y
  | .scope a => [31] ++ code a ++ [32]
  | .look a => [33] ++ code a ++ [34]
  | .call k _ => [39, UInt8.ofNat k]
  | .loop n i a => let x := code a; [35, n.at, i.at] ++ u16 (x.length + 1) ++ x ++ [36]
  | .orelse a b => let x := code a; let y := code b; [37] ++ u16 (x.length + 3) ++ x ++ [38] ++ u16 y.length ++ y

/-- sizes that the bytes can hold, and the multipliers that the cartridge can do -/
def Op.fits : Op → Bool
  | .tk _ _ k => k == 1 || k == 4 || k == 32
  | .tkc _ k => k < 256 | .setn _ k => k < 65536 | .addc _ k => k < 65536
  | .txt b => b.length < 256 | .decs _ k => k < 256 | .fail e => 0 < e && e < 255 | _ => true
def Cond.fits : Cond → Bool
  | .ltc _ k => k < 65536 | .eqc _ k => k < 65536 | .pre _ b => b.length < 256 | .bitn _ k => k < 8 | _ => true
def P.fits : P → Bool
  | .nop => true | .op o => o.fits | .seq a b => a.fits && b.fits
  | .ite c a b => c.fits && a.fits && b.fits
  | .scope a => a.fits | .look a => a.fits | .call k a => k < 128 && a.fits | .loop _ _ a => a.fits
  | .orelse a b => a.fits && b.fits

/-- every call finds its own code under its number -/
def P.calls (subs : List P) : P → Bool
  | .nop => true | .op _ => true
  | .seq a b => a.calls subs && b.calls subs
  | .ite _ a b => a.calls subs && b.calls subs
  | .scope a => a.calls subs | .look a => a.calls subs | .loop _ _ a => a.calls subs
  | .call k a => (match subs[k]? with | some b => code b == code a | none => false) && a.calls subs
  | .orelse a b => a.calls subs && b.calls subs

/-- how many frames can be open at the same time -/
def P.depth : P → Nat
  | .nop => 0 | .op _ => 0
  | .seq a b => max a.depth b.depth
  | .ite _ a b => max a.depth b.depth
  | .scope a => a.depth + 1 | .look a => a.depth + 1 | .loop _ _ a => a.depth + 1 | .call _ a => a.depth + 1
  | .orelse a b => max (a.depth + 1) b.depth

def zeroSt : St := ⟨fun _ => 0, fun _ => [], []⟩

end Reader
