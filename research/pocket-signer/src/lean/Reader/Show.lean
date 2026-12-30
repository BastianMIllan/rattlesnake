import Reader.Spec
/-
The plain words. The text is one string of bytes: a byte 1..7 begins a new row and gives its style, every other byte is
a character ($20-$7E). `rows` cuts it into rows of 20.
-/
namespace Reader

def T (s : String) : Bytes := s.toList.map (fun c => UInt8.ofNat c.toNat)

/-! ### Numbers -/

/-- digits, the lowest one first -/
def digitsLE (B : Nat) : Nat → Nat → List Nat
  | 0, _ => []
  | f+1, n => if n = 0 then [] else n % B :: digitsLE B f (n / B)

/-- digits as one writes them; 0 has none -/
def digs (B n : Nat) : List Nat := (digitsLE B n n).reverse

def dig10 (d : Nat) : UInt8 := UInt8.ofNat (48 + d)

def trim (l : List Nat) : List Nat := (l.reverse.dropWhile (· == 0)).reverse

/-- at least d+1 digits -/
def padded (d n : Nat) : List Nat := List.replicate (d + 1 - (digs 10 n).length) 0 ++ digs 10 n
def intPart (d n : Nat) : List Nat := (padded d n).take ((padded d n).length - d)
def fracPart (d n : Nat) : List Nat := trim ((padded d n).drop ((padded d n).length - d))

/-- n / 10^d, exact, no zeros at the end -/
def dec (d n : Nat) : Bytes :=
  (intPart d n).map dig10 ++
    (if fracPart d n = [] then [] else 0x2E :: (fracPart d n).map dig10)

def alphabet : Bytes := T "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"

def beVal (b : Bytes) : Nat := b.foldl (fun a x => 256 * a + x.toNat) 0

def b58 (b : Bytes) : Bytes :=
  (b.takeWhile (· == 0)).map (fun _ => 0x31) ++ (digs 58 (beVal b)).map (fun d => alphabet.getD d 0)

def hexd (n : Nat) : UInt8 := if n < 10 then UInt8.ofNat (48 + n) else UInt8.ofNat (55 + n)
def hex1 (x : UInt8) : Bytes := [hexd (x.toNat / 16), hexd (x.toNat % 16)]
def hex (b : Bytes) : Bytes := b.flatMap hex1

/-- text of a memo or a seed; what is not a plain character stands there as \hh -/
def esc1 (x : UInt8) : Bytes :=
  if 32 ≤ x.toNat ∧ x.toNat < 127 ∧ x.toNat ≠ 92 then [x] else 92 :: hex1 x
def esc (b : Bytes) : Bytes := b.flatMap esc1

/-! ### Known instructions, as data -/

inductive Kind where
  | num (w d : Nat) (suf : Bytes)      -- number of w bytes, d decimals, unit
  | pos (suf : Bytes)                  -- i64 that is not negative
  | numd (suf : Bytes)                 -- u64 and behind it a byte with the number of decimals
  | key | okey                         -- address; 0 or 1 + address
  | str | rest                         -- text with u64 length; everything that is left, as text
  | enum (w : Nat) (names : List Bytes)

structure Tmpl where
  tag : Bytes
  title : Bytes
  fields : List (Bytes × Kind)
  accs : List Bytes

structure Group where
  sub : Nat                 -- number of its subroutine in the cartridge, means nothing here
  key : Bytes
  name : Bytes
  tmpls : List Tmpl

/-- code 20: this pattern does not fit, try the next one (never leaves the reader) -/
def fieldP : Kind → Bytes → Res Bytes
  | .num w d suf, b => do
    let (x, b) ← take w b
    .ok (4 :: dec d (leVal x) ++ suf, b)
  | .pos suf, b => do
    let (x, b) ← take 8 b
    if 128 ≤ (x.getD 7 0).toNat then .error 20 else .ok (4 :: dec 0 (leVal x) ++ suf, b)
  | .numd suf, b => do
    let (x, b) ← take 8 b
    let (e, b) ← byte b
    .ok (4 :: dec e.toNat (leVal x) ++ suf, b)
  | .key, b => do
    let (x, b) ← take 32 b
    .ok (5 :: b58 x, b)
  | .okey, b => do
    let (e, b) ← byte b
    if e.toNat = 0 then .ok (T "\x04NONE", b) else if e.toNat = 1 then do
      let (x, b) ← take 32 b
      .ok (5 :: b58 x, b)
    else .error 20
  | .str, b => do
    let (n, b) ← take 2 b
    let (z, b) ← take 6 b
    if z ≠ [0,0,0,0,0,0] then .error 20 else do
    let (t, b) ← take (leVal n) b
    .ok (4 :: esc t, b)
  | .rest, b => .ok (4 :: esc b, [])
  | .enum w names, b => do
    let (v, b) ← byte b
    let (z, b) ← take (w - 1) b
    if z ≠ List.replicate (w - 1) 0 then .error 20 else
    match names[v.toNat]? with
    | some nm => .ok (4 :: nm, b)
    | none => .error 20

def fieldsP : List (Bytes × Kind) → Bytes → Res Bytes
  | [], b => .ok ([], b)
  | (lab, k) :: fs, b => do
    let (t, b) ← fieldP k b
    let (ts, b) ← fieldsP fs b
    .ok (lab ++ t ++ ts, b)

/-! ### Accounts -/

/-- looks for the k-th entry (k from 1; 0 = already found) in one list of table j -/
def step (l : Bytes) (j k : Nat) : Bytes × Nat :=
  if k = 0 then ([], 0)
  else if k ≤ l.length then
    (T "\x06TABLE " ++ dec 0 (j + 1) ++ T " ENTRY " ++ dec 0 (l.getD (k - 1) 0).toNat, 0)
  else ([], k - l.length)

def walk (sel : Tab → Bytes) : List Tab → Nat → Nat → Bytes × Nat
  | [], _, k => ([], k)
  | t :: ts, j, k =>
    let r := step (sel t) j k
    let q := walk sel ts (j + 1) r.2
    (r.1 ++ q.1, q.2)

/-- account number a: its address, or table and entry (first all writable ones, then all read-only ones) -/
def acct (m : Msg) (a : Nat) : Bytes :=
  if a < m.keys.length then 5 :: b58 (m.keys.getD a [])
  else
    let r := walk Tab.wr m.tabs 0 (a - m.keys.length + 1)
    r.1 ++ (walk Tab.ro m.tabs 0 r.2).1

/-- the named accounts, then the others -/
def acctsText (m : Msg) : List Bytes → Bytes → Bytes
  | [], as => as.flatMap (fun a => T "\x03OTHER ACCOUNT" ++ acct m a.toNat)
  | _, [] => []
  | l :: ls, a :: as => l ++ acct m a.toNat ++ acctsText m ls as

/-! ### Instructions -/

def tmplP (m : Msg) (t : Tmpl) (i : Ix) : Except Nat Bytes :=
  if ¬ t.tag.isPrefixOf i.data then .error 20
  else if i.accs.length < t.accs.length then .error 20
  else do
    let (tx, r) ← fieldsP t.fields (i.data.drop t.tag.length)
    if r ≠ [] then .error 20 else .ok (t.title ++ tx ++ acctsText m t.accs i.accs)

/-- accounts and data as they are -/
def numbered (m : Msg) : Nat → Bytes → Bytes
  | _, [] => []
  | j, a :: as => T "\x03ACCOUNT " ++ dec 0 (j + 1) ++ acct m a.toNat ++ numbered m (j + 1) as

def raw (m : Msg) (i : Ix) : Bytes :=
  T "\x03PROGRAM" ++ 5 :: b58 (m.keys.getD i.prog.toNat []) ++ numbered m 0 i.accs ++
  T "\x03DATA BYTES: " ++ dec 0 i.data.length ++ (if i.data = [] then [] else 7 :: hex i.data)

def warn : Bytes := T "\x06THIS DEVICE CANNOT\x06TELL WHAT IT DOES"

def firstFit (m : Msg) (i : Ix) (name : Bytes) : List Tmpl → Bytes
  | [] => T "\x02UNKNOWN CALL" ++ name ++ warn ++ raw m i
  | t :: ts => match tmplP m t i with
    | .ok x => x
    | .error _ => firstFit m i name ts

def showIx (m : Msg) (i : Ix) : List Group → Bytes
  | [] => T "\x02UNKNOWN PROGRAM" ++ warn ++ raw m i
  | g :: gs => if g.key.isPrefixOf (m.keys.getD i.prog.toNat []) then firstFit m i g.name g.tmpls else showIx m i gs

def showIxs (m : Msg) (gs : List Group) : Nat → List Ix → Bytes
  | _, [] => []
  | j, i :: is => T "\x01INSTRUCTION " ++ dec 0 (j + 1) ++ T " OF " ++ dec 0 m.ixs.length ++
      showIx m i gs ++ showIxs m gs (j + 1) is

/-! ### The whole message -/

def optText (lab : Bytes) (d : Nat) (suf : Bytes) : Option Nat → Bytes
  | none => []
  | some n => lab ++ 4 :: dec d n ++ suf

def headText (m : Msg) : Bytes :=
  match m.ext with
  | .legacy => T "\x01LEGACY TRANSACTION"
  | .v0 _ => T "\x01V0 TRANSACTION"
  | .v1 _ => T "\x01V1 TRANSACTION"

def confText (m : Msg) : Bytes :=
  match m.ext with
  | .v1 c =>
    optText (T "\x03PRIORITY FEE") 9 (T " SOL") c.fee ++
    optText (T "\x03COMPUTE UNIT LIMIT") 0 [] c.unit ++
    optText (T "\x03LOADED DATA LIMIT") 0 (T " BYTES") c.load ++
    optText (T "\x03HEAP") 0 (T " BYTES") c.heap
  | _ => []

/-- what the account with number j may do -/
def role (ns rs ru nk j : Nat) : Bytes :=
  if j < ns then (if j + rs < ns then T " SIGN+WRITE" else T " SIGN")
  else (if j + ru < nk then T " WRITE" else T " READ")

def showKeys (ns rs ru nk : Nat) : Nat → List Bytes → Bytes
  | _, [] => []
  | j, k :: ks => T "\x03KEY " ++ dec 0 j ++ role ns rs ru nk j ++ 5 :: b58 k ++ showKeys ns rs ru nk (j + 1) ks

def entries (b : Bytes) : Bytes := b.flatMap (fun a => dec 0 a.toNat ++ [0x20])

def showTabs : Nat → List Tab → Bytes
  | _, [] => []
  | j, t :: ts => T "\x01LOOKUP TABLE " ++ dec 0 (j + 1) ++ 5 :: b58 t.key ++
      T "\x03WRITABLE ENTRIES\x04" ++ entries t.wr ++ T "\x03READ-ONLY ENTRIES\x04" ++ entries t.ro ++
      showTabs (j + 1) ts

def showMsg (gs : List Group) (m : Msg) : Bytes :=
  headText m ++ T "\x03FEE PAYER" ++ 5 :: b58 (m.keys.getD 0 []) ++ confText m ++
  showIxs m gs 0 m.ixs ++
  T "\x01DETAILS\x03SIGNATURES NEEDED\x04" ++ dec 0 m.ns.toNat ++
  T "\x03BLOCKHASH OR NONCE\x05" ++ b58 m.hash ++
  showKeys m.ns.toNat m.rs.toNat m.ru.toNat m.keys.length 0 m.keys ++ showTabs 0 m.tabs ++
  T "\x01END OF MESSAGE"

def reasons : List (Nat × Bytes) := [
  (1, T "\x04IT ENDS TOO EARLY"),
  (2, T "\x04A LENGTH IS NOT IN\x04ITS SHORTEST FORM"),
  (3, T "\x04UNKNOWN VERSION"),
  (4, T "\x04BYTES BEHIND THE END"),
  (5, T "\x04IMPOSSIBLE HEADER"),
  (6, T "\x04WRONG PROGRAM NUMBER"),
  (7, T "\x04AN ACCOUNT NUMBER\x04DOES NOT EXIST"),
  (8, T "\x04UNKNOWN LIMIT BITS"),
  (9, T "\x04LONGER THAN 4096\x04BYTES"),
  (10, T "\x04A LOOKUP TABLE\x04WITHOUT ENTRIES"),
  (11, T "\x04MORE THAN 256\x04ACCOUNTS")]

def reasonOf (c : Nat) : List (Nat × Bytes) → Bytes
  | [] => []
  | (n, t) :: l => if c = n then t else reasonOf c l

def refusal (c : Nat) : Bytes := T "\x06REFUSED\x06DO NOT SIGN\x03REASON" ++ reasonOf c reasons

/-- status and text for every byte string -/
def readText (gs : List Group) (b : Bytes) : Nat × Bytes :=
  match parse b with
  | .ok m => (0, showMsg gs m)
  | .error c => (c, refusal c)

/-! ### Rows of 20 -/

structure Row where
  style : UInt8
  text : Bytes
deriving DecidableEq, Repr

def newRow : Row → UInt8 → Row ⊕ (Row × Row)
  | ⟨s, t⟩, c => if c.toNat < 32 then .inr (⟨s, t⟩, ⟨c, []⟩)
    else if t.length < 20 then .inl ⟨s, t ++ [c]⟩ else .inr (⟨s, t⟩, ⟨s ||| 0x80, [c]⟩)

def rowsFrom : Row → Bytes → List Row
  | r, [] => [r]
  | r, c :: cs => match newRow r c with
    | .inl r' => rowsFrom r' cs
    | .inr (r, r') => r :: rowsFrom r' cs

def rows : Bytes → List Row
  | [] => []
  | c :: cs => rowsFrom ⟨c, []⟩ cs

end Reader
