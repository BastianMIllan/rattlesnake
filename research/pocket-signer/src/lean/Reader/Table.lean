import Reader.Show
/- The known programs and their instructions. Only data: the proofs hold for every table of this form.
Two different calls never have the same words, so that every byte of a message can be seen (check/everybyte.py). -/
namespace Reader

def unb58 (s : String) : Bytes :=
  let n := s.toList.foldl (fun a c => 58 * a + (alphabet.idxOf (UInt8.ofNat c.toNat))) 0
  (leBytes 32 n).reverse

def L (s : String) : Bytes := 3 :: T s
def A (s : String) : Bytes := 2 :: T s
def sol : Kind := .num 8 9 (T " SOL")
def units : Kind := .num 8 0 (T "\x06DECIMALS UNKNOWN,\x06SMALLEST UNITS")
def tok : Kind := .numd (T " TOKENS")

def tag4 (n : Nat) : Bytes := leBytes 4 n

def systemT : List Tmpl := [
  ⟨tag4 2, A "SEND SOL", [(L "AMOUNT", sol)], [L "FROM", L "TO"]⟩,
  ⟨tag4 0, A "CREATE ACCOUNT", [(L "AMOUNT", sol), (L "SPACE", .num 8 0 (T " BYTES")), (L "OWNER PROGRAM", .key)],
    [L "FROM", L "NEW ACCOUNT"]⟩,
  ⟨tag4 13, A "CREATE ACCOUNT", [(L "AMOUNT", sol), (L "SPACE", .num 8 0 (T " BYTES")), (L "OWNER PROGRAM", .key)],
    [L "NEW ACCOUNT"]⟩,
  ⟨tag4 3, A "CREATE ACCOUNT", [(L "BASE", .key), (L "SEED", .str), (L "AMOUNT", sol),
    (L "SPACE", .num 8 0 (T " BYTES")), (L "OWNER PROGRAM", .key)], [L "FROM", L "NEW ACCOUNT"]⟩,
  ⟨tag4 4, A "USE UP A NONCE\x06THIS SIGNATURE MAY\x06NEVER EXPIRE", [], [L "NONCE ACCOUNT", L "SYSVAR", L "NONCE AUTHORITY"]⟩,
  ⟨tag4 11, A "SEND SOL WITH SEED", [(L "AMOUNT", sol), (L "SEED", .str), (L "OWNER OF FROM", .key)],
    [L "FROM", L "BASE", L "TO"]⟩,
  ⟨tag4 1, A "CHANGE OWNER PROGRAM\x06GIVES UP CONTROL", [(L "NEW OWNER PROGRAM", .key)], [L "ACCOUNT"]⟩,
  ⟨tag4 5, A "WITHDRAW FROM NONCE", [(L "AMOUNT", sol)],
    [L "NONCE ACCOUNT", L "TO", L "SYSVAR", L "SYSVAR", L "NONCE AUTHORITY"]⟩,
  ⟨tag4 6, A "SET UP A NONCE", [(L "NONCE AUTHORITY", .key)], [L "NONCE ACCOUNT", L "SYSVAR", L "SYSVAR"]⟩,
  ⟨tag4 7, A "CHANGE NONCE OWNER\x06GIVES UP CONTROL", [(L "NEW AUTHORITY", .key)], [L "NONCE ACCOUNT", L "OLD AUTHORITY"]⟩,
  ⟨tag4 8, A "RESERVE SPACE", [(L "SPACE", .num 8 0 (T " BYTES"))], [L "ACCOUNT"]⟩,
  ⟨tag4 9, A "RESERVE SPACE", [(L "BASE", .key), (L "SEED", .str), (L "SPACE", .num 8 0 (T " BYTES")),
    (L "OWNER PROGRAM", .key)], [L "ACCOUNT", L "BASE"]⟩,
  ⟨tag4 10, A "CHANGE OWNER PROGRAM\x06GIVES UP CONTROL", [(L "BASE", .key), (L "SEED", .str), (L "NEW OWNER PROGRAM", .key)],
    [L "ACCOUNT", L "BASE"]⟩,
  ⟨tag4 12, A "UPGRADE A NONCE", [], [L "NONCE ACCOUNT"]⟩]

def budgetT : List Tmpl := [
  ⟨[2], A "COMPUTE UNIT LIMIT", [(L "UNITS", .num 4 0 [])], []⟩,
  ⟨[3], A "PRIORITY FEE PRICE", [(L "LAMPORTS PER UNIT", .num 8 6 [])], []⟩,
  ⟨[4], A "LOADED DATA LIMIT", [(L "LIMIT", .num 4 0 (T " BYTES"))], []⟩,
  ⟨[1], A "HEAP SIZE", [(L "HEAP", .num 4 0 (T " BYTES"))], []⟩]

def authNames : List Bytes := [T "MINT TOKENS", T "FREEZE ACCOUNTS", T "ACCOUNT OWNER", T "CLOSE ACCOUNT",
  T "TRANSFER FEE CONFIG", T "WITHDRAW FEES", T "CLOSE MINT", T "INTEREST RATE", T "PERMANENT DELEGATE",
  T "CONFIDENTIAL MINT", T "TRANSFER HOOK", T "CONFIDENTIAL FEE", T "METADATA POINTER", T "GROUP POINTER",
  T "MEMBER POINTER", T "UI AMOUNT SCALE", T "PAUSE", T "PERMISSIONED BURN"]

def tokenT : List Tmpl := [
  ⟨[12], A "SEND TOKENS", [(L "AMOUNT", tok)], [L "FROM", L "TOKEN (MINT)", L "TO", L "OWNER"]⟩,
  ⟨[3], A "SEND TOKENS", [(L "AMOUNT", units)], [L "FROM", L "TO", L "OWNER"]⟩,
  ⟨[13], A "LET SOMEONE SPEND\x06THEY CAN TAKE TOKENS", [(L "UP TO", tok)], [L "FROM", L "TOKEN (MINT)", L "SPENDER", L "OWNER"]⟩,
  ⟨[4], A "LET SOMEONE SPEND\x06THEY CAN TAKE TOKENS", [(L "UP TO", units)], [L "FROM", L "SPENDER", L "OWNER"]⟩,
  ⟨[5], A "STOP THE SPENDER", [], [L "ACCOUNT", L "OWNER"]⟩,
  ⟨[6], A "CHANGE AUTHORITY\x06GIVES UP CONTROL", [(L "RIGHT TO", .enum 1 authNames), (L "NEW AUTHORITY", .okey)],
    [L "ACCOUNT OR MINT", L "OLD AUTHORITY"]⟩,
  ⟨[9], A "CLOSE TOKEN ACCOUNT", [], [L "ACCOUNT", L "ITS SOL GOES TO", L "OWNER"]⟩,
  ⟨[7], A "MINT NEW TOKENS", [(L "AMOUNT", units)], [L "TOKEN (MINT)", L "TO", L "MINT AUTHORITY"]⟩,
  ⟨[14], A "MINT NEW TOKENS", [(L "AMOUNT", tok)], [L "TOKEN (MINT)", L "TO", L "MINT AUTHORITY"]⟩,
  ⟨[8], A "BURN TOKENS", [(L "AMOUNT", units)], [L "FROM", L "TOKEN (MINT)", L "OWNER"]⟩,
  ⟨[15], A "BURN TOKENS", [(L "AMOUNT", tok)], [L "FROM", L "TOKEN (MINT)", L "OWNER"]⟩,
  ⟨[10], A "FREEZE ACCOUNT", [], [L "ACCOUNT", L "TOKEN (MINT)", L "FREEZE AUTHORITY"]⟩,
  ⟨[11], A "UNFREEZE ACCOUNT", [], [L "ACCOUNT", L "TOKEN (MINT)", L "FREEZE AUTHORITY"]⟩,
  ⟨[17], A "SYNC WRAPPED SOL", [], [L "ACCOUNT"]⟩,
  ⟨[1], A "SET UP TOKEN ACCOUNT", [], [L "ACCOUNT", L "TOKEN (MINT)", L "OWNER"]⟩,
  ⟨[16], A "SET UP TOKEN ACCOUNT", [(L "OWNER", .key)], [L "ACCOUNT", L "TOKEN (MINT)", L "SYSVAR"]⟩,
  ⟨[18], A "SET UP TOKEN ACCOUNT", [(L "OWNER", .key)], [L "ACCOUNT", L "TOKEN (MINT)"]⟩,
  ⟨[22], A "LOCK ACCOUNT OWNER", [], [L "ACCOUNT"]⟩,
  ⟨[0], A "SET UP NEW TOKEN", [(L "DECIMALS", .num 1 0 []), (L "MINT AUTHORITY", .key),
    (L "FREEZE AUTHORITY", .okey)], [L "TOKEN (MINT)", L "SYSVAR"]⟩,
  ⟨[20], A "SET UP NEW TOKEN", [(L "DECIMALS", .num 1 0 []), (L "MINT AUTHORITY", .key),
    (L "FREEZE AUTHORITY", .okey)], [L "TOKEN (MINT)"]⟩]

/-- the same calls of the other token program, with its name under each title -/
def token22T : List Tmpl := tokenT.map (fun t => { t with title := t.title ++ T "\x04TOKEN-2022 PROGRAM" })

def ataT : List Tmpl :=
  let a := [L "PAID BY", L "NEW ACCOUNT", L "OWNER", L "TOKEN (MINT)", L "SYSTEM PROGRAM", L "TOKEN PROGRAM"]
  [⟨[0], A "OPEN TOKEN ACCOUNT", [], a⟩,
   ⟨[1], A "OPEN TOKEN ACCOUNT\x02IF THERE IS NONE", [], a⟩,
   ⟨[], A "OPEN TOKEN ACCOUNT\x04OLD FORM, NO DATA", [], a⟩]

def memoT (from_ : String) : List Tmpl := [⟨[], A "MEMO" ++ T from_, [(L "TEXT", .rest)], []⟩]

def stakeT : List Tmpl := [
  ⟨tag4 2, A "DELEGATE STAKE", [], [L "STAKE ACCOUNT", L "VOTE ACCOUNT"]⟩,
  ⟨tag4 4, A "WITHDRAW FROM STAKE", [(L "AMOUNT", sol)], [L "STAKE ACCOUNT", L "TO"]⟩,
  ⟨tag4 5, A "STOP STAKING", [], [L "STAKE ACCOUNT"]⟩,
  ⟨tag4 1, A "CHANGE STAKE OWNER\x06GIVES UP CONTROL", [(L "NEW AUTHORITY", .key), (L "RIGHT TO", .enum 4 [T "STAKE", T "WITHDRAW"])],
    [L "STAKE ACCOUNT"]⟩,
  ⟨tag4 10, A "CHANGE STAKE OWNER\x06GIVES UP CONTROL", [(L "RIGHT TO", .enum 4 [T "STAKE", T "WITHDRAW"])], [L "STAKE ACCOUNT"]⟩,
  ⟨tag4 3, A "SPLIT STAKE", [(L "AMOUNT", sol)], [L "STAKE ACCOUNT", L "NEW STAKE ACCOUNT"]⟩,
  ⟨tag4 7, A "MERGE STAKE", [], [L "INTO", L "FROM"]⟩,
  ⟨tag4 0, A "SET UP STAKE ACCOUNT", [(L "MAY STAKE", .key), (L "MAY WITHDRAW", .key),
    (L "LOCKED TO UNIX TIME", .pos []), (L "LOCKED TO EPOCH", .num 8 0 []), (L "LOCK KEEPER", .key)],
    [L "STAKE ACCOUNT"]⟩,
  ⟨tag4 9, A "SET UP STAKE ACCOUNT", [], [L "STAKE ACCOUNT"]⟩]

def groups : List Group := [
  ⟨4, unb58 "ComputeBudget111111111111111111111111111111", T "\x04COMPUTE BUDGET", budgetT⟩,
  ⟨5, unb58 "11111111111111111111111111111111", T "\x04SYSTEM PROGRAM", systemT⟩,
  ⟨3, unb58 "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", T "\x04TOKEN PROGRAM", tokenT⟩,
  ⟨9, unb58 "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", T "\x04TOKEN-2022 PROGRAM", token22T⟩,
  ⟨6, unb58 "ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL", T "\x04TOKEN ACCOUNT MAKER", ataT⟩,
  ⟨7, unb58 "MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr", T "\x04MEMO PROGRAM", memoT ""⟩,
  ⟨10, unb58 "Memo1UhkJRfHyvLMcVucJwxXeuD728EqVDDwQDxFMNo", T "\x04MEMO PROGRAM", memoT "\x04PROGRAM Memo1Uhk..."⟩,
  ⟨11, unb58 "Memo4c2pN8afCj432Lb7RMVKi9PbQnnW7ewFFaV3oAH", T "\x04MEMO PROGRAM", memoT "\x04PROGRAM Memo4c2p..."⟩,
  ⟨8, unb58 "Stake11111111111111111111111111111111111111", T "\x04STAKE PROGRAM", stakeT⟩]

def Read (b : Bytes) : Nat × Bytes := readText groups b

end Reader
