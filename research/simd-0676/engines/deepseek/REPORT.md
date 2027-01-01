# Report: SIMD-0676 "On-Chain Epoch Stakes" in the fang engine

Feature: `on_chain_epoch_stakes`, id `2cuCgLgm8oGdMYMJquJQrCqPNCvsipCPibgAXWHuFLuR`.
Nothing in this report is copied from, or remembered of, any existing code for SIMD-0676: I know of no implementation of it. Every
decision below is derived from `/work/text/SIMD-0676.md`, the other texts it refers to, and the code that is in the box.

## 1. What changed, and why

### 1.1 The feature (`rattlesnake/patch/agave-feature-set/src/lib.rs`)

| line | change |
|------|--------|
| 1614 | `pub mod on_chain_epoch_stakes { solana_pubkey::declare_id!("2cuCgLgm8oGdMYMJquJQrCqPNCvsipCPibgAXWHuFLuR"); }` |
| 87 | `pub on_chain_epoch_stakes: bool` in `FeatureSnapshot` |
| 195 | `on_chain_epoch_stakes: is_active(&on_chain_epoch_stakes::ID)` in `From<&AHashMap<Pubkey, u64>> for FeatureSnapshot` |
| 2769 | `(on_chain_epoch_stakes::id(), "SIMD-0676: On-Chain Epoch Stakes")` in `FEATURE_NAMES` |

The feature is known to the feature set, is inactive until the chain turns it on, and costs one hash lookup in a `FeatureSet` and one
`bool` in a snapshot. `FeatureSnapshot` is not serialized anywhere, so no wire format changes.

### 1.2 The account format (`rattlesnake/patch/solana-runtime/src/epoch_stakes_account.rs`, new, 414 lines)

`pub mod epoch_stakes_account` (declared in `src/lib.rs:23`). This file knows the layout and nothing about banks:

* `owner::ID` = `EpochStakes11111111111111111111111111111111` (bytes `038a9a33aac45158b2cdb69ecd7d2f3271fbe05f7e4a47522ce3611800000000`).
* `address(epoch)` = `find_program_address([b"epoch_stakes", epoch.to_le_bytes()], owner)` (line 70).
* `VERSION = 1`, `HEADER_SIZE = 32`, `ENTRY_SIZE = 248`, `MAX_ENTRIES = 2000`, `MAX_DATA_LEN = 496_032`, `RETAINED = 8`, and the byte
  offsets of every header and entry field as constants (lines 44-67), used by both the writer and the reader so they cannot drift apart.
* `Entry` (line 76, built by `Entry::new` at line 95) with the fourteen fields of the table in the text, and `Entry::new(vote_pubkey, delegated_stake, vote_account)` which
  fills them from the boundary vote state:
  * `node_pubkey` from the vote state view;
  * `accumulated_lamports`, `last_reward_epoch`, `previous_accumulated_lamports` from the last `epoch_credits` entry, or
    `(u64::MAX, 0, 0)` when the history is empty;
  * `inflation_rewards_commission_bps` / `block_revenue_commission_bps` from the vote state view, which already gives `percent * 100`
    and `10_000` for vote state formats without those fields (SIMD-0185);
  * `pending_delegator_rewards` (zero for formats without it), `bls_pubkey_compressed` (48 zero bytes when there is no key);
  * collectors: the vote state's, or `vote_pubkey` / `node_pubkey` for formats without them (SIMD-0232);
  * `location` = `[0, 0, 0]` (this engine has no location field anywhere, see §3).
* `signer_indices(&[Entry]) -> Vec<u16>` (line 187): the canonical Alpenglow signer index map of SIMD-0326, "BLS Signer Indices", computed
  from the entries themselves: drop entries with zero stake or without a BLS key that decodes to a point of G1, count compressed keys and
  validator identities among what remains, drop every entry whose key or identity occurs more than once, sort by stake descending and then
  by the 48 compressed key bytes ascending, number from zero; everything else gets `u16::MAX`. It is the same selection
  `BLSPubkeyToRankMap` makes, but from the account data, so that a loaded snapshot can check the stored indices without a vote account.
* `serialize(epoch, &[Entry])` (line 227) writes the header and the entries; `sort_entries` puts them in ascending `vote_pubkey` order;
  `total_stake` is a checked sum.
* `parse(epoch, data) -> Result<Snapshot, String>` (line 265) is the whole validation of a published account: version, header epoch,
  exact length `32 + 248 * n`, `n <= 2000`, all padding zero (header 8 bytes, 10 bytes and 4 bytes per entry), strictly increasing vote
  keys, header total equal to the checked sum of the delegated stakes, and every stored `bls_signer_index` equal to the canonical one.

### 1.3 Publication, funding, retention, closure, and the checks at the boundary
`rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs` (new, 215 lines, `mod on_chain_epoch_stakes;` at `bank.rs:262`).

* `check_on_chain_epoch_stakes_prerequisites` (line 25): `leader_schedule_slot_offset == slots_per_epoch`, `alpenglow` active,
  `validator_admission_ticket` active. Used by genesis, by the boundary and by snapshot loading.
* `on_chain_epoch_stakes_activation_epoch` (line 54): `A` is the epoch of the slot in the feature account's `activated_at`. No extra
  state, and it survives snapshots.
* `on_chain_epoch_stakes_retained` (line 62): `max(A, E - 7) ..= E`.
* `publish_epoch_stakes_account` (line 92): builds the entries from the vote accounts that the boundary selected for the leader schedule of
  `E + 1`, sorts them, assigns the signer indices, takes the rent-exempt minimum of the data with
  `get_minimum_balance_for_rent_exemption(data.len())`, sets the balance to `max(existing, minimum)`, and stores the account with
  `store_account_and_update_capitalization`, which raises the capitalization by the shortfall only. A repeated publication of the same
  epoch that would write the same bytes and balance returns before storing anything.
* `close_expired_epoch_stakes_accounts` (line 119): for every epoch in `A .. max(A, E - 7)` whose account is owned by the epoch stakes
  owner and has lamports, zero the data and the balance and store it; `store_account_and_update_capitalization` lowers the capitalization
  by the whole balance, transfers into the account included. Accounts owned by anybody else - the system-owned placeholders of the text -
  are skipped.
* `on_chain_epoch_stakes_at_boundary` (line 140): the panic when the active feature misses a prerequisite, then publication, then closure.
* `restore_epoch_stakes_from_accounts` (line 175): the snapshot-loading half, see §1.5.

Hooks (all guarded, they do nothing while the feature is off):

* `bank.rs:1980-1990` in `Bank::process_new_epoch`, right after `update_epoch_stakes(leader_schedule_epoch, Some(filtered...))` and
  before `begin_partitioned_rewards`: the vote accounts that `update_epoch_stakes` has just stored for the leader schedule of `E + 1`
  are cloned first and handed to `on_chain_epoch_stakes_at_boundary`. So the snapshot is:
  * the vote accounts *selected under SIMD-0357* at this boundary (`VoteAccounts::clone_and_filter_for_vat(2000,
    minimum_vote_account_balance_for_vat(), block_revenue_sharing)`), i.e. exactly "the inputs selected for the leader schedule in
    `E + 1`", with the same delegated stakes;
  * the vote state of the accounts db at the boundary, after feature activations, after stake activation and deactivation for `E`
    (`Stakes::calculate_activated_stake`), and *before* `begin_partitioned_rewards` sweeps pending delegator rewards or distributes
    inflation rewards.
* `bank.rs:1383-1396` in `Bank::new_from_genesis`: with the feature active at genesis, slot zero is the first block of epoch zero and
  publishes `epoch_stakes(0)` from the genesis stakes (the same set as the genesis bank's `epoch_stakes[1]`).

### 1.4 In-memory things that Agave would read again (`known_votes.rs`, `flat*`)

The accounts are written through `store_account_and_update_capitalization` -> `store_account` -> `store_accounts`, the very path every
other runtime-written account takes. That keeps in step everything this engine holds in memory instead of re-reading accounts:
the accounts-db write cache, the stakes cache (`check_and_store` ignores an owner that is neither the vote nor the stake program),
the accounts lt hash together with its in-memory account sums (`bank/account_sums.rs`, `enqueue_off_chain_accounts_lt_hash_updates`),
the flat table of `bank/flat.rs` (`flat_store` is called by `store_accounts_without_stakes_cache`) and the `rsflat` write-side stream. Nothing new is cached between blocks, so there is nothing to
reconstruct after a restart: the accounts themselves are the state, and `restore_epoch_stakes_from_accounts` reads them back from the
restored accounts db (through `load_do_not_populate_read_cache`, so the read cache is not polluted).

One in-memory thing *is* rebuilt on load: `VersionedEpochStakes::bls_pubkey_to_rank_map` is an `Arc<OnceLock<...>>`, and the rebuilt
entry gets a fresh lock with a map built from the account's entries. `has_same_rank_map` (`epoch_stakes.rs:483`) is `Arc::ptr_eq` and
is used only as a cache key (`certificates_ahead.rs:198`), so a fresh lock is harmless: the map's contents are the ones the manifest
gave, which the account has just confirmed entry by entry.

### 1.5 Snapshot loading (`serde_snapshot.rs:793`, `epoch_stakes.rs:280`)

`reconstruct_bank_from_fields` now calls `bank.restore_epoch_stakes_from_accounts()` after `Bank::new_from_snapshot` and turns its
`String` into `SnapshotError::RebuildStorages`, i.e. the snapshot is refused (`bank_from_snapshot_archives`, `bank_from_snapshot_dir`
and the stream loader all go through this function). The snapshot's own wire format is untouched: it still carries
`versioned_epoch_stakes` exactly as before (the text allows this).

What the load does, for every snapshot epoch `S` in `max(A, E - 7) ..= E` with `E` the epoch of the restored bank:

1. derive the address, load the account from the restored state (incremental-snapshot storages included, since it is the same accounts
   db), and take it only if it has lamports and is owned by the epoch stakes owner;
2. if it is there, validate it with `parse` (everything listed in §1.2);
3. if the snapshot's own epoch stakes hold an entry for the consensus epoch `S + 1`, compare every field the account holds with it and
   rebuild the entry from it: the delegated stake of every vote account, the membership, the identity map, the authorized voters, the
   total stake and the canonical BLS signer index map all come from the account; only what the account does not have (votes, stake
   history, the authorized-voter table) stays from the snapshot, because the text forbids inventing values for omitted fields. Any
   disagreement of a shared field refuses the snapshot;
4. if the account is missing while the snapshot still holds the epoch stakes of `S + 1` - which proves that a boundary into `S`
   happened on this chain, so publication was required - refuse the snapshot;
5. if the account is missing and the snapshot has no entry for `S + 1` either, say nothing: a skipped epoch, an epoch before `A`, or
   one the snapshot carries no input for. "Neither missing snapshots nor missing entries imply zero stake."

The prerequisite check runs first, so a snapshot whose restored feature set has the feature active on an incompatible schedule offset,
or without Alpenglow or the admission ticket, is refused.

## 2. Open, contradictory or two-way-readable places in the text

The ones marked **(!)** change the state hash or whether a snapshot loads.

**(!) 1. Does genesis publish `epoch_stakes(0)`?**
Text: "On the first block of each epoch `E` after activation ... Publish the snapshot ... at `epoch_stakes(E)`" and "Let `A` be the first
epoch boundary at which this feature publishes snapshots. Publish only `epoch_stakes(A)`."
Readings: (a) the genesis bank is the first block of epoch zero, so with the feature active at genesis `A = 0` and `epoch_stakes(0)` is
published at slot zero; (b) genesis is not a block, so the first boundary is the one into epoch 1 and `A = 1`.
Chosen: (a). The text says "There is no snapshot epoch -1, and `epoch_stakes(0)` must not be treated as epoch zero's input" - a sentence
about an account that only exists in reading (a) - and "The first published snapshot describes consensus in `A + 1`", which is right for
`epoch_stakes(0)` describing consensus in epoch 1.
Another validator with (b) has no account at the address of epoch 0 for the whole life of the chain, publishes one epoch later, and has a
different capitalization and a different bank hash from the first block of epoch 1.

**(!) 2. What exactly is published in an entry: only the admitted set, or every vote account?**
Text: "Include exactly the vote accounts selected under [SIMD-0357] at the boundary into `E`, from which VAT is deducted for admission to
consensus in `E + 1`" and "The published vote addresses, identities, and delegated stakes MUST match the inputs selected for the leader
schedule in `E + 1`", against "Each vote account selected at the boundary into `E` appears once. This snapshot can include entries
excluded from the BLS signer index map".
Readings: (a) the entries are the VAT-selected set (accounts with a BLS key, with non-zero stake, with the balance for the ticket), and
"excluded" means excluded from the *signer index*, not from the entries; (b) every vote account with stake is an entry and only the
signer index is filtered.
Chosen: (a). I take the set that the boundary passes to `update_epoch_stakes` for the leader schedule of `E + 1`, because the text
demands that addresses, identities and delegated stakes match it, and a snapshot with more entries could not match.
Another validator with (b) publishes entries for vote accounts without a BLS key, with zero stake or without the ticket balance, and a
different `total_stake` and length - a different state hash.

**(!) 3. What is `A` and which accounts are closed when the feature is on but the chain has no feature account (feature set given
directly)?**
Text: no sentence covers a feature set that says "active" while the feature account has no `activated_at`.
Chosen: `A` is the epoch of the feature account's activation slot; when the account has no slot (only tests set a feature set without
accounts), `A` is the epoch of the boundary being processed, so nothing older is closed and nothing before it is expected on load.
Another validator that panics there would refuse chains mine accepts; one that used `A = 0` would close accounts and expect them on
load.

**(!) 4. "An incompatible active state MUST be rejected explicitly" - which prerequisites, and what does "reject" mean?**
Text: "The cluster's `EpochSchedule` MUST have `leader_schedule_slot_offset` equal to `slots_per_epoch` ... Clients MUST also check this
prerequisite before publication and when restoring a snapshot with the feature active. An incompatible active state MUST be rejected
explicitly." and earlier "Both features [SIMD-0326, SIMD-0357] MUST be active before this proposal activates."
Readings: (a) all three are hard prerequisites: the runtime must refuse (I panic at genesis and at the boundary, and refuse the snapshot);
(b) only the schedule offset is a runtime check and the other two are obligations on the people who schedule the activation; (c) "reject"
means "do not publish anything and carry on".
Chosen: (a). The text says activation MUST occur with all three, and a validator that carried on publishing with a schedule offset that
does not place the snapshot one epoch ahead would publish the wrong consensus inputs ("Do not ... substitute consensus inputs, or skip
required publication").
Another validator with (b) or (c) finishes a chain on which mine panics, and publishes accounts on a schedule whose offset is not the
epoch length; mine refuses that snapshot.

**(!) 5. A published snapshot whose epoch the snapshot's own epoch stakes no longer carries.**
Text: "For a published snapshot epoch `S`, clients MUST rebuild the corresponding cache fields from `epoch_stakes(S)` when loading a
validator snapshot" against "Do not synthesize complete vote accounts with invented values for omitted fields."
This engine keeps epoch stakes for five epochs (`MAX_LEADER_SCHEDULE_STAKES = 5`, `bank.rs:273`), the account window is eight, so for the
oldest three or four retained accounts there is nothing to rebuild.
Chosen: validate those accounts strictly (which needs nothing but the account) and leave the cache alone. Refusing them instead would
refuse every ordinary snapshot of a chain that has been running for more than five epochs with the feature on.
Another validator that requires a cache entry, or refuses the absence, refuses snapshots mine loads.

**(!) 6. When is an account "known to have published", so that a missing account is an error?**
Text: "A missing account is permitted only when publication was not required, such as a pre-activation or skipped epoch, or an epoch
outside retention ... Missing data for an epoch known to have published is an error."
The text gives no way to tell an epoch that had blocks from one that had none, once the account is gone.
Chosen: the snapshot's own epoch stakes are the witness. An entry for `S + 1` exists exactly if a boundary into `S` was processed on this
chain; then publication was required, and a missing account (or a system-owned placeholder at the address) refuses the snapshot. For an
epoch the snapshot carries no input for at all, a missing account is accepted.
Another validator that refuses every missing account in the window refuses snapshots of chains with a skipped epoch; one that accepts
every missing account loads snapshots with a deleted account, which mine refuses.

**(!) 7. The vote state to publish: before or after the boundary's own VAT burn and its other writes?**
Text: "Use vote-account state before sweeping pending delegator rewards or distributing inflation rewards at this boundary and before
processing any transactions in the new epoch." It does not mention the VAT debit, which this engine applies at the same boundary.
Chosen: the vote state as the accounts db has it when the boundary selects the set, i.e. before `begin_partitioned_rewards` and before
the VAT debit. In this engine the VAT debit only changes lamports, and no field of the format is a lamport balance of the vote account
(`delegated_stake` is stake, `accumulated_lamports` is the vote state's counter), so the two readings give the same bytes here; I say so
because a validator that took the snapshot after the debit would agree with me in this engine but not in a fork that also records the
balance.

**8. "Retain eight snapshots" against the formula.**
Text: "Retain eight snapshots: the current epoch and seven previous epochs" and `max(A, E.saturating_sub(7)) <= snapshot_epoch <= E`,
which is eight values when `E >= A + 7`, fewer while the window fills.
Readings: (a) the window is filled over time; (b) eight accounts are expected immediately, by backfilling.
Chosen: (a); the very next sentence says "The window fills over subsequent boundaries" and "No earlier snapshot is backfilled".

**9. What "clear the data" means for a closed account.**
Text: "the runtime MUST clear the data and zero the lamport balance of every expired epoch stakes account".
Readings: (a) zero the bytes in place and keep the length, then store with zero lamports (what this runtime does when it burns an account,
`Bank::burn_and_purge_account`); (b) store a zero-length account with zero lamports.
Chosen: (a). Both are invisible afterwards: the accounts db drops zero-lamport accounts from every load (`accounts_db.rs:2621`,
`.filter(|(account, _)| !account.is_zero_lamport())`) and the lt hash of a zero-lamport account is the identity
(`accounts_db.rs:3035`). The bytes in the storage files differ; the bank, the hash and any snapshot taken afterwards do not.

**10. `epoch_credits` and the reward tuple for vote state formats this engine has.**
Text: "For vote-state formats with `epoch_credits`, use the last entry's cumulative `credits` value, or zero if that history is empty" and
"`last_reward_epoch` and `previous_accumulated_lamports`: ... For formats with `epoch_credits`, copy all three values from its last
entry."
Chosen: exactly that, through `VoteStateView` (`credits()`, `epoch_credits_iter().last()`), for all three vote state versions the view
reads (V1_14_11, V3, V4). A vote state with no credits at all publishes `(u64::MAX, 0, 0)`; `accumulated_lamports` is the same as
`credits`, so it is 0 there. This engine has no accumulated-*lamports* history and no "migration offset" (SIMD-0701 / Alpenglow
migration), so the sentences about preserving them have nothing to act on here.

**11. Commission schedules (the "Commission Schedule Selection" section).**
Text: "For vote-state formats with commission schedules, each commission field MUST contain the rate effective in `E + 1` ... select the
entry with the greatest effective epoch less than or equal to `E + 1`."
This engine has no vote-state format with a schedule: V4 (and the older ones) carry one scalar inflation rate and one scalar block revenue
rate. Chosen: the scalar rates of the boundary vote state, published raw, unclamped (a rate above 10,000 is published as it is, as the
text demands). A future engine with schedules reads the same account layout and must select the `E + 1` entry; the text says the full
schedules stay in vote state.

**12. `location` and SIMD-0674.**
Text: "This proposal does not activate location registration" and "Publish `[0, 0, 0]` when the vote state has no registered location,
including formats without the field."
This engine has no location field in any vote state (no SIMD-0674, no vote account v5). Chosen: `[0, 0, 0]` for every entry always, and
the loader accepts only `[0, 0, 0]` (it compares the whole entry). A validator whose engine has locations publishes them and its accounts
differ - which is expected: the field's meaning is defined by the text and this engine has no value to put there.

**13. `bls_pubkey_compressed` when a vote state has a key that is all zeros.**
Text: "the vote state's 48-byte compressed BLS public key, or 48 zero bytes if it has no BLS key."
Reading: a vote state that stores `Some([0; 48])` (present but not a point of the group) and one that stores `None` publish the same 48
zeros, and both get `u16::MAX`, because an all-zero compressed key does not decode to a point of G1 (SIMD-0326 step 1).
Chosen: that; the format cannot tell them apart, and it does not need to.

**14. Whether the header's `total_stake` is over the entries or over the signer set.**
Text: "`total_stake` is the sum of `delegated_stake` across all entries" and "The header's total includes every admitted entry, so it need
not equal the BLS-eligible total."
Chosen: the sum over all entries. Not ambiguous, but it is the kind of thing two builders get differently, so the loader checks it.

**15. Does a validator outside the consensus set get an entry with `u16::MAX`, or no entry at all?**
Text: "This snapshot can include entries excluded from the BLS signer index map because they share a validator identity or BLS key. Those
entries retain their stake and commission data and use `u16::MAX` for the signer index."
Chosen: they have entries. Included in §2 above (2), but the distinction matters: "excluded" refers to the signer index, not to the
entries.

**16. Ordering of publication and closure inside one boundary.**
Text numbers them 1, 2, 3 ("Publish ... Set its balance ... Close expired accounts").
Chosen: publication first, then closure, in one function. It makes no difference to the result: the epoch being published is always in the
window, and the epochs being closed are always outside it.

**17. Are accounts closed only at boundaries, and is publication only for the epoch entered?**
Text: "At each boundary, the runtime MUST clear the data and zero the lamport balance of every expired epoch stakes account" and "If an
epoch has no blocks, no snapshot is taken for that epoch".
Chosen: yes, both happen only in the bank that crosses a boundary, for the epoch it enters; a bank in the middle of an epoch publishes
nothing and closes nothing. A jump over epochs publishes only the epoch jumped into and closes everything that fell out of the window -
including accounts of epochs that were published and are now below `E - 7`.

**18. What a bank whose feature set was set by hand does (see 3).** Same as (3).

**19. "The runtime MUST clear ... every expired epoch stakes account" - how does it find them?**
The text does not say whether the runtime is expected to look them up by owner or by deriving addresses.
Chosen: derive the address of every epoch in `A .. max(A, E - 7)` and look each up (bounded by the chain's age in epochs, a handful of
microseconds per epoch). The owner check then decides. A validator that indexed by owner would find the same accounts (no other account
can be owned by `EpochStakes111...` except the ones the runtime wrote, since no program has that id).

## 3. What this engine does not have, and what I therefore did not build

* **Vote account v5 and commission schedules (SIMD-0701).** The engine's vote states are V1_14_11, V3 and V4, all with one scalar
  inflation commission and one scalar block-revenue commission, and `VoteStateView` already gives both in basis points with the legacy
  conversions of SIMD-0185. The "Commission Schedule Selection" section is therefore not implemented; §2.11 says what I publish instead.
* **`location` (SIMD-0674).** No vote state in this engine has a location and there is no `UpdateLocation` instruction. Every entry
  publishes `[0, 0, 0]`.
* **Block revenue collector lookup (SIMD-0700).** Not built: publishing collectors is metadata, as the text says; the engine's existing
  lookup is untouched.
* **The Leader Schedule Availability section.** Nothing to build: it is about not retiring schedule RPCs, and this engine has no RPC
  layer. I also did not add anything that would let a client bootstrap a leader schedule from these accounts.
* **A cache entry rebuilt from an account whose consensus epoch the snapshot does not carry.** See §2.5: the account is checked, but no
  `VersionedEpochStakes` is made up for it, because a vote account cannot be reconstructed from the format (votes, authorized voters,
  stake history are not in it) and the text forbids inventing them. The snapshot's own epoch stakes are kept as they are.
* **Retiring snapshot wire fields.** Not done, by the task's instruction and by the text.
* **Genesis and activation tooling.** This repository has no genesis tool besides `Bank::new_from_genesis`; the rejection of an
  incompatible schedule offset lives there (a panic), not in a separate tool.
* **A genesis check of the two feature prerequisites on the *feature account*.** I check the *resulting feature set* at genesis and at
  every boundary and on load. There is no place in this engine where a feature activation is "scheduled", so the check happens where the
  feature is used.

## 4. What I did not test

* The 2,000-entry limit with 2,000 real vote accounts, and the `u16` rank bound (only that `num_entries > 2000` is refused by the
  loader, and that the empty set is published and loaded).
* A full end-to-end replay of recorded blocks through `fang/replay` with the feature active (this box cannot link that program).
* Warped banks (`Bank::warp_from_parent`) beyond the fact that they go through `process_new_epoch`; and bank-fork switching after a fork
  that published.
* A real BPF program trying to write the account: I used the system program and the vote program, which are the two programs that get an
  account it does not own handed to them in the tests. The rule they exercise is the runtime's owner rule, not a rule of this feature.
* An incremental snapshot whose middle has a *damaged* account (only full snapshots were damaged), and a snapshot damaged in a way that
  leaves the accounts db itself inconsistent (for instance a missing account with a zero-lamport deletion, which also breaks the
  capitalization check: I could not produce a refusal that comes from my check alone that way, so the "missing account" cases use a
  system-owned placeholder with the same balance).
* The load of a snapshot of a chain that jumped more than one epoch at a time. That does not work in this engine with the feature off
  either: `Bank::new_from_snapshot` recomputes the slot leader from `epoch_stakes[current epoch]` (`bank.rs:2426`, "epoch stakes should
  contain current epoch"), and a boundary that jumps over epochs only adds the entry for the epoch after the one it enters. The accounts
  of such a chain are right (tested in `tests/epoch_stakes.rs`), and the snapshot test that loads uses a chain with consecutive epochs.
* Rent below the rent-exempt minimum at load: the accounts the tests publish are funded by the runtime or by a transfer, so a published
  account that is not rent-exempt cannot arise here; the loader does not check it either (the text does not ask).

## 5. The tests (`fang/stakes-tests/`, a crate of its own)

`cargo test` in `fang/stakes-tests` runs 28 tests in about 14 seconds; all pass. `src/lib.rs` holds the helpers: a genesis configuration
with chosen vote accounts (stakes, vote balances, commissions, collectors, pending rewards, epoch credits, BLS keys, identities,
activation epochs), a `Chain` of one bank per slot with the leader of each slot taken from the epoch stakes, an incremental and a full
snapshot harness, and parsers of the account layout independent of the runtime's.

`tests/epoch_stakes.rs` (18 tests):

* `genesis_publishes_epoch_zero_and_the_window_fills`: slot zero publishes epoch 0; ten epochs later the window is `E-7 ..= E`, each
  snapshot is well formed, its entries are exactly the inputs of the leader schedule of `E + 1`, the padding is zero, the balances are
  the rent-exempt minimum, and the capitalization is the sum of all balances at every epoch.
* `nothing_changes_while_the_feature_is_inactive`: two chains with the same validators, one without the feature account, one with the
  feature pending. Every slot of epoch 0 writes exactly the same accounts with the same balances, and no epoch stakes account exists in
  either. At the boundary into epoch 1 the pending chain writes the epoch stakes account of epoch 1 and the feature account and nothing
  else; epoch 0 is not backfilled. The chain without the feature goes on to epoch 9 with no epoch stakes account at all.
* `prefunded_addresses_are_preserved_and_only_the_shortfall_is_minted`: epoch 1's address funded with less than the rent, epoch 2's with
  exactly the rent, epoch 3's with more; after publication the balances are `max(funding, rent)` and the books balance.
* `transfers_to_published_expired_and_future_addresses`: transfers into a published account keep the data and raise the balance; a
  closed address funded again stays a system-owned placeholder and is neither burnt nor backfilled by the next boundary; a future address
  funded now is claimed by the publication of its epoch.
* `epochs_without_blocks_and_jumps_over_many_epochs`: a jump from epoch 2 to epoch 9 publishes only epoch 9, leaves epochs 3 to 8
  without accounts, closes epochs 0 and 1 and keeps epoch 2; a second jump to epoch 30 closes 2 and 9.
* `shared_identity_shared_bls_key_and_no_bls_key`: two validators sharing an identity, two sharing a BLS key, one without a BLS key
  (not admitted), one with a key that is not a point of G1 (admitted, `u16::MAX`); the one unique validator has index 0.
* `equal_stakes_order_signer_indices_by_bls_key`: three validators with equal stakes get indices in ascending BLS key order.
* `the_same_epoch_start_on_two_forks`: two banks at the first slot of epoch 1 from the same parent publish identical data and balances
  and hash equally; a bank whose parent is in epoch 1 publishes nothing new.
* `snapshot_fields_come_from_the_boundary_vote_state`: credits, the reward tuple, commissions above 10,000 unclamped, pending rewards,
  custom collectors; and the published tuple equals the last `epoch_credits` entry of the vote state at the boundary.
* `empty_reward_history`, `an_empty_validator_set_publishes_an_empty_snapshot`, `only_the_admitted_vote_accounts_are_in_the_snapshot`
  (a vote account without the ticket balance, without a BLS key and with zero stake are all left out), and
  `a_stake_that_activates_later_appears_when_it_counts` (a stake that warms up appears when its effective stake is not zero and is
  published with what is effective, not with its nominal amount).
* `genesis_with_an_incompatible_schedule_offset_is_refused`, `genesis_without_alpenglow_is_refused`,
  `genesis_without_the_admission_ticket_is_refused`, and `an_incompatible_schedule_offset_with_the_feature_off_is_fine`.
* `two_runs_of_the_same_chain_agree`: the same chain built twice from the same validators has the same hash at every epoch and
  byte-identical snapshots, so no part of the publication depends on the order of a hash map.

`tests/snapshots.rs` (7 tests): a mid-epoch snapshot loads, the accounts are the ones the chain had, the hash is the same, the rebuilt
epoch stakes caches are equal to the originals and the restored bank goes on producing the same hashes and the same snapshots at the
next boundary; a snapshot without the feature loads with no epoch stakes account; a snapshot taken before the boundary loads; an
incremental snapshot on top of a full one carries the boundaries in between; and `damaged_snapshots_are_refused` tries fifteen damages
(bad version, header epoch, header padding, entry padding, tail padding, one byte too long, one byte too short, 2,001 entries, wrong
total, swapped entries, wrong signer index, a well-formed snapshot that disagrees with the snapshot's own epoch stakes in a stake and in
a commission, a system-owned placeholder instead of the account, and the account removed) and asserts each is refused, while a
placeholder at a *future* address is not a reason to refuse.

`tests/transactions.rs` (3 tests): a transfer out of a published account, an assign, an allocate, a create-account at the address and two
vote-program instructions on it are all refused and leave the account exactly as it was; a transfer into a published account, into a
future address and into an expired address succeeds, and a funded address alone never counts as a publication; the owner address is
never created, is not a reserved account key, and the per-epoch addresses are not reserved either (so transactions can fund them).
