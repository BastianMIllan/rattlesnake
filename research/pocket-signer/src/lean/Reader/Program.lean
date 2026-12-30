import Reader.Machine
import Reader.Table
/- The program of the reading machine. -/
namespace Reader
open Op Cond

def need (c : Cond) (e : Nat) : P := .ite c .nop (.op (.fail e))
def deny (c : Cond) (e : Nat) : P := .ite c (.op (.fail e)) .nop

/-! ### Reading one instruction and one table -/
def ixA : P := byt .p ;; co .a ;; tk .acc .a 1 ;; co .a ;; tk .dat .a 1
def ixB : P := byt .p ;; byt .a ;; word .b ;; movs .t .inp ;; movs .inp .pay ;; tk .acc .a 1 ;; tk .dat .b 1 ;;
  movs .pay .inp ;; movs .inp .t
def rdIx : P := .ite (eqc .v 129) ixB ixA
def rdTab : P := tkc .hea 32 ;; co .a ;; tk .t .a 1 ;; co .b ;; tk .u .b 1

/-! ### First pass: the form -/
def headC : P := byt .rs ;; byt .ru ;; co .nk ;; tk .keys .nk 32 ;; tkc .hash 32 ;; co .ni ;;
  movs .ixs .inp ;; .loop .ni .i ixA
def tabC : P := rdTab ;; .ite (eqc .a 0) (deny (eqc .b 0) 10) .nop ;; addn .tot .a ;; addn .tot .b
def finC : P := need (empty .inp) 4
def legacyC : P := movn .ns .v ;; headC ;; movn .tot .nk ;; finC
def v0C : P := byt .ns ;; headC ;; movn .tot .nk ;; co .nt ;; movs .tabs .inp ;; .loop .nt .j tabC ;; finC
def optC (k : Nat) (r : SR) (w : Nat) : P := .ite (bitn .a k) (tkc r w) .nop
def v1C : P := byt .ns ;; byt .rs ;; byt .ru ;; byt .a ;; tkc .t 3 ;; need (pre .t [0,0,0]) 8 ;; need (ltc .a 32) 8 ;;
  .ite (bitn .a 0) (need (bitn .a 1) 8) (deny (bitn .a 1) 8) ;;
  tkc .hash 32 ;; byt .ni ;; byt .nk ;; tk .keys .nk 32 ;; movn .tot .nk ;;
  optC 0 .fee 8 ;; optC 2 .uni 4 ;; optC 3 .loa 4 ;; optC 4 .hea 4 ;;
  tk .ixs .ni 4 ;; movs .pay .inp ;; movs .pay0 .inp ;; movs .inp .ixs ;; .loop .ni .i ixB ;; movs .inp .pay ;; finC
def formC : P := byt .v ;;
  .ite (ltc .v 128) legacyC (.ite (eqc .v 128) v0C (.ite (eqc .v 129) v1C (.op (.fail 3))))

/-! ### Second pass: the rules -/
def checkC : P := movn .a .ns ;; addn .a .ru ;; need (le .a .nk) 5 ;; deny (le .ns .rs) 5 ;; need (ltc .tot 257) 11 ;;
  movs .inp .ixs ;; movs .pay .pay0 ;;
  .loop .ni .i (rdIx ;; deny (eqc .p 0) 6 ;; deny (le .nk .p) 6 ;; need (all .acc .tot) 7)

/-! ### Third pass: the words -/
/-- one list (register t, its length in a) of table j; tot = k -/
def stepC : P := .ite (eqc .tot 0) .nop
  (.ite (le .tot .a)
    (setn .b 1 ;; subn .tot .b ;; nthb .b .t .tot ;; txt (T "\x06TABLE ") ;; addc .j 1 ;; decn .j ;; txt (T " ENTRY ") ;;
      decn .b ;; setn .tot 0)
    (subn .tot .a))
def walkC : P := movn .tot .a ;; subn .tot .nk ;; addc .tot 1 ;;
  movs .inp .tabs ;; .loop .nt .j (rdTab ;; stepC) ;;
  movs .inp .tabs ;; .loop .nt .j (rdTab ;; movs .t .u ;; movn .a .b ;; stepC)
/-- account number a -/
def acctB : P := .ite (le .nk .a) walkC (nth32 .t .keys .a ;; txt [5] ;; b58s .t)
def acctC : P := .call 0 acctB

def namesC : List Bytes → Nat → P
  | [], _ => .op (.fail 20)
  | nm :: ns, k => .ite (eqc .a k) (txt nm) (namesC ns (k+1))

def fieldC : Kind → P
  | .num w d suf => tkc .t w ;; txt [4] ;; decs .t d ;; txt suf
  | .pos suf => tkc .t 8 ;; setn .b 7 ;; nthb .b .t .b ;; need (ltc .b 128) 20 ;; txt [4] ;; decs .t 0 ;; txt suf
  | .numd suf => tkc .t 8 ;; byt .b ;; txt [4] ;; decr .t .b ;; txt suf
  | .key => tkc .t 32 ;; txt [5] ;; b58s .t
  | .okey => byt .b ;; .ite (eqc .b 0) (txt (T "\x04NONE"))
      (.ite (eqc .b 1) (tkc .t 32 ;; txt [5] ;; b58s .t) (.op (.fail 20)))
  | .str => word .b ;; tkc .t 6 ;; need (pre .t [0,0,0,0,0,0]) 20 ;; tk .t .b 1 ;; txt [4] ;; escs .t
  | .rest => txt [4] ;; escs .inp ;; len .b .inp ;; tk .t .b 1
  | .enum w ns => byt .a ;; tkc .t (w-1) ;; need (pre .t (List.replicate (w-1) 0)) 20 ;; txt [4] ;; namesC ns 0

def fieldsC : List (Bytes × Kind) → P
  | [] => .nop
  | (lab, k) :: fs => txt lab ;; .scope (fieldC k) ;; fieldsC fs

def restB : P := len .b .inp ;; .loop .b .i (txt (T "\x03OTHER ACCOUNT") ;; byt .a ;; acctC)
def restC : P := .call 1 restB
def acctsC : List Bytes → P
  | [] => restC
  | l :: ls => .ite (empty .inp) .nop (txt l ;; byt .a ;; acctC ;; acctsC ls)

def tmplC (t : Tmpl) : P := .look (need (pre .dat t.tag) 20 ;; len .a .acc ;; deny (ltc .a t.accs.length) 20 ;;
  movs .inp .dat ;; tkc .t t.tag.length ;; txt t.title ;; fieldsC t.fields ;; need (empty .inp) 20 ;;
  movs .inp .acc ;; acctsC t.accs)

/-- program address in t -/
def rawB : P := txt (T "\x03PROGRAM") ;; txt [5] ;; b58s .t ;; movs .inp .acc ;; len .b .inp ;;
  .loop .b .i (byt .a ;; txt (T "\x03ACCOUNT ") ;; addc .i 1 ;; decn .i ;; acctC) ;;
  txt (T "\x03DATA BYTES: ") ;; len .b .dat ;; decn .b ;; .ite (empty .dat) .nop (txt [7] ;; hexs .dat)
def rawC : P := .call 2 rawB

def firstC (name : Bytes) : List Tmpl → P
  | [] => txt (T "\x02UNKNOWN CALL") ;; txt name ;; txt warn ;; rawC
  | t :: ts => .orelse (tmplC t) (firstC name ts)

def groupsC : List Group → P
  | [] => txt (T "\x02UNKNOWN PROGRAM") ;; txt warn ;; rawC
  | g :: gs => .ite (pre .t g.key) (.call g.sub (firstC g.name g.tmpls)) (groupsC gs)

/-- the subroutines in the cartridge -/
def subs (gs : List Group) : List P := [acctB, restB, rawB] ++
  (List.range 20).filterMap (fun k => (gs.find? (·.sub == k + 3)).map (fun g => firstC g.name g.tmpls))

def showIxC (gs : List Group) : P := nth32 .t .keys .p ;; groupsC gs

def optTextC (r : SR) (lab : Bytes) (d : Nat) (suf : Bytes) : P :=
  .ite (empty r) .nop (txt lab ;; txt [4] ;; decs r d ;; txt suf)

def confC : P := .ite (eqc .v 129)
  (optTextC .fee (T "\x03PRIORITY FEE") 9 (T " SOL") ;; optTextC .uni (T "\x03COMPUTE UNIT LIMIT") 0 [] ;;
   optTextC .loa (T "\x03LOADED DATA LIMIT") 0 (T " BYTES") ;; optTextC .hea (T "\x03HEAP") 0 (T " BYTES")) .nop

def keyC : P := tkc .t 32 ;; txt (T "\x03KEY ") ;; decn .j ;; movn .a .j ;; addc .a 1 ;;
  .ite (le .a .ns)
    (addn .a .rs ;; .ite (le .a .ns) (txt (T " SIGN+WRITE")) (txt (T " SIGN")))
    (addn .a .ru ;; .ite (le .a .nk) (txt (T " WRITE")) (txt (T " READ"))) ;;
  txt [5] ;; b58s .t

def entriesC (r : SR) (n : NR) : P := .look (movs .inp r ;; .loop n .i (byt .a ;; decn .a ;; txt [0x20]))
def tabTextC : P := rdTab ;; txt (T "\x01LOOKUP TABLE ") ;; addc .j 1 ;; decn .j ;; txt [5] ;; b58s .hea ;;
  txt (T "\x03WRITABLE ENTRIES\x04") ;; entriesC .t .a ;; txt (T "\x03READ-ONLY ENTRIES\x04") ;; entriesC .u .b

def showC (gs : List Group) : P :=
  .ite (ltc .v 128) (txt (T "\x01LEGACY TRANSACTION"))
    (.ite (eqc .v 128) (txt (T "\x01V0 TRANSACTION")) (txt (T "\x01V1 TRANSACTION"))) ;;
  txt (T "\x03FEE PAYER") ;; setn .a 0 ;; nth32 .t .keys .a ;; txt [5] ;; b58s .t ;; confC ;;
  movs .inp .ixs ;; movs .pay .pay0 ;;
  .loop .ni .i (rdIx ;; txt (T "\x01INSTRUCTION ") ;; addc .i 1 ;; decn .i ;; txt (T " OF ") ;; decn .ni ;;
    .look (showIxC gs)) ;;
  txt (T "\x01DETAILS\x03SIGNATURES NEEDED\x04") ;; decn .ns ;; txt (T "\x03BLOCKHASH OR NONCE\x05") ;; b58s .hash ;;
  movs .inp .keys ;; .loop .nk .j keyC ;; movs .inp .tabs ;; .loop .nt .j tabTextC ;;
  txt (T "\x01END OF MESSAGE")

def mainC (gs : List Group) : P := len .a .inp ;; need (ltc .a 4097) 9 ;; formC ;; checkC ;; showC gs

/-! ### After a refusal: number of the reason in e -/
def reasonsC : List (Nat × Bytes) → P
  | [] => .nop
  | (n, t) :: l => .ite (eqc .e n) (txt t) (reasonsC l)
def refuseC : P := txt (T "\x06REFUSED\x06DO NOT SIGN\x03REASON") ;; reasonsC reasons

def startSt (b : Bytes) : St := zeroSt.setS .inp b

/-- what the cartridge does with a message -/
def device (gs : List Group) (b : Bytes) : Nat × Bytes :=
  match run (mainC gs) (startSt b) with
  | .ok s => (0, s.out)
  | .error c => match run refuseC (zeroSt.setN .e c) with
    | .ok s => (c, s.out)
    | .error _ => (c, [])

end Reader
