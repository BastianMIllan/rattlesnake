-- Copyright 2026 The rattlesnake Authors
-- SPDX-License-Identifier: Apache-2.0
/-
  SIMD-0676 "On-Chain Epoch Stakes" as rules about a recorded chain. Third edition: readers compared the first one with the
  text and found 37 points, and others the second one and found 22 more. What became of each is in REPORT.md.

  Nothing in this file runs. It says when a recording follows the text (`Follows`). `Judge.lean` has the program that
  decides it, and the proof that the program is right about it for every recording and every reading.
  Words in quotation marks are the text's own. [Section] names the section of the text.
-/
namespace EpochStakes

abbrev Bytes := List UInt8
/-- The same answer as `=`, only faster if both are the same object in memory (`withPtrEq` is Lean's own) -/
instance (priority := high) : DecidableEq Bytes := fun a b =>
  withPtrEqDecEq withPtrEq (fun _ _ _ _ => rfl) a b fun _ => List.hasDecEq a b

/-! ## Where the text can be read in more than one way

  Each field is one question to which the text has no single answer. The judge is proved for every combination.
  `true` and `false` are both explained; the value after `:=` is the one nearest to the words of the text. -/
structure Reading where
  /-- The feature is on since the genesis block. true: that block publishes `epoch_stakes(0)`. false: the first
      account is the one of the next epoch that has a block. [Activation] speaks of a "boundary"; genesis is none. -/
  genesisPublishes : Bool := true
  /-- The feature is on, but SIMD-0326 or SIMD-0357 is not. true: this is an "incompatible active state" that "MUST be
      rejected explicitly". false: that sentence is about the schedule offset only, and the chain goes on and publishes. -/
  featuresNeeded : Bool := true
  /-- SIMD-0326 or SIMD-0357 is switched on at the same boundary. true: fine, both are "active" at the boundary.
      false: "MUST be active before this proposal activates" means an earlier block. The word "before" speaks for false; the
      nearest value is the practical one. -/
  togetherAllowed : Bool := true
  /-- The feature is asked for, and at the boundary something is missing that it needs. false: it becomes active all the
      same, and this "incompatible active state MUST be rejected explicitly": the chain stops. true: "Activation MUST
      occur at an epoch boundary with" all of it there, so it does not occur yet: the feature stays asked for. -/
  waitsForNeeds : Bool := false
  /-- The rate for rent changes at the same boundary. true: "the current rent-exempt minimum" is the one after the
      feature activations of this block. false: the one before them. -/
  newRent : Bool := true
  /-- The runtime pays a commission to one of these addresses at the same boundary. true: before the account is funded.
      false: after that. The text orders only the snapshot and the rewards, not the money. -/
  rewardsFirst : Bool := true
  /-- The same, if they come after funding. true: still before the expired accounts are closed, and what was paid to one
      of them is burned with it. false: after that. (Before funding is before closing too: the text has steps 1, 2, 3.) -/
  rewardsBeforeClosing : Bool := true
  /-- An account of this owner that this chain never published (by these rules only the genesis file can have one) at an expired address
      from `A` on, so of an epoch without blocks. true: it is closed like the others. false: only published accounts are. -/
  closesSkipped : Bool := true
  /-- The same at the address of an epoch before `A`. true: it is below `max(A, E - 7)`, so it is closed. false: it is no
      "previously published account", and it stays as it is. -/
  closesEarlier : Bool := true
  /-- An account of this owner is at the address already before the epoch's first block (by these rules only the genesis file can have
      one). true: it is funded and its data are replaced. false: it is "already-published" and stays as it is. -/
  replacesPlanted : Bool := true
  /-- The last entry of `epoch_credits` is the mark of the Alpenglow migration, three times u64::MAX (SIMD-0701).
      true: "copy all three values from its last entry". false: the mark is no reward, the entry before it counts. -/
  markCopied : Bool := true
  /-- The flag `executable` of a published account, which the text never mentions. true: it has to be off, and a
      snapshot in which it is on is refused. false: nothing is asked when publishing, and loading ignores it. -/
  flagCounts : Bool := false
  /-- Loading: a published, retained account is missing, and the manifest has no stakes for its consensus epoch
      either. true: refused, as missing is "permitted only when publication was not required". false: no verdict, as
      the client may not know that the epoch published ("an epoch known to have published"). -/
  missingNeverAllowed : Bool := true
  /-- Loading: an account of this owner is there that should have been closed. true: refused. false: taken. -/
  refusesExpired : Bool := false
  /-- Loading: the same for an epoch that comes later. -/
  refusesLater : Bool := false
  /-- Loading: the same for a retained epoch in which there was no block. -/
  refusesSkipped : Bool := false
  /-- Loading: the same for an epoch before the activation. -/
  refusesEarlier : Bool := false
  /-- Loading: the manifest lost stakes that are needed (for consensus in this epoch or the next, or for the rewards that are
      being paid), and the account has them. true: refused: neither source has the authorized voters and the full history any
      more, which the format omits ("reject a snapshot lacking a required input from either source").
      false: taken and rebuilt from the account ("MUST rebuild the corresponding cache fields from `epoch_stakes(S)`"). -/
  refusesWithoutStakes : Bool := false
  /-- Loading: the same for an older epoch. -/
  refusesWithoutOldStakes : Bool := false
  /-- Loading: the manifest lost its stakes for an older epoch, and no account has them. true: refused, as the chain that
      was saved still had them. false: taken, as nothing that the text names needs them any more. There is no such choice for
      this epoch and the next, which consensus needs, nor for the epoch before while its rewards are still being paid: its
      stakes "supply delayed commission", and losing them is an error. (The second edition called those "no longer needed" too.) -/
  refusesOldNowhere : Bool := false
  /-- Loading: neither the manifest nor an account has the stakes for consensus in this epoch or the next, because the
      epoch before it had no block. true: refused ("reject a snapshot lacking a required input from either source").
      false: taken, as the chain itself never had them ("a missing account is permitted [...] skipped epoch"). -/
  refusesAfterGap : Bool := true
  /-- Loading: a published account has less than the rent-exempt minimum. The text's list of what to validate does not
      have it. true: refused. false: taken. -/
  refusesPoor : Bool := false
  /-- Loading: the manifest has other authorized voters for an epoch than the chain that was saved. The accounts lack
      them, so this is no "disagreement with manifest fields representing the same historical inputs". true: refused
      all the same. false: taken. -/
  refusesOtherVoters : Bool := false
  /-- Loading: a published account of which neither the chain that was saved nor the file has the stakes in its cache (an
      old one). false: there is no "corresponding cache field" to rebuild. true: "For a published snapshot epoch `S`,
      clients MUST rebuild" means each account that is there. -/
  rebuildsAll : Bool := false
  /-- Loading: the manifest has stakes for an older epoch, and no account has them. true: they are in memory afterwards, as
      a recording cannot show that they are "no longer needed". false: they may be dropped. -/
  keepsOld : Bool := true
  /-- At a boundary, and until the chain is saved: stakes for an older epoch are in memory, and no account has them. true: they stay
      there as long as the engine without the feature has them too: "Keep that representation until every required historical
      input has an on-chain source or is no longer needed", and a recording cannot show the second. false: they may be dropped
      as soon as neither consensus nor the rewards that are being paid need them. -/
  keepsOldInMemory : Bool := true
  /-- After loading, and in the engine's own stakes at a boundary: what of a vote account has to be as it was? false: what this format
      has, the full history of rewards and the authorized voters, as the text names these ("MUST retain that history", "legacy
      authorized-voter state") and limits the rest: "while a consumer still requires them". Withdrawer, votes, root and time may
      then be empty, but not anything else. true: these too, and the balances and the stake history, to the last field, as a
      recording cannot show that no consumer requires them. -/
  keepsEveryField : Bool := false
  /-- Stakes rebuilt from an account only: is an omitted field that is empty or zero an "invented value"? false: no, it says that
      nothing is known. true: yes, as a vote account has no other way to say "unknown" (a withdrawer of 32 zeros is an address). Then
      each omitted field has to be the chain's own, if the chain that was saved still had these stakes. -/
  emptyIsInvented : Bool := false
  /-- The engine leaves stakes out of the file that it writes, although it has them, and an account has them too. false:
      "Keep that representation"; "An eight-epoch wait alone therefore does not authorize manifest removal", and removing
      fields is for "A later snapshot-format change". true: "Clients may retire duplicate historical fields". -/
  mayRetire : Bool := false
  /-- The client is told to read only a part of the snapshot's accounts, a tool for finding mistakes. true: this is
      "loading a validator snapshot" like any other. false: the text does not speak of it, and nothing is asked. -/
  partialCounts : Bool := true
  /-- The engine's tool that cuts a chain down to a few accounts (`SnapshotMinimizer`), which the text never mentions.
      false: nothing is asked of it. true: the retained accounts are there afterwards, as "only the runtime creates and
      closes the epoch stakes accounts". -/
  reducedKeeps : Bool := false
  /-- A snapshot from before the activation is refused, and there is no recording of the engine without the feature that
      shows what that one did with the same file. true: no fault, as such snapshots only "remain loadable", and this
      one may never have been. false: a fault, if nothing was changed in the file. -/
  trustsOldPath : Bool := true
deriving DecidableEq, Repr

/-! ## The bytes of an account [Account Structure] -/

/-- "All multi-byte integers are little-endian": the number `x` in `n` bytes. -/
def le : Nat → Nat → Bytes
  | 0, _ => []
  | n + 1, x => UInt8.ofNat x :: le n (x / 256)

def zeros (n : Nat) : Bytes := List.replicate n 0

/-- "`u64::MAX` = none" for `last_reward_epoch` -/
def noEpoch : Nat := 2 ^ 64 - 1
/-- "Write `u16::MAX` for an entry outside that signer set." -/
def noIndex : Nat := 2 ^ 16 - 1

structure Entry where
  vote : Bytes
  node : Bytes
  stake : Nat
  accumulated : Nat
  inflationBps : Nat
  blockBps : Nat
  signer : Nat
  bls : Bytes
  pending : Nat
  lastEpoch : Nat
  previous : Nat
  inflationCollector : Bytes
  blockCollector : Bytes
  /-- "three signed little-endian integers", kept as their 12 bytes: "Copy the boundary value" -/
  location : Bytes
deriving DecidableEq, Repr

/-- The 248 bytes of an entry, in the order of the table. `Layout.entry_offsets` proves that each field is at the byte
    offset that the table gives. "Padding bytes [...] MUST remain zero for version 1." -/
def Entry.encode (e : Entry) : Bytes :=
  e.vote ++ (e.node ++ (le 8 e.stake ++ (le 8 e.accumulated ++ (le 2 e.inflationBps ++ (le 2 e.blockBps ++
  (le 2 e.signer ++ (zeros 10 ++ (e.bls ++ (le 8 e.pending ++ (le 8 e.lastEpoch ++ (le 8 e.previous ++
  (e.inflationCollector ++ (e.blockCollector ++ (e.location ++ zeros 4))))))))))))))

/-- The types of the table: keys of 32 bytes, a BLS key of 48, `u64` and `u16`. "Every `u16` value is valid". -/
structure Entry.Fits (e : Entry) : Prop where
  vote : e.vote.length = 32
  node : e.node.length = 32
  stake : e.stake < 2 ^ 64
  accumulated : e.accumulated < 2 ^ 64
  inflationBps : e.inflationBps < 2 ^ 16
  blockBps : e.blockBps < 2 ^ 16
  signer : e.signer < 2 ^ 16
  bls : e.bls.length = 48
  pending : e.pending < 2 ^ 64
  lastEpoch : e.lastEpoch < 2 ^ 64
  previous : e.previous < 2 ^ 64
  inflationCollector : e.inflationCollector.length = 32
  blockCollector : e.blockCollector.length = 32
  location : e.location.length = 12

structure Snapshot where
  epoch : Nat
  total : Nat
  entries : List Entry
deriving DecidableEq, Repr

/-- "The header is 32 bytes, followed by `num_entries` entries of 248 bytes each." "`version` is 1." -/
def Snapshot.encode (s : Snapshot) : Bytes :=
  le 4 1 ++ (le 4 s.entries.length ++ (le 8 s.epoch ++ (le 8 s.total ++ (zeros 8 ++ (s.entries.map Entry.encode).flatten))))

/-- `epoch` and `total_stake` are `u64`: the sum of the stakes must not overflow ("checked sum of delegated stake"). -/
structure Snapshot.Fits (s : Snapshot) : Prop where
  epoch : s.epoch < 2 ^ 64
  total : s.total < 2 ^ 64
  number : s.entries.length < 2 ^ 32
  entries : ∀ e ∈ s.entries, e.Fits

/-- These bytes are this snapshot. `Layout.one_encoding` proves that bytes are at most one snapshot, and the reverse. -/
def Is (d : Bytes) (s : Snapshot) : Prop := s.Fits ∧ d = s.encode

/-! ## Signer indices [SIMD-0326, BLS Signer Indices] -/

/-- An entry without its index, which depends on all the others -/
def Entry.unsigned (e : Entry) : Entry := { e with signer := 0 }

/-- Step 1: "Exclude accounts with zero delegated stake or a missing or invalid BLS public key." Which keys are valid
    points is an input of the recording. A missing key is 48 zero bytes, which is no valid key. -/
def candidates (good : List Bytes) (all : List Entry) : List Entry :=
  all.filter fun e => e.stake ≠ 0 ∧ e.bls ∈ good

/-- Step 2: "Exclude every candidate whose BLS key or identity occurs more than once. Compute both counts before
    removing any duplicates." -/
def signersAmong (c : List Entry) : List Entry :=
  c.filter fun e => c.countP (·.bls = e.bls) = 1 ∧ c.countP (·.node = e.node) = 1

def signers (good : List Bytes) (all : List Entry) : List Entry := signersAmong (candidates good all)

/-- Step 3: "by delegated stake in descending order. For equal stakes, [...] BLS public-key bytes in ascending
    lexicographic order" -/
def Ahead (a b : Entry) : Prop := b.stake < a.stake ∨ (a.stake = b.stake ∧ a.bls < b.bls)
instance : DecidableRel Ahead := fun _ _ => inferInstanceAs (Decidable (_ ∨ _))

/-- Step 4: "consecutive `u16` indices starting at zero in this order": the index is how many signers are ahead. -/
def indexOf (set : List Entry) (e : Entry) : Nat := if e ∈ set then set.countP (Ahead · e) else noIndex

/-! ## A well-formed snapshot

  What the account has to be in itself, whatever it is about. Publishing needs it, and [Snapshot Loading and Migration]
  asks for the same list: "version, header epoch, exact length, entry-count bound, zero padding, strictly increasing
  vote keys, and checked sum of delegated stake. Rebuild the canonical BLS signer index map and verify the stored
  indices, including excluded entries." Version, length and padding are in `Is`. -/
structure WellFormed (good : List Bytes) (epoch : Nat) (s : Snapshot) : Prop where
  /-- "`epoch` is the snapshot epoch used to derive the address." -/
  epoch : s.epoch = epoch
  /-- "bounds each account to 2,000 entries" -/
  bound : s.entries.length ≤ 2000
  /-- "sorted in ascending lexicographic order of `vote_pubkey`", "appears once": strictly increasing -/
  sorted : s.entries.Pairwise (·.vote < ·.vote)
  /-- "`total_stake` is the sum of `delegated_stake` across all entries." -/
  total : s.total = (s.entries.map (·.stake)).sum
  indices : ∀ e ∈ s.entries, e.signer = indexOf (signers good (s.entries.map (·.unsigned))) e.unsigned

/-! ## What is in an entry [Snapshot Timing, Account Structure] -/

/-- A vote account that consensus selected: its address, the stake with which it was selected, its data -/
structure Voter where
  key : Bytes
  stake : Nat
  account : Bytes
deriving DecidableEq, Repr

/-- A vote account. The first part is what an entry needs; the second part is "omitted" from this format. -/
structure Vote where
  node : Bytes
  inflationCollector : Bytes
  blockCollector : Bytes
  inflationBps : Nat
  blockBps : Nat
  pending : Nat
  bls : Option Bytes
  credits : List (Nat × Nat × Nat)
  withdrawer : Bytes
  votes : List Bytes
  root : Option Bytes
  voters : List Bytes
  time : Bytes
deriving DecidableEq, Repr

def unle : Bytes → Nat
  | [] => 0
  | b :: bs => b.toNat + 256 * unle bs

/-! The bytes of a vote account v4, field after field as in the `struct` of SIMD-0185 [Vote Account] -/
namespace Read
abbrev Reader := StateT Bytes Option
def bytes (n : Nat) : Reader Bytes := fun d => let x := d.take n; if x.length = n then some (x, d.drop n) else none
def number (n : Nat) : Reader Nat := return unle (← bytes n)
def many (n : Nat) (x : Reader α) : Reader (List α) := match n with
  | 0 => return []
  | n + 1 => return (← x) :: (← many n x)
def option (x : Reader α) : Reader (Option α) := do
  match ← number 1 with
  | 0 => return none
  | 1 => return some (← x)
  | _ => failure
def vote : Reader Vote := do
  guard ((← number 4) = 3)                          -- "the enum discriminant value of `3u32`"
  let node ← bytes 32
  let withdrawer ← bytes 32
  let inflationCollector ← bytes 32
  let blockCollector ← bytes 32
  let inflationBps ← number 2
  let blockBps ← number 2
  let pending ← number 8
  let bls ← option (bytes 48)
  let votes ← many (← number 8) (bytes 13)          -- latency u8, slot u64, confirmations u32
  let root ← option (bytes 8)
  let voters ← many (← number 8) (bytes 40)
  let credits ← many (← number 8) (return (← number 8, ← number 8, ← number 8))
  let time ← bytes 16                               -- slot u64, timestamp i64
  return { node, inflationCollector, blockCollector, inflationBps, blockBps, pending, bls, credits, withdrawer, votes, root, voters, time }
end Read

def readVote (d : Bytes) : Option Vote := (Read.vote d).map (·.1)

/-- SIMD-0701: "a marker entry `(u64::MAX, u64::MAX, u64::MAX)`" -/
def mark : Nat × Nat × Nat := (2 ^ 64 - 1, 2 ^ 64 - 1, 2 ^ 64 - 1)

/-- "the last recorded reward tuple `(epoch, cumulative, previous)`. For formats with `epoch_credits`, copy all three
    values from its last entry. [...] If the history is empty, publish `u64::MAX` for the epoch and zero for both" -/
def lastReward (r : Reading) (v : Vote) : Nat × Nat × Nat :=
  ((if r.markCopied then v.credits else v.credits.filter (· ≠ mark)).getLast?).getD (noEpoch, 0, 0)

/-- What the text asks for in the entry of a vote account, except the signer index. Nothing, if the account cannot be
    read: this rule knows vote accounts v4 only, the one format that can have a BLS key on this chain. -/
def describe (r : Reading) (x : Voter) : Option Entry := do
  let v ← readVote x.account
  let (epoch, now, before) := lastReward r v
  return {
    vote := x.key                                   -- "the vote account address"
    node := v.node                                  -- "its validator identity at the snapshot"
    stake := x.stake                                -- "the effective delegated stake in lamports selected at the snapshot"
    accumulated := now                              -- "the vote state's cumulative reward counter"
    inflationBps := v.inflationBps                  -- "the raw [...] commission rates", "MUST NOT clamp them"
    blockBps := v.blockBps
    signer := 0
    bls := v.bls.getD (zeros 48)                    -- "or 48 zero bytes if it has no BLS key"
    pending := v.pending                            -- "before the boundary's sweep and distribution"
    lastEpoch := epoch
    previous := before
    inflationCollector := v.inflationCollector      -- "the collector addresses in the boundary vote state"
    blockCollector := v.blockCollector
    location := zeros 12 }                          -- "Publish `[0, 0, 0]` [...] formats without the field"

/-- "Include exactly the vote accounts selected": each one has its entry, and each entry is one of them. -/
structure SameVoters (r : Reading) (voters : List Voter) (s : Snapshot) : Prop where
  all : ∀ x ∈ voters, ∃ e ∈ s.entries, describe r x = some e.unsigned
  only : ∀ e ∈ s.entries, ∃ x ∈ voters, describe r x = some e.unsigned

/-! ## What a recording consists of -/

inductive Owner where
  | ours      -- `EpochStakes11111111111111111111111111111111`
  | system    -- the system program: "System-owned placeholders"
  | other
deriving DecidableEq, Repr

structure Account where
  lamports : Nat
  owner : Owner
  executable : Bool
  data : Bytes
deriving DecidableEq, Repr

/-- The account of a feature: not there, asked for, or on since a slot -/
inductive Feature where
  | absent
  | asked
  | since (slot : Nat)
deriving DecidableEq, Repr

/-- Everything of the chain's accounts that the rules are about, at one moment. An account that has no money is listed too,
    if anything else is left of it. -/
structure State where
  /-- the sum of all money that the chain itself keeps -/
  capitalization : Nat
  /-- the balances of all accounts that are not in the three fields below, added up -/
  rest : Nat
  /-- what is at the address of `epoch_stakes(e)`, for each `e` at which something is -/
  epochs : List (Nat × Account)
  /-- accounts of this owner at any other address -/
  elsewhere : List (Bytes × Account)
  /-- the account at the owner's own address -/
  ownerAddress : Option Account
  /-- SIMD-0676, SIMD-0326 and SIMD-0357 -/
  feature : Feature
  alpenglow : Feature
  ticket : Feature
  /-- the price of rent: lamports per byte, as the chain's own account for it says -/
  rate : Nat
  /-- The rewards of the epoch before are still being paid, in parts: the chain's own account about them (`EpochRewards`) says "active". -/
  rewards : Bool := false
deriving DecidableEq, Repr

def State.at (s : State) (e : Nat) : Option Account := s.epochs.lookup e

/-- There is an account of this owner. -/
def Ours (a : Option Account) : Prop := a.any (·.owner = .ours) = true
instance (a : Option Account) : Decidable (Ours a) := inferInstanceAs (Decidable (_ = true))

/-- The stakes for consensus in one epoch, as in the manifest of a snapshot or in the memory of a chain. All lists are in
    the order of their keys; the recorder sorts them, as the engine's own order has no meaning. -/
structure Stakes where
  voters : List Voter
  total : Nat
  /-- for each identity: its stake, and the vote accounts that this stake is the sum of -/
  identities : List (Bytes × Nat × List Bytes)
  /-- the authorized voters of the epoch, as bytes: an input that is "absent from this format" -/
  authorized : Bytes
  /-- everything else that such a set has: its epoch, the stake history, and the vote accounts' balances, owners, flags and
      rent epochs, as bytes; "absent from this format" too -/
  more : Bytes
  /-- the signer index that the engine itself uses for each vote account; empty for a manifest, which has none -/
  ranks : List (Bytes × Nat)
deriving DecidableEq, Repr

/-- The same first block in the recording of the engine without the feature: the same test program, built with the
    engine as it was before the upgrade -/
structure Without where
  /-- before this block: the sum of all money, and that of all other accounts -/
  capitalization : Nat
  rest : Nat
  /-- after it -/
  after : Nat
  /-- by how much the sum of all money rose and fell inside of blocks since the last boundary -/
  up : Nat
  down : Nat
  rate : Nat
  /-- the vote accounts that it selected for the next epoch, and their stakes -/
  voters : List (Bytes × Nat)
  /-- what it credited to the address of an epoch, and to the owner's address, as commission in this block -/
  paid : List (Nat × Nat)
  paidOwner : Nat
  /-- block fees that it paid to the address of an epoch since the last boundary -/
  fees : List (Nat × Nat)
  /-- what each payee gained and lost in this block, and inside of blocks since the last boundary -/
  moved : List (Bytes × Nat × Nat)
  movedInside : List (Bytes × Nat × Nat)
  /-- the epochs whose stakes it has in memory after this block, and the authorized voters of the next epoch -/
  sets : List Nat
  authorized : Option Bytes
deriving DecidableEq, Repr

/-- The first block of an epoch: what the rules need to know besides the accounts before and after it -/
structure Boundary where
  slot : Nat
  epoch : Nat
  /-- "the vote accounts selected under SIMD-0357 at the boundary into `E`": addresses and stakes from the set that the
      engine uses for consensus in `E + 1`, the accounts' data as they were at the end of the block before -/
  voters : List Voter
  /-- the BLS keys that are valid: "a nonidentity point in the BLS12-381 prime-order subgroup G1" -/
  good : List Bytes
  /-- all stakes that the engine has in memory after this block, by consensus epoch -/
  memory : List (Nat × Stakes)
  /-- one of these addresses is among the engine's reserved account keys -/
  reserved : Bool
  /-- what the runtime credited to the address of an epoch, and to the owner's address, as commission in this block -/
  paid : List (Nat × Nat)
  paidOwner : Nat
  /-- what this block did to the balances of the payees: what each one gained and lost. Payees are the vote accounts, their identities, and every address that
      was ever a collector of one of them; not the addresses of this feature. -/
  moved : List (Bytes × Nat × Nat) := []
  /-- The block was made with the engine's own tool that sets a chain forward by hand (`warp_from_parent`, for tests and
      for operators). It selects the stakes for this epoch there and then, if the chain never had them. -/
  forced : Bool := false
  /-- nothing, if the engine without the feature did not get here -/
  without : Option Without
deriving DecidableEq, Repr

/-- A snapshot of the chain is loaded. Its accounts are those of the state before this step. -/
structure Load where
  slot : Nat
  /-- the client was told to read only the accounts of the last slots -/
  partly : Bool
  /-- epochs whose stakes the engine had in memory and did not write into the file (before the test program changed it) -/
  left : List Nat
  /-- by consensus epoch, as the file has it -/
  manifest : List (Nat × Stakes)
  /-- by consensus epoch, as the chain had it in memory when it was saved -/
  had : List (Nat × Stakes)
  good : List Bytes
  /-- whether the engine without the feature took the same file with the same accounts; nothing, if that is not known -/
  without : Option Bool
deriving DecidableEq, Repr

structure Loaded where
  state : State
  /-- by consensus epoch, in memory -/
  stakes : List (Nat × Stakes)
deriving DecidableEq, Repr

/-- What the accounts did between two states inside of a block or of an epoch, besides the states themselves -/
structure Inside where
  /-- the losses of all other accounts that have less afterwards, added up -/
  fell : Nat
  /-- block fees that the engine says it paid to the address of an epoch -/
  fees : List (Nat × Nat) := []
  /-- what each payee gained and lost -/
  moved : List (Bytes × Nat × Nat) := []
deriving DecidableEq, Repr

inductive Step where
  /-- a block is the first one of its epoch; the state is the one before its first transaction. `none`: the engine stopped -/
  | boundary (b : Boundary) (after : Option State)
  /-- from the start of a block to its end, or from there to the start of the next block of the same epoch -/
  | within (i : Inside) (after : Option State)
  /-- a transaction that transfers money to the address of an epoch, or to the owner's (`none`), and whether it went
      through; what it did is in the next step -/
  | transfer (to : Option Nat) (lamports : Nat) (went : Bool)
  /-- the test program changed the accounts itself, no engine did; perhaps it also says which epochs count as published -/
  | byHand (after : State) (published : Option (List Nat))
  /-- the engine's own tool cut the chain down to a few accounts -/
  | reduced (after : State)
  /-- a snapshot is loaded. `none`: refused -/
  | load (l : Load) (after : Option Loaded)
  /-- The engine did not manage to write the snapshot, so nothing was loaded. -/
  | unsaved (slot : Nat)
deriving DecidableEq, Repr

structure Recording where
  /-- the epoch schedule: `slots_per_epoch` and `leader_schedule_slot_offset` -/
  slotsPerEpoch : Nat
  offset : Nat
  /-- how many short epochs there are at the start ("warmup"), of 32, 64, 128 slots and so on -/
  short : Nat
  /-- the accounts that the genesis file has -/
  start : State
  steps : List Step
  /-- The test program came to its end, or the engine stopped. Otherwise nobody knows what the next step would have been. -/
  finished : Bool
deriving DecidableEq, Repr

/-- What the chain did so far, as the rules count it -/
structure Past where
  state : State
  /-- `none` before the genesis block -/
  epoch : Option Nat
  /-- "Let `A` be the first epoch boundary at which this feature publishes snapshots." -/
  first : Option Nat
  /-- the epochs that had to be published, newest first -/
  published : List Nat
  /-- the stakes that were seen in memory, by consensus epoch: what was selected at a boundary, or came from a snapshot -/
  memory : List (Nat × Stakes)
  /-- by how much the sum of all money rose and fell inside of blocks since the last boundary -/
  up : Nat
  down : Nat
  /-- what the payees gained and lost there -/
  moved : List (Bytes × Nat × Nat) := []
  /-- the largest difference so far between this sum and that of the engine without the feature, before a first block -/
  differed : Nat
deriving DecidableEq, Repr

/-! ## Slots and epochs [the cluster's `EpochSchedule`] -/

/-- the first slot of an epoch -/
def Recording.firstSlot (c : Recording) (e : Nat) : Nat :=
  if e ≤ c.short then 32 * (2 ^ e - 1) else 32 * (2 ^ c.short - 1) + (e - c.short) * c.slotsPerEpoch

def Recording.Has (c : Recording) (epoch slot : Nat) : Prop := c.firstSlot epoch ≤ slot ∧ slot < c.firstSlot (epoch + 1)
instance (c : Recording) (e s : Nat) : Decidable (c.Has e s) := inferInstanceAs (Decidable (_ ∧ _))

/-! ## When the feature is on, and when the chain must not go on [Dependencies, Activation] -/

/-- Features are switched on in the first block of an epoch, or in the genesis file. -/
def Feature.OnAt (f : Feature) (genesis : Bool) (slot : Nat) : Prop := match f with
  | .absent => False
  | .asked => genesis = false
  | .since s => s ≤ slot
instance (f : Feature) (g : Bool) (s : Nat) : Decidable (f.OnAt g s) := by
  cases f <;> simp only [Feature.OnAt] <;> infer_instance

/-- on before this block -/
def Feature.OnBefore (f : Feature) (slot : Nat) : Prop := match f with
  | .since s => s < slot
  | _ => False
instance (f : Feature) (s : Nat) : Decidable (f.OnBefore s) := by
  cases f <;> simp only [Feature.OnBefore] <;> infer_instance

/-- "The cluster's `EpochSchedule` MUST have `leader_schedule_slot_offset` equal to `slots_per_epoch`." "Warmup epochs
    retain their existing one-epoch lookahead": nothing more is asked. "An incompatible active state MUST be rejected
    explicitly. Do not [...] skip required publication to accommodate it." -/
def Ready (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Prop :=
  c.offset = c.slotsPerEpoch
  ∧ (r.featuresNeeded = true →
      p.state.alpenglow.OnAt p.epoch.isNone b.slot ∧ p.state.ticket.OnAt p.epoch.isNone b.slot)
  -- "MUST be active before this proposal activates"; at genesis there is no earlier block
  ∧ (r.featuresNeeded = true → r.togetherAllowed = false → p.epoch.isSome = true → p.first = none →
      p.state.alpenglow.OnBefore b.slot ∧ p.state.ticket.OnBefore b.slot)
instance (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Decidable (Ready r c p b) :=
  inferInstanceAs (Decidable (_ ∧ _ ∧ _))

/-- The feature is asked for and does not become active at this boundary. -/
def Waits (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Prop :=
  r.waitsForNeeds = true ∧ p.state.feature = .asked ∧ ¬ Ready r c p b
instance (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Decidable (Waits r c p b) :=
  inferInstanceAs (Decidable (_ ∧ _ ∧ _))

/-- A feature that is on stays on. -/
def On (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Prop :=
  p.first.isSome = true ∨ (p.state.feature.OnAt p.epoch.isNone b.slot ∧ ¬ Waits r c p b)
instance (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Decidable (On r c p b) := inferInstanceAs (Decidable (_ ∨ _))

/-- what the first block of an epoch makes of a feature's account: it switches on what was asked for, and nothing else -/
def Feature.Switched (f : Feature) (genesis : Bool) (slot : Nat) : Feature := match f with
  | .asked => if genesis then .asked else .since slot
  | f => f

/-- "Activation MUST occur at an epoch boundary". The state that a block leaves has to say what was done in it. -/
structure Switches (r : Reading) (c : Recording) (p : Past) (b : Boundary) (t : State) : Prop where
  feature : t.feature = if Waits r c p b then .asked else p.state.feature.Switched p.epoch.isNone b.slot
  alpenglow : t.alpenglow = p.state.alpenglow.Switched p.epoch.isNone b.slot
  ticket : t.ticket = p.state.ticket.Switched p.epoch.isNone b.slot

/-- Between the boundaries a transaction can ask for a feature or take that back, but nothing is switched on or off. -/
def Feature.Between (f g : Feature) : Prop := g = f ∨ (f = .absent ∧ g = .asked) ∨ (f = .asked ∧ g = .absent)
instance (f g : Feature) : Decidable (f.Between g) := inferInstanceAs (Decidable (_ ∨ _ ∨ _))

/-! ## The stakes that consensus uses [Snapshot Timing, BLS Signer Indices, Snapshot Loading and Migration] -/

/-- The engine's stakes (or the manifest's) say the same as the account: "The published vote addresses, identities, and
    delegated stakes MUST match the inputs selected for the leader schedule in `E + 1`"; "a disagreement with manifest
    fields representing the same historical inputs"; "Restore stake and identity mappings, commissions, BLS keys". -/
structure Agrees (r : Reading) (m : Stakes) (s : Snapshot) : Prop where
  voters : SameVoters r m.voters s
  total : m.total = s.total
  /-- each identity that is listed has the stake of the vote accounts that it lists, and these are its own -/
  identities : ∀ i ∈ m.identities, i.2.2.Nodup
    ∧ i.2.1 = ((s.entries.filter fun e => e.vote ∈ i.2.2).map (·.stake)).sum ∧ ∀ k ∈ i.2.2, ∃ e ∈ s.entries, e.vote = k ∧ e.node = i.1
  /-- each vote account with stake is listed under its identity, and no identity is listed twice -/
  complete : (m.identities.map (·.1)).Nodup ∧ ∀ e ∈ s.entries, e.stake ≠ 0 → ∃ i ∈ m.identities, i.1 = e.node ∧ e.vote ∈ i.2.2

/-- The engine itself uses the signer indices of the account: "the index in the canonical Alpenglow BLS validator set for
    `E + 1`"; "Restore [...] BLS keys and indices". -/
def Ranked (m : Stakes) (s : Snapshot) : Prop := m.ranks = (s.entries.filter (·.signer ≠ noIndex)).map fun e => (e.vote, e.signer)
instance (m : Stakes) (s : Snapshot) : Decidable (Ranked m s) := inferInstanceAs (Decidable (_ = _))

/-- the bytes of a vote account up to the end of its last field -/
def content (d : Bytes) : Bytes := match Read.vote d with
  | some (_, rest) => d.take (d.length - rest.length)
  | none => d

/-- "Clients MUST retain that history", "any other inputs absent from this format": everything that is in it is the same. -/
def SameAccount (a b : Bytes) : Prop := a = b ∨ content a = content b
instance (a b : Bytes) : Decidable (SameAccount a b) := inferInstanceAs (Decidable (_ ∨ _))

/-- `own` is a vote account as the chain has it, `now` the one that the engine keeps in a set of stakes. The reading says what may be empty. -/
def Kept (r : Reading) (own now : Bytes) : Prop := SameAccount own now ∨ (r.keepsEveryField = false ∧
  match readVote own, readVote now with
  | some a, some b => { b with withdrawer := a.withdrawer, votes := a.votes, root := a.root, time := a.time } = a
      ∧ (b.withdrawer = a.withdrawer ∨ b.withdrawer = zeros 32) ∧ (b.votes = a.votes ∨ b.votes = []) ∧ (b.root = a.root ∨ b.root = none) ∧ (b.time = a.time ∨ b.time = zeros 16)
  | _, _ => False)
instance (r : Reading) (a b : Bytes) : Decidable (Kept r a b) := by
  unfold Kept; exact @instDecidableOr _ _ _ (@instDecidableAnd _ _ _ (by split <;> infer_instance))

/-- twice the same stakes, whatever the indices are; `a` is the one that `b` has to be -/
structure SameStakes (r : Reading) (a b : Stakes) : Prop where
  total : a.total = b.total
  identities : a.identities = b.identities
  authorized : a.authorized = b.authorized
  more : r.keepsEveryField = true → a.more = b.more
  number : a.voters.length = b.voters.length
  voters : ∀ x ∈ a.voters.zip b.voters, x.1.key = x.2.key ∧ x.1.stake = x.2.stake ∧ Kept r x.1.account x.2.account

/-- The stakes for consensus in epoch `e` are needed in epoch `now`: in this epoch and later for consensus, and those of the epoch before
    while its rewards are being paid: "Older snapshots supply delayed commission and consensus inputs under their existing rules." -/
def Needed (rewards : Bool) (now e : Nat) : Prop := now ≤ e ∨ (rewards = true ∧ now = e + 1)
instance (b : Bool) (n e : Nat) : Decidable (Needed b n e) := inferInstanceAs (Decidable (_ ∨ _))

/-- What is in memory now, against what was seen there before. "Publication MUST NOT change when consensus inputs are
    captured or reinterpret an already captured entry as an input for a different epoch." -/
structure Captured (c : Recording) (rewards : Bool) (old new : List (Nat × Stakes)) (now known : Nat) : Prop where
  same : ∀ x ∈ new, ∀ m, old.lookup x.1 = some m → x.2 = m
  /-- what is still needed is still there -/
  kept : ∀ x ∈ old, Needed rewards now x.1 → (new.lookup x.1).isSome = true
  /-- nothing came up for an epoch whose stakes had to be selected earlier. (With other offsets they are selected in the
      middle of an epoch: "Configurations with other schedule offsets retain their existing behavior".) -/
  nothingNew : c.offset = c.slotsPerEpoch → ∀ x ∈ new, x.1 ≤ known → (old.lookup x.1).isSome = true

/-! ## Publication, funding, closure [Publication and Funding, Activation, Retention, and Closure] -/

def Boundary.paidTo (b : Boundary) (e : Nat) : Nat := (b.paid.lookup e).getD 0

/-- An account after the runtime credited something to it; a new one belongs to the system program. -/
def credit (a : Option Account) (amount : Nat) : Option Account :=
  if amount = 0 then a else match a with
  | none => some { lamports := amount, owner := .system, executable := false, data := [] }
  | some a => some { a with lamports := a.lamports + amount }

def balance (a : Option Account) : Nat := (a.map (·.lamports)).getD 0

/-- "the current rent-exempt minimum for the serialized data": "At 5,080 lamports per byte and 128 bytes of account
    overhead" it is the price of `128 + length` bytes. An account without any lamport would not exist. -/
def rentFor (rate length : Nat) : Nat := max 1 ((128 + length) * rate)

/-- "On the first block of each epoch `E` after activation" a snapshot is due. -/
def Due (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Prop :=
  On r c p b ∧ (p.epoch.isSome = true ∨ r.genesisPublishes = true)
instance (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Decidable (Due r c p b) := inferInstanceAs (Decidable (_ ∧ _))

/-- The lower end of the window, `max(A, E.saturating_sub(7))` -/
def lowest (p : Past) (b : Boundary) : Nat := max (p.first.getD b.epoch) (b.epoch - 7)

/-- "every expired epoch stakes account". "Closure MUST affect only accounts owned by the epoch stakes owner address." -/
def Closes (r : Reading) (p : Past) (b : Boundary) (e : Nat) : Prop :=
  e ≠ b.epoch ∧ e < lowest p b ∧ Ours (p.state.at e)
  ∧ (e ∈ p.published ∨ if e < p.first.getD b.epoch then r.closesEarlier = true else r.closesSkipped = true)
instance (r : Reading) (p : Past) (b : Boundary) (e : Nat) : Decidable (Closes r p b e) :=
  inferInstanceAs (Decidable (_ ∧ _ ∧ _ ∧ (_ ∨ _)))

/-- "Set its balance to the greater of its existing balance and the current rent-exempt minimum"; `rate` is the price of
    rent after this block, `length` that of the data -/
def funded (r : Reading) (p : Past) (b : Boundary) (rate length : Nat) : Nat :=
  let rent := rentFor (if r.newRent then rate else p.state.rate) length
  let before := balance (p.state.at b.epoch)
  let paid := b.paidTo b.epoch
  if r.rewardsFirst then max (before + paid) rent else max before rent + paid

/-- "Repeating publication for an already-published epoch leaves both its data and balance unchanged." The chain itself
    published it: an account that only looks the same is no publication. -/
def Already (p : Past) (b : Boundary) (data : Bytes) : Prop :=
  b.epoch ∈ p.published ∧ (p.state.at b.epoch).any (fun a => a.owner = .ours ∧ a.data = data) = true
instance (p : Past) (b : Boundary) (d : Bytes) : Decidable (Already p b d) := inferInstanceAs (Decidable (_ ∧ _))

/-- The engine's own stakes for the next epoch have the vote accounts as they were before this block, also what the format omits: it was all
    there at the boundary, and "Clients MUST retain that history"; "Do not synthesize complete vote accounts". -/
def Whole (r : Reading) (voters : List Voter) (m : Stakes) : Prop :=
  voters.length = m.voters.length ∧ ∀ x ∈ voters.zip m.voters, x.1.key = x.2.key ∧ Kept r x.1.account x.2.account
instance (r : Reading) (v : List Voter) (m : Stakes) : Decidable (Whole r v m) := inferInstanceAs (Decidable (_ ∧ _))

/-- This account of the epoch is as the text wants it; `rate` is the price of rent after this block. -/
structure Published (r : Reading) (p : Past) (b : Boundary) (rate : Nat) (a : Account) : Prop where
  /-- "a runtime-managed account with a dedicated owner address" -/
  owner : a.owner = .ours
  flag : r.flagCounts = true → a.executable = false
  /-- The data are a well-formed snapshot of this epoch, about exactly the selected vote accounts as they were before this
      block. And the engine has stakes for consensus in `E + 1`, which say the same, with the same signer indices: an engine
      that has none cannot publish, and "no stakes" are not "no vote accounts". -/
  data : ∃ s, Is a.data s ∧ WellFormed b.good b.epoch s ∧ SameVoters r b.voters s
    ∧ ∃ m, b.memory.lookup (b.epoch + 1) = some m ∧ Agrees r m s ∧ Ranked m s ∧ Whole r b.voters m
  lamports : a.lamports = if Already p b a.data then balance (p.state.at b.epoch) + b.paidTo b.epoch else funded r p b rate a.data.length

/-- what the runtime adds: "the shortfall supplied by the runtime" -/
def minted (p : Past) (b : Boundary) (t : State) : Nat :=
  balance (t.at b.epoch) - (balance (p.state.at b.epoch) + b.paidTo b.epoch)

/-- what is paid to an account that is closed at this boundary goes with it -/
def Reading.paidThenClosed (r : Reading) : Bool := r.rewardsFirst || r.rewardsBeforeClosing

/-- "reducing capitalization by its full balance. The burn includes lamports transferred to the account by users." -/
def burned (r : Reading) (p : Past) (b : Boundary) : Nat :=
  (((p.state.epochs.map (·.1)).filter (Closes r p b ·)).map fun e =>
    balance (p.state.at e) + if r.paidThenClosed then b.paidTo e else 0).sum

def Boundary.paidAll (b : Boundary) : Nat := (b.paid.map (·.2)).sum + b.paidOwner

/-- The first block of an epoch for which a snapshot is due, from the state `p.state` to the state `t` -/
structure Publishes (r : Reading) (p : Past) (b : Boundary) (t : State) : Prop where
  /-- steps 1 and 2 of [Publication and Funding] -/
  published : (r.replacesPlanted = true ∨ ¬ Ours (p.state.at b.epoch)) → ∃ a, t.at b.epoch = some a ∧ Published r p b t.rate a
  kept : ¬ (r.replacesPlanted = true ∨ ¬ Ours (p.state.at b.epoch)) →
    t.at b.epoch = credit (p.state.at b.epoch) (b.paidTo b.epoch)
  /-- step 3: "clear the data and zero the lamport balance of every expired epoch stakes account", and "a jump across
      multiple epochs still closes every previously published account below it". Nothing at all may be left of it. -/
  closed : ∀ e, Closes r p b e → t.at e = if r.paidThenClosed then none else credit none (b.paidTo e)
  /-- "Publish only `epoch_stakes(A)`. No earlier snapshot is backfilled, and no future snapshot epoch is published."
      "The snapshot is immutable until closure." "System-owned placeholders are left unchanged." -/
  others : ∀ e, e ≠ b.epoch → ¬ Closes r p b e → t.at e = credit (p.state.at e) (b.paidTo e)
  /-- An account of this owner at an address that belongs to no epoch is no epoch stakes account. (No commission gets
      there: a collector has to belong to the system program, SIMD-0232.) -/
  elsewhere : t.elsewhere = p.state.elsewhere
  /-- "Feature activation MUST NOT create, fund, or modify an account at the owner address." -/
  ownerAddress : t.ownerAddress = credit p.state.ownerAddress b.paidOwner
  /-- "Increase capitalization only by the shortfall supplied by the runtime", and reduce it by what is closed. What
      else changes the sum in this block (inflation, tickets) is exactly what all other accounts got or lost. Whether
      these got the right amount is in `AsWithout`. -/
  money : t.capitalization + p.state.rest + burned r p b = p.state.capitalization + t.rest + minted p b t + b.paidAll

/-- The first block of an epoch for which nothing is due: the runtime leaves all these addresses alone. -/
structure Untouched (p : Past) (b : Boundary) (t : State) : Prop where
  all : ∀ e, t.at e = credit (p.state.at e) (b.paidTo e)
  elsewhere : t.elsewhere = p.state.elsewhere
  ownerAddress : t.ownerAddress = credit p.state.ownerAddress b.paidOwner
  money : t.capitalization + p.state.rest = p.state.capitalization + t.rest + b.paidAll

/-! ## Everything else is as without the feature [Security Considerations]

  "It does not alter stake selection or reward calculation." "It changes no existing account layout, sysvar, RPC method, or
  reward rule." The recording of the engine without the feature shows what all other accounts get in the same block. -/

def apart (a b : Nat) : Nat := (a - b) + (b - a)

/-- the largest difference between the two sums of all money, up to this block -/
def differs (p : Past) (w : Without) : Nat := max p.differed (apart p.state.capitalization w.capitalization)

/-- Inflation is a share of all money, and the sum of all money is another one after rent was minted or an account burned: the
    same share of the difference is left as room. The share is what the other chain's sum moved by in this epoch, and a
    thousandth in any case (on mainnet an epoch pays less: 8 % in a year of 182 epochs); and 10 lamports for each vote
    account, as each reward is rounded on its own. Before the first publication there is no difference and no room. -/
def room (p : Past) (w : Without) : Nat :=
  if differs p w = 0 then 0 else
    differs p w / 1000 + differs p w * (w.up + w.down + apart w.after w.rest) / w.capitalization + 10 * (w.voters.length + 1)

/-- SIMD-0232 on block revenue: the collector "Must be a system program owned account"; otherwise "the fees collected for that block will be
    burned". In the other chain nothing is published, so its fees went to an address that has an account of this owner here. (What is at
    these addresses changes hands at a boundary only, so the state at the end of the epoch says it for all its blocks.) -/
def feesBurned (p : Past) (w : Without) : Nat := ((w.fees.filter fun x => Ours (p.state.at x.1)).map (·.2)).sum

/-- what a payee gained and lost in all these steps together -/
def gains (l : List (Bytes × Nat × Nat)) (k : Bytes) : Nat := ((l.filter (·.1 = k)).map (·.2.1)).sum
def losses (l : List (Bytes × Nat × Nat)) (k : Bytes) : Nat := ((l.filter (·.1 = k)).map (·.2.2)).sum
/-- each payee gets the same in both chains -/
def SamePay (a b : List (Bytes × Nat × Nat)) (room : Nat) : Prop :=
  ∀ x ∈ a ++ b, apart (gains a x.1 + losses b x.1) (losses a x.1 + gains b x.1) ≤ room
instance (a b : List (Bytes × Nat × Nat)) (n : Nat) : Decidable (SamePay a b n) := inferInstanceAs (Decidable (∀ _ ∈ _, _))

structure AsWithout (r : Reading) (p : Past) (b : Boundary) (t : State) (w : Without) : Prop where
  /-- All other accounts together get or lose the same: the balance of a closed account goes to nobody, the rent of a new
      one comes from nobody. -/
  others : apart (t.rest + w.rest) (p.state.rest + w.after) ≤ room p w
  /-- the same between the last boundary and this one: what the runtime mints there (rewards paid in parts) or burns -/
  between : apart (p.up + w.down + feesBurned p w) (p.down + w.up) ≤ room p w
  /-- "Inflation collector lookup continues to use live vote-account state"; "Publishing a collector here does not make it the
      payment destination": each vote account, identity and collector gets what it gets without the feature, in this block and
      between the last boundary and this one. -/
  payees : SamePay b.moved w.moved (room p w)
  payeesInside : SamePay p.moved w.movedInside (room p w)
  rate : t.rate = w.rate
  /-- the same vote accounts are selected, with the same stakes (rewards of all epochs so far are in them) -/
  voters : (∀ x ∈ b.voters, ∃ y ∈ w.voters, y.1 = x.key ∧ apart x.stake y.2 ≤ (b.epoch + 1) * room p w) ∧ ∀ y ∈ w.voters, ∃ x ∈ b.voters, x.key = y.1
  /-- The runtime credits no more to these addresses than it does there: money cannot be minted for them under the name of a
      commission. (Less is possible: SIMD-0232 pays only to accounts of the system program.) -/
  paid : (∀ x ∈ b.paid, x.2 ≤ (w.paid.lookup x.1).getD 0 + room p w) ∧ b.paidOwner ≤ w.paidOwner + room p w
    ∧ b.paidAll ≤ (w.paid.map (·.2)).sum + w.paidOwner + room p w
  /-- "any other inputs absent from this format [...], such as legacy authorized-voter state": those of the next epoch are the same. -/
  authorized : ∀ a, w.authorized = some a → ∀ m, b.memory.lookup (b.epoch + 1) = some m → m.authorized = a
  /-- "Keep that representation until every required historical input has an on-chain source or is no longer needed." -/
  older : r.keepsOldInMemory = true → ∀ x ∈ p.memory, x.1 ∈ w.sets → ¬ (0 < x.1 ∧ x.1 - 1 ∈ p.published ∧ Ours (t.at (x.1 - 1))) → (b.memory.lookup x.1).isSome = true

/-- The recording lists each address once: a condition on the recorder, not on the engine. -/
def Tidy (t : State) : Prop := (t.epochs.map (·.1)).Nodup
instance (t : State) : Decidable (Tidy t) := inferInstanceAs (Decidable (List.Nodup _))

/-- Epochs only go up, the chain begins with epoch 0, the epoch is the one that the schedule gives this slot, and each
    credit is listed once. -/
structure TidyBoundary (c : Recording) (p : Past) (b : Boundary) : Prop where
  later : p.epoch.all (· < b.epoch) = true
  genesis : p.epoch = none → b.epoch = 0
  slot : c.Has b.epoch b.slot
  paid : (b.paid.map (·.1)).Nodup

/-- SIMD-0232 on commissions: the collector "Must be a system program owned account". So none is paid to an account that is one of this owner
    before this block and after it. -/
def NoneToOurs (p : Past) (b : Boundary) (t : State) : Prop := ∀ x ∈ b.paid, x.2 = 0 ∨ ¬ (Ours (p.state.at x.1) ∧ Ours (t.at x.1))
instance (p : Past) (b : Boundary) (t : State) : Decidable (NoneToOurs p b t) := inferInstanceAs (Decidable (∀ _ ∈ _, _))

def BoundaryOk (r : Reading) (c : Recording) (p : Past) (b : Boundary) : Option State → Prop
  /- "An incompatible active state MUST be rejected explicitly": only then may the engine stop. -/
  | none => TidyBoundary c p b ∧ On r c p b ∧ ¬ Ready r c p b
  | some t => TidyBoundary c p b ∧ Tidy t ∧ (On r c p b → Ready r c p b) ∧ Switches r c p b t
      ∧ (p.epoch.isSome = true → Captured c t.rewards p.memory b.memory b.epoch (if b.forced then b.epoch - 1 else b.epoch))
      -- "Neither the owner address nor the per-epoch PDAs are added to the reserved account keys."
      ∧ b.reserved = false
      ∧ NoneToOurs p b t
      ∧ (∀ w, b.without = some w → AsWithout r p b t w)
      ∧ (Due r c p b → Publishes r p b t) ∧ (¬ Due r c p b → Untouched p b t)

/-! ## Between the boundaries [Account Addresses and Owner] -/

/-- the same account, perhaps with more money: "Transfers to a retained account can increase its balance without
    changing the snapshot." "Transactions cannot modify their data or owner, or debit their lamports." -/
def Richer (a b : Account) : Prop :=
  b.owner = a.owner ∧ b.executable = a.executable ∧ b.data = a.data ∧ a.lamports ≤ b.lamports
instance (a b : Account) : Decidable (Richer a b) := inferInstanceAs (Decidable (_ ∧ _ ∧ _ ∧ _))

/-- an empty account of the system program -/
def Plain (a : Account) : Prop := a.owner = .system ∧ a.executable = false ∧ a.data = []
instance (a : Account) : Decidable (Plain a) := inferInstanceAs (Decidable (_ ∧ _ ∧ _))

/-- One of these addresses in the middle of an epoch: "Transactions can fund these addresses without gaining control of
    them." Nobody has a key for them, so what is there stays and can only get more money, and what is new is an empty
    account. (An account of any other program, which only the genesis file can have put there, is that program's affair;
    but it can't become one of this owner.) -/
def Held (a b : Option Account) : Prop := match a with
  | none => b.all (fun b => decide (Plain b)) = true
  | some a => if a.owner = .other then ¬ Ours b else ∃ x, b = some x ∧ Richer a x
instance (a b : Option Account) : Decidable (Held a b) := by
  unfold Held; split
  · infer_instance
  · split
    · infer_instance
    · next a _ => exact match b with
        | none => isFalse (by rintro ⟨x, h, _⟩; cases h)
        | some x => if h : Richer a x then isTrue ⟨x, rfl, h⟩ else isFalse (by rintro ⟨y, e, h'⟩; cases e; exact h h')

/-- the money at all these addresses -/
def State.own (s : State) : Nat := (s.epochs.map (·.2.lamports)).sum + (s.elsewhere.map (·.2.lamports)).sum + balance s.ownerAddress
/-- everything that the recording has, added up -/
def State.total (s : State) : Nat := s.rest + s.own

/-- "Only the runtime creates and closes the epoch stakes accounts", and only in the first block of an epoch. -/
structure Within (s t : State) (i : Inside) : Prop where
  epochs : ∀ e, Held (s.at e) (t.at e)
  /-- "If it is already funded, it remains a non-executable, system-owned account with no data." -/
  ownerAddress : Held s.ownerAddress t.ownerAddress
  /-- Accounts of this owner at other addresses: nobody can change them either. New ones may come, as every user may give an
      account of his own to any owner; they are no epoch stakes accounts. -/
  elsewhere : ∀ x ∈ s.elsewhere, ∃ y ∈ t.elsewhere, y.1 = x.1 ∧ Richer x.2 y.2
  /-- the chain's own count of all money is right -/
  money : t.capitalization + s.total = s.capitalization + t.total
  /-- "Increase capitalization only by the shortfall supplied by the runtime": between the boundaries these accounts gain
      only what others lose. -/
  gained : t.own ≤ s.own + i.fell
  /-- SIMD-0232: block fees go to accounts of the system program only. -/
  fees : ∀ x ∈ i.fees, ¬ Ours (t.at x.1)
  rate : t.rate = s.rate
  features : s.feature.Between t.feature ∧ s.alpenglow.Between t.alpenglow ∧ s.ticket.Between t.ticket

/-- "Transactions can fund these addresses": the address is never the reason why a transfer fails. It may fail if the
    account would have less than the rent-exempt minimum after it, as for every other address. -/
def Arrives (s : State) (to : Option Nat) (lamports : Nat) (went : Bool) : Prop :=
  let a := match to with | some e => s.at e | none => s.ownerAddress
  went = true ∨ balance a + lamports < rentFor s.rate ((a.map (·.data.length)).getD 0)
instance (s : State) (e : Option Nat) (l : Nat) (w : Bool) : Decidable (Arrives s e l w) := inferInstanceAs (Decidable (_ ∨ _))

/-! ## Loading a snapshot [Snapshot Loading and Migration] -/

/-- Epochs that were published and are retained, at the block that was saved -/
def Retained (p : Past) (now S : Nat) : Prop := S ∈ p.published ∧ max (p.first.getD now) (now - 7) ≤ S ∧ S ≤ now
instance (p : Past) (now S : Nat) : Decidable (Retained p now S) := inferInstanceAs (Decidable (_ ∧ _ ∧ _))

/-- An account has the stakes for consensus in epoch `e`: "Its consensus epoch is `S + 1`." -/
def HasAccount (p : Past) (now e : Nat) : Prop := 0 < e ∧ Retained p now (e - 1) ∧ Ours (p.state.at (e - 1))
instance (p : Past) (now e : Nat) : Decidable (HasAccount p now e) := inferInstanceAs (Decidable (_ ∧ _ ∧ _))

/-- whether the reading refuses an account of this owner that should not be there; four kinds -/
def refusesExtra (r : Reading) (p : Past) (now e : Nat) : Bool :=
  if now < e then r.refusesLater
  else if e < p.first.getD now then r.refusesEarlier
  else if e < now - 7 then r.refusesExpired
  else r.refusesSkipped

/-- "MUST fail snapshot loading": each way in which a snapshot is wrong -/
inductive Wrong (r : Reading) (c : Recording) (p : Past) (l : Load) (now : Nat) : Prop where
  /-- "Clients MUST also check this prerequisite [...] when restoring a snapshot with the feature active." -/
  | offset : c.offset ≠ c.slotsPerEpoch → Wrong r c p l now
  | features : r.featuresNeeded = true → ¬ (p.state.alpenglow.OnAt true l.slot ∧ p.state.ticket.OnAt true l.slot) → Wrong r c p l now
  /-- "Missing data for an epoch known to have published is an error." A placeholder does not count as published. -/
  | missing (S : Nat) : Retained p now S → ¬ Ours (p.state.at S) →
      (r.missingNeverAllowed = true ∨ (l.manifest.lookup (S + 1)).isSome = true) → Wrong r c p l now
  /-- "A malformed published account" -/
  | malformed (S : Nat) (a : Account) : Retained p now S → p.state.at S = some a → a.owner = .ours →
      ¬ (∃ s, Is a.data s ∧ WellFormed l.good S s) → Wrong r c p l now
  /-- "or a disagreement with manifest fields representing the same historical inputs" -/
  | disagrees (S : Nat) (a : Account) (m : Stakes) : Retained p now S → p.state.at S = some a → a.owner = .ours →
      l.manifest.lookup (S + 1) = some m → ¬ (∃ s, Is a.data s ∧ Agrees r m s) → Wrong r c p l now
  | flag (S : Nat) (a : Account) : r.flagCounts = true → Retained p now S → p.state.at S = some a → a.owner = .ours →
      a.executable = true → Wrong r c p l now
  | poor (S : Nat) (a : Account) : r.refusesPoor = true → Retained p now S → p.state.at S = some a → a.owner = .ours →
      a.lamports < rentFor p.state.rate a.data.length → Wrong r c p l now
  /-- accounts of this owner that should not be there -/
  | extra (e : Nat) : Ours (p.state.at e) → ¬ Retained p now e → refusesExtra r p now e = true → Wrong r c p l now
  /-- The file lacks stakes that the chain had, and an account has them. -/
  | lost (e : Nat) : e ∈ l.had.map (·.1) → (l.manifest.lookup e).isNone = true → HasAccount p now e →
      (if Needed p.state.rewards now e then r.refusesWithoutStakes else r.refusesWithoutOldStakes) = true → Wrong r c p l now
  /-- The file lacks stakes that the chain had, and no account has them: "reject a snapshot lacking a required input from
      either source". Consensus needs those of this epoch and the next, and the rewards that are being paid those of the epoch before,
      whatever else can be read differently. -/
  | nowhere (e : Nat) : e ∈ l.had.map (·.1) → (l.manifest.lookup e).isNone = true → ¬ HasAccount p now e →
      (Needed p.state.rewards now e ∨ r.refusesOldNowhere = true) → Wrong r c p l now
  /-- The chain itself never had the stakes for this epoch or the next, and neither file nor account has them. -/
  | gap (e : Nat) : r.refusesAfterGap = true → (e = now ∨ e = now + 1) → e ∉ l.had.map (·.1) → (l.manifest.lookup e).isNone = true →
      ¬ HasAccount p now e → Wrong r c p l now
  | others (x : Nat × Stakes) : r.refusesOtherVoters = true → x ∈ l.manifest →
      (l.had.lookup x.1).any (·.authorized ≠ x.2.authorized) = true → Wrong r c p l now

/-- A retained account is missing and nothing in the snapshot says so. Then the reading gives no verdict. -/
def NoVerdict (r : Reading) (p : Past) (l : Load) (now : Nat) : Prop :=
  r.missingNeverAllowed = false ∧ ∃ S, Retained p now S ∧ ¬ Ours (p.state.at S) ∧ (l.manifest.lookup (S + 1)).isNone = true

/-- Each field of a vote account that this format omits is the chain's own, or empty if the reading allows that; each one for itself. (The last entry of
    the history is in the format, and `Agrees` is about it.) -/
def Bare (mayBeEmpty : Bool) (own : Option Vote) (v : Vote) : Prop :=
  let fine (empty : Prop) (same : Vote → Prop) : Prop := (mayBeEmpty = true ∧ empty) ∨ ∃ o, own = some o ∧ same o
  fine (v.withdrawer = zeros 32) (·.withdrawer = v.withdrawer) ∧ fine (v.votes = []) (·.votes = v.votes) ∧ fine (v.root = none) (·.root = v.root)
  ∧ fine (v.voters = []) (·.voters = v.voters) ∧ fine (v.time = zeros 16) (·.time = v.time) ∧ fine (v.credits.length ≤ 1) (·.credits = v.credits)
instance (e : Bool) (own : Option Vote) (v : Vote) : Decidable (Bare e own v) := by
  unfold Bare
  have (q : Vote → Prop) [DecidablePred q] : Decidable (∃ o, own = some o ∧ q o) := match own with
    | none => isFalse (by rintro ⟨_, h, _⟩; cases h)
    | some o => if h : q o then isTrue ⟨o, rfl, h⟩ else isFalse (by rintro ⟨_, e, h'⟩; cases e; exact h h')
  infer_instance

def mayBeEmpty (r : Reading) (had : Option Stakes) : Bool := !r.emptyIsInvented || had.isNone

/-- Stakes that only an account had: "Do not synthesize complete vote accounts with invented values for omitted fields." What
    the format omits is empty afterwards (if the reading allows that), or it is what the chain had (which a client may find elsewhere in the snapshot). -/
def Honest (r : Reading) (had : Option Stakes) (m : Stakes) : Prop :=
  ((mayBeEmpty r had = true ∧ m.authorized = []) ∨ had.any (·.authorized = m.authorized) = true)
  ∧ ∀ x ∈ m.voters, (had.any fun h => h.voters.any fun y => decide (y.key = x.key ∧ SameAccount y.account x.account)) = true
      ∨ (readVote x.account).any (fun v => decide (Bare (mayBeEmpty r had) (had.bind fun h => (h.voters.find? (·.key = x.key)).bind fun y => readVote y.account) v)) = true
instance (r : Reading) (h : Option Stakes) (m : Stakes) : Decidable (Honest r h m) := inferInstanceAs (Decidable (_ ∧ _))

/-- What has to hold for every snapshot that is taken, also for one from before the activation -/
structure Preserved (r : Reading) (p : Past) (l : Load) (now : Nat) (x : Loaded) : Prop where
  /-- "Load it from the same bank's restored account state": the accounts are those that were saved. -/
  state : x.state = p.state
  /-- "Keep that representation", "Preserve any legacy input still needed": the stakes of the manifest are in memory. -/
  kept : ∀ m ∈ l.manifest, Needed p.state.rewards now m.1 ∨ r.keepsOld = true → (x.stakes.lookup m.1).isSome = true
  /-- What is in memory has a source. It is what the manifest says, with "the full history" and "any other inputs absent from
      this format", or an account has it: "Such an absence does not mean an empty validator set." -/
  sourced : ∀ y ∈ x.stakes, match l.manifest.lookup y.1 with
    | some m => SameStakes r m y.2
    | none => HasAccount p now y.1 ∧ Honest r (l.had.lookup y.1) y.2
  /-- The engine uses the same signer indices for the same stakes as before. -/
  ranks : ∀ y ∈ x.stakes, ∀ h, l.had.lookup y.1 = some h → SameStakes r h y.2 → y.2.ranks = h.ranks

/-- With the feature on: "clients MUST rebuild the corresponding cache fields from `epoch_stakes(S)`" -/
structure Rebuilt (r : Reading) (p : Past) (l : Load) (now : Nat) (x : Loaded) : Prop where
  /-- "Restore stake and identity mappings, commissions, BLS keys and indices" -/
  agrees : ∀ S, ∀ a m, Retained p now S → p.state.at S = some a → a.owner = .ours → x.stakes.lookup (S + 1) = some m →
    ∃ s, Is a.data s ∧ Agrees r m s ∧ Ranked m s
  /-- Whatever is needed now and whatever the saved chain had in memory is there, if an account has it. -/
  there : ∀ S, Retained p now S → Ours (p.state.at S) →
    (Needed p.state.rewards now (S + 1) ∨ (l.had.lookup (S + 1)).isSome = true ∨ r.rebuildsAll = true) → (x.stakes.lookup (S + 1)).isSome = true

/-- The feature is on in the block that was saved: the chain published, or the account of the feature says so. -/
def OnInFile (p : Past) (l : Load) : Prop := p.first.isSome = true ∨ p.state.feature.OnAt true l.slot
instance (p : Past) (l : Load) : Decidable (OnInFile p l) := inferInstanceAs (Decidable (_ ∨ _))

/-- "Older snapshots remain loadable through the legacy path when they predate activation." What the engine without the
    feature refuses did not become unloadable by this upgrade. -/
def OldPath (r : Reading) (l : Load) : Prop := match l.without with
  | some taken => taken = false
  | none => r.trustsOldPath = true ∨ l.manifest ≠ l.had

/-- "Keep that representation until every required historical input has an on-chain source or is no longer needed." "An
    eight-epoch wait alone therefore does not authorize manifest removal." So the engine writes the stakes into the file that
    it has in memory; `mayRetire` is about those that an account has too. -/
structure Saved (r : Reading) (c : Recording) (p : Past) (l : Load) (now : Nat) : Prop where
  slot : c.Has now l.slot
  /-- what is in memory is what was there in the blocks before -/
  memory : Captured c p.state.rewards p.memory l.had now (now + 1)
  /-- also the older ones that no account has -/
  older : r.keepsOldInMemory = true → ∀ x ∈ p.memory, ¬ HasAccount p now x.1 → (l.had.lookup x.1).isSome = true
  file : ∀ e ∈ l.left, r.mayRetire = true ∧ HasAccount p now e

def LoadOk (r : Reading) (c : Recording) (p : Past) (l : Load) (now : Nat) (after : Option Loaded) : Prop :=
  -- a part of a snapshot, and the reading says that the text is not about that
  (l.partly = true ∧ r.partialCounts = false) ∨
  Saved r c p l now ∧ match after with
  | none =>
    -- nobody promised that a part is enough
    (OnInFile p l → l.partly = true ∨ Wrong r c p l now ∨ NoVerdict r p l now)
    ∧ (¬ OnInFile p l → OldPath r l)
  | some x => Preserved r p l now x ∧ (OnInFile p l → ¬ Wrong r c p l now ∧ Rebuilt r p l now x)

/-! ## The whole recording -/

def StepOk (r : Reading) (c : Recording) (p : Past) : Step → Prop
  | .boundary b after => BoundaryOk r c p b after
  /- the engine may not stop in the middle of an epoch -/
  | .within i after => p.epoch.isSome = true ∧ ∃ t, after = some t ∧ Tidy t ∧ Within p.state t i
  | .transfer to lamports went => p.epoch.isSome = true ∧ Arrives p.state to lamports went
  | .byHand after _ => p.epoch.isSome = true ∧ Tidy after
  | .reduced after => ∃ now, p.epoch = some now ∧ Tidy after ∧
      (r.reducedKeeps = true → ∀ S ∈ p.published, Retained p now S → after.at S = p.state.at S)
  | .load l after => ∃ now, p.epoch = some now ∧ LoadOk r c p l now after
  /- Nothing was loaded, so nobody knows whether the engine refuses what it has to refuse. Only its loader can do that. -/
  | .unsaved _ => False

/-- the largest difference between the two sums so far, after this first block -/
def Past.sumOf (p : Past) (b : Boundary) : Nat := (b.without.map (differs p)).getD p.differed

/-- what the next step starts from; `none` after the engine stopped, as nothing can follow then. After a snapshot was
    refused, the chain that was saved goes on. -/
def Past.next (r : Reading) (c : Recording) (p : Past) : Step → Option Past
  | .boundary _ none => none
  | .boundary b (some t) =>
    if Due r c p b then
      some { state := t, epoch := some b.epoch, first := some (p.first.getD b.epoch), published := b.epoch :: p.published, memory := b.memory, up := 0, down := 0, differed := p.sumOf b }
    else some { p with state := t, epoch := some b.epoch, memory := b.memory, up := 0, down := 0, moved := [], differed := p.sumOf b }
  | .within _ none => none
  | .within i (some t) => some { p with
      state := t, moved := p.moved ++ i.moved, up := p.up + (t.capitalization - p.state.capitalization), down := p.down + (p.state.capitalization - t.capitalization) }
  | .transfer .. => some p
  | .byHand t none => some { p with state := t }
  | .byHand t (some l) => some { p with state := t, first := l.min?, published := l }
  | .reduced t => some { p with state := t }
  | .load _ none => some p
  | .load _ (some x) => some { p with state := x.state, memory := x.stakes }
  | .unsaved _ => some p

def FollowsFrom (r : Reading) (c : Recording) : Past → List Step → Prop
  | _, [] => True
  | p, s :: rest => StepOk r c p s ∧ match p.next r c s with
    | some q => FollowsFrom r c q rest
    | none => rest = []

def Recording.past (c : Recording) : Past := { state := c.start, epoch := none, first := none, published := [], memory := [], up := 0, down := 0, differed := 0 }

/-- **The recorded chain follows SIMD-0676**, in this reading of the text. -/
def Follows (r : Reading) (c : Recording) : Prop := Tidy c.start ∧ c.finished = true ∧ FollowsFrom r c c.past c.steps

end EpochStakes
