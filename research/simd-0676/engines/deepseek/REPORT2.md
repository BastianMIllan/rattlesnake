# Report 2: repair of SIMD-0676 after the second round

Commit `03326ce6c0b50c70310037f49a217b3cd5ac84d0`, on top of `7da11dc` (not amended). All earlier tests still pass; four new ones reproduce the four points.

The two places I got wrong were the same mistake twice over: I took something too weak as evidence.

* For "the epoch published its snapshot" I took only the snapshot's own epoch stakes, which this engine keeps for five epochs only, so
  an epoch of the eight-epoch window could be missing an account and I would not notice (points 1 and 2); and a `Bank::warp_from_parent`
  leaves an epoch stakes entry for the epoch it enters, which has nothing to do with a boundary into the epoch before it, so I demanded
  an account that never existed (point 4).
* For the fields a snapshot's manifest shares with the published account I listed the vote accounts and the total stake, but not the
  identity stakes the manifest carries next to them, and I quietly replaced that value with my own sum (point 3).

---

## Point 1. A published account within retention is missing from the snapshot (epoch 2, once epoch 4, snapshot at epoch 9)

**Reproduced.** With the first version both snapshots loaded and the chain went on.

**Decision: the engine was wrong. It now refuses both snapshots.**

The sentence I rely on, from "Snapshot Loading and Migration":

> A missing account is permitted only when publication was not required, such as a pre-activation or skipped epoch, or an epoch
> outside retention. ... Missing data for an epoch known to have published is an error.

and, from "Activation, Retention, and Closure":

> After processing the boundary into epoch `E`, the retained range is `max(A, E.saturating_sub(7)) <= snapshot_epoch <= E` ... If an
> epoch has no blocks, no snapshot is taken for that epoch, so its account remains absent.

An epoch in the retained range where the chain had blocks *published*, so its absence is an error; the only permitted absences are
epochs before `A`, epochs outside the retained range, and epochs that had no blocks.

**What was wrong.** I decided "this epoch published" from `epoch_stakes` in the snapshot: an entry keyed `S + 1` meant a boundary into
`S`. This engine keeps epoch stakes for `MAX_LEADER_SCHEDULE_STAKES = 5` epochs, so at epoch 9 that table reaches back to epoch 6 only.
Epochs 2 to 5 of the window had neither an account nor an entry to be checked against, and I let them pass as "no input for that
epoch".

**What I changed** (`rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs`):

* new `Bank::epoch_had_blocks(epoch, slot_history)`: whether the chain had a block in `epoch`, from the restored `SlotHistory`
  sysvar, which is part of the snapshot and records every slot of the chain for the last million slots. `Some(true)` if any slot of
  the epoch is `Check::Found`, `Some(false)` if the whole epoch is inside the remembered range and none is set, `None` if the slot
  history no longer reaches the epoch.
* `restore_epoch_stakes_from_accounts` now refuses a missing account whenever publication was required:

  ```text
  published = the snapshot's own epoch stakes were taken at the boundary into S
           or the slot history shows a block in S
  ```

  and only an epoch for which neither holds is allowed to be absent.
* The slot history is only read where an account is missing, so a sound snapshot pays nothing for this.

**Result of the tests.** `tests/round2.rs::a_missing_account_of_an_epoch_that_published_is_refused`: the chain as it is loads, and
removing the account of epoch 2, of epoch 4, of epoch 5 (no manifest entry any more) or of epoch 9 (the current one) makes the load
fail with "epoch N published its snapshot but the restored state has no epoch stakes account for it". Before the repair the same test
failed with "a snapshot without the account of epoch 2 must be refused".

## Point 2. Money in a system-owned account at the address of epoch 3 instead of the published account

**Reproduced.** With the first version the snapshot loaded.

**Decision: the engine was wrong. It now refuses the snapshot.**

The sentences I rely on: "Missing data for an epoch known to have published is an error" (above), and, from "Activation, Retention, and
Closure":

> System-owned placeholders are left unchanged. ... Such placeholders do not count as published snapshots and are never backfilled
> outside the retained range.

A placeholder at the address of a retained epoch that published means the published snapshot is not in the restored state: the epoch is
known to have published and its data is missing. The placeholder itself is still left alone - it is only *refused as a snapshot*, which
is the same thing the loader already did for a published epoch whose account was deleted.

**What I changed.** Nothing beyond point 1: the same `published` rule now covers a placeholder, because
`published_epoch_stakes_account` already takes an account only if it has lamports *and* is owned by the epoch stakes owner, so a
system-owned account at the address counts as missing and the epoch is required.

**Result of the tests.** `tests/round2.rs::a_placeholder_where_an_epoch_published_is_refused`: a system-owned account with the same
balance at the address of epoch 3, and at the address of epoch 9, both refuse the snapshot with "epoch N published its snapshot ..."
(the capitalization check passes, so the refusal really comes from this rule). Before the repair the test failed with "the snapshot
loaded".

## Point 3. The manifest gives another stake for a validator identity than the published account (snapshot at epoch 9 and 10)

**Reproduced.** With the first version the snapshot loaded and the restored bank carried the *right* identity stake again.

**Decision: the engine was wrong. It now refuses such a snapshot.**

The sentence I rely on, from "Snapshot Loading and Migration":

> A malformed published account or a disagreement with manifest fields representing the same historical inputs **MUST** fail snapshot
> loading. Do not silently substitute manifest or current vote-account data.

and, in the same section: "Restore stake and identity mappings ... using their definitions above."

The identity mapping - which vote accounts belong to which validator identity and what stake that identity has - is a historical input
that the published account carries too (it is the `node_pubkey` and `delegated_stake` of its entries, summed per identity). A manifest
that says something else about it is a disagreement, not something to correct.

**What was wrong.** `VersionedEpochStakes::rebuilt_from_epoch_stakes_account` destructured the manifest's `node_id_to_vote_accounts`
into `_` and put its own recomputation there. A manifest whose identity stake was off by one lamport loaded, and the loaded bank held
the recomputed value - exactly the "silent substitution" the text forbids.

**What I changed** (`rattlesnake/patch/solana-runtime/src/epoch_stakes.rs`):

* the rebuild no longer ignores `node_id_to_vote_accounts`: it recomputes the mapping from the account's entries (its identities and
  delegated stakes, with the vote accounts of the manifest whose fields were already compared one by one) and refuses the snapshot
  when the two disagree about the identities, the stake of an identity, or the vote accounts of an identity;
* the comparison of the vote-account lists of an identity is order-insensitive (`same_identity_stakes`), because that list is in hash
  map iteration order in a manifest and its order means nothing; the rebuilt list is sorted so the restored cache is deterministic;
* `epoch_authorized_voters`, the neighbouring field, is no longer recomputed: the account says nothing about authorized voters ("they
  must also retain any other inputs absent from this format ... such as legacy authorized-voter state"), so the snapshot's own value is
  kept as it is instead of being quietly replaced by mine.

**Result of the tests.** `tests/round2.rs::a_manifest_that_disagrees_about_an_identity_is_refused`: for a snapshot at epoch 9 and at
epoch 10, with the identity stake of the manifest of the current consensus epoch and of an older one moved by one lamport each, the
load fails. Before the repair the same test failed with "a snapshot of epoch 9 whose manifest of epoch 10 names another stake of an
identity must be refused".

## Point 4. A chain warped over epochs without blocks is refused: "epoch 5 has published"

**Reproduced.** With the first version the snapshot of a chain set forward by `Bank::warp_from_parent` from epoch 2 to the first slot
of epoch 6 was refused, and loaded with the feature off.

**Decision: the engine was wrong. It now loads.**

The sentences I rely on:

> If an epoch has no blocks, no snapshot is taken for that epoch, so its account remains absent.

> A missing account is permitted only when publication was not required, such as a pre-activation or skipped epoch ...

Epochs 3 to 5 had no blocks, so no snapshot was ever taken for them and there is nothing to be missing.

**What was wrong.** `Bank::warp_from_parent` calls `update_epoch_stakes(epoch_of_slot, None)` after building the bank
(`bank.rs:2075`), which inserts an epoch stakes entry under the key of the epoch the warp enters (epoch 6) as well as the one the
boundary inserted under key 7. My rule read every entry keyed `S + 1` as proof that a boundary into `S` happened, so the warp's
entry for epoch 6 was read as "epoch 5 published its snapshot".

**What I changed** (`bank/on_chain_epoch_stakes.rs`): an epoch stakes entry counts as the epoch stakes of the boundary into `S` only
if the `EpochStakes` inside it names `S` - `stakes.stakes().epoch() == S`. Every boundary entry names the epoch it was taken at
(`Stakes::new(prefiltered, self.epoch())`), while the entry a warp adds under the key of the epoch it enters names that epoch
itself, so it no longer speaks for the epoch before it. I added `EpochStakes::epoch()` (crate-internal) for this.

**Result of the tests.** `tests/round2.rs::a_warp_over_epochs_without_blocks_loads`: a chain with blocks up to epoch 2, warped to the
first slot of epoch 6, six blocks further, has snapshots for epochs 2 and 6 and none for 3 to 5; the snapshot loads, the restored
bank has the same hash and the same accounts, and with the feature off the same chain still loads. Before the repair the test failed
when loading that snapshot.

---

## Neighbouring places I looked at again

* **Every other use of the manifest witness.** The manifest witness is now weaker (only entries whose `EpochStakes` names the epoch),
  so I checked the places where it was the only evidence: for epochs older than both the manifest's five entries and the slot
  history's million slots a missing account is still accepted as "not known to have published". On a cluster with 432,000 slots to
  an epoch the slot history reaches back about two epochs and the manifest five, so epochs about 5 to 8 old remain unverifiable from
  a snapshot; that is a limit of what the state holds and I did not invent a rule for it. In the test schedules (32 slots to an
  epoch) the whole window is inside the slot history.
* **The same "published" question for publication and closure** does not arise: publication and closure only look at the accounts
  themselves, never at the manifest.
* **Other manifest fields that the account also carries.** I went through `VersionedEpochStakes::Current` again: `total_stake`, the
  vote-account set, the stake of each vote account, `EpochStakes.epoch` and every field of the accounts that the entry format holds
  are compared (that was already so); `node_id_to_vote_accounts` is compared now; `epoch_authorized_voters`, `stake_history`, the
  votes, the full epoch-credits history and the vote accounts' own account data are not defined by the published account and are kept
  from the snapshot as they are (the last one no longer overwritten by a recomputation).
* **`VoteAccounts::staked_nodes`**: the rebuilt entry builds its `VoteAccounts` from the account's stakes, so the stale-cache question
  cannot arise there; nothing else reuses the manifest's `VoteAccounts` object.
* **Feature off.** Every line I added is behind `on_chain_epoch_stakes_active()`; with the feature off the loader returns before it
  reads the slot history or the epoch stakes, as before.

## Tests

`cargo test` in `fang/stakes-tests`: **32 tests, all pass** (18 + 4 new + 7 + 3).

* New file `tests/round2.rs` with one test per point, listed above.
* No earlier assertion had to be changed because it asserted something now thought wrong. One helper was made order-insensitive:
  `tests/snapshots.rs::epoch_stakes_summary` now sorts the vote-account list of an identity before comparing it, because the rebuilt
  cache is sorted and the manifest's list is in hash map order; the values compared are the same.
* `cargo check --locked -j 6 --features "$(cat /work/features.txt)"` in `fang/replay` still passes.

## The commit

Commit `03326ce6c0b50c70310037f49a217b3cd5ac84d0`, on top of `7da11dc`, not amended:

```text
rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs  epoch_had_blocks, published by slot history or boundary entry
rattlesnake/patch/solana-runtime/src/epoch_stakes.rs                identity stakes compared, authorized voters kept, EpochStakes::epoch
stakes-tests/tests/round2.rs                                        the four cases
stakes-tests/tests/snapshots.rs                                     order-insensitive summary of an identity's vote accounts
REPORT2.md is at /work, outside the repository, as REPORT.md was
```

---

# Round 3. Epochs as long as on mainnet

**Reproduced, and the claim of round 2 was wrong.** With 432,000 slots to an epoch a snapshot at epoch 9 loaded although the account
of epoch 2, 3 or 4 was missing (and refused when the account of epoch 5 to 9 was missing), exactly as reported. I checked out
`03326ce`'s `bank/on_chain_epoch_stakes.rs` and ran the new long-epoch tests against it: `mainnet_epochs_a_missing_account_of_epoch_2_3_or_4_is_refused`
and `mainnet_epochs_a_placeholder_is_refused` failed, the other three passed.

**What I had missed.** Round 2 said that for the older epochs of the window "the snapshot holds nothing that could show it". That was
wrong: I had only looked at the slot history. A restored bank holds a second sysvar that records which epochs the chain went through.

* The **stake history** (`StakeHistory`) has one entry per epoch when a later epoch begins: `Stakes::calculate_activated_stake` calls
  `stake_history.add(self.epoch, entry)` at the boundary out of an epoch, and `Bank::update_stake_history` writes it to the sysvar.
  An epoch in which the chain had blocks therefore has an entry as soon as the chain has left it, and an epoch without blocks never
  has one - also after a jump or a warp, where the entry names the epoch of the parent bank, not the epochs skipped in between. It
  keeps the newest 512 epochs (`MAX_ENTRIES`), far more than the eight-epoch window, and it does not depend on the length of an
  epoch at all. (I read it by walking the entries: `StakeHistory::get` computes an index from the newest epoch and is wrong for a
  history with gaps, which is what a warp leaves.)
* The **slot history** stays as it was: the last million slots, which is what also covers the epoch the bank is in, where no stake
  history entry exists yet.

**Decision: the engine was wrong. It now refuses those snapshots too, for every epoch length.**

The sentences I rely on are the ones of round 2: "A missing account is permitted only when publication was not required, such as a
pre-activation or skipped epoch, or an epoch outside retention ... Missing data for an epoch known to have published is an error."

**What I changed** (`rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs`):

* `epoch_had_blocks` takes both witnesses: `true` when the stake history has an entry for the epoch, otherwise `true` when the slot
  history has a slot of the epoch, otherwise `false`. Only the epoch the bank itself is in has no stake history entry yet, and for
  that one the slot history always reaches.
* `epoch_block_witnesses()` reads the two sysvars of the restored state; they are read only where an account is missing, so a sound
  snapshot pays nothing for this.
* Everything else is as it was: an epoch that neither witness reaches is still not known to have published, and an epoch with no
  blocks stays accepted.

**Result of the tests.** New `stakes-tests/tests/round3.rs`, five tests, all passing in about ten seconds:

* `mainnet_epochs_the_snapshot_of_the_report_loads`: the chain of the report (epochs 0 to 8 with three blocks each, 310 blocks in
  epoch 9, feature on since genesis, `EpochSchedule::custom(432_000, 432_000, false)`) loads; the window at epoch 9 is 2..=9 with
  epochs 0 and 1 closed.
* `mainnet_epochs_a_missing_account_of_epoch_2_3_or_4_is_refused`: each of epochs 2, 3 and 4 removed in turn, refused with "epoch N
  published its snapshot".
* `mainnet_epochs_a_missing_account_of_epoch_5_to_9_is_refused`: epochs 5, 7 and 9, refused as before.
* `mainnet_epochs_a_placeholder_is_refused`: a system-owned account with the same balance at the address of epoch 2 and of epoch 4,
  refused.
* `mainnet_epochs_an_epoch_without_blocks_is_accepted`: blocks in epochs 0 to 2, set forward by `Bank::warp_from_parent` to the first
  slot of epoch 4 (epoch 3 has no blocks), 310 blocks there; the snapshot loads, epoch 3 has no snapshot and is not asked for, and
  taking epoch 2 away is refused although neither the slot history (which starts in epoch 3 by then) nor the snapshot's own epoch
  stakes (which reach epoch 3) can see it any more - the stake history does.

Two practical notes on the test, not on the feature: it uses `ticks_per_slot = 1` because a bank of epoch 9 has three and a half
million ticks to fill before it can be snapshotted, and every case builds its own chain because the accounts db of one chain cannot
hold two versions of the same slot (the snapshot's status-cache check also wants the newest 300 roots inside the slot history, which
is why the chain has 310 blocks in its last epoch).

**What is left unproven.** Only the epoch the bank itself is in has no stake history entry yet, because no later epoch has begun; the
slot history always reaches that one (it holds the bank's own slot), and normally the snapshot's own epoch stakes name it as well. Every
other epoch of the eight-epoch window is inside the stake history's 512 entries whatever the length of an epoch, so with the feature on
a missing account of any epoch of the window is now refused unless the chain really had no blocks in it.

## Commit of round 3

`0f198d360135ebe52045c0f2eb1ca66d5249c18c`, on top of `03326ce`, not amended:
`rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs` (the stake history as a second witness), `stakes-tests/tests/round3.rs`
(new), `stakes-tests/Cargo.toml` and `Cargo.lock` (the leader schedule crate for the test). All 37 tests of `fang/stakes-tests` pass.

---

# Round 4. An account of the owner at the address of an epoch the runtime never published

**Reproduced.** With `0f198d3`: an account of the epoch stakes owner at the address of an epoch after the activation that had no
blocks was closed once the epoch fell below the retained range (a), but an account at the address of an epoch before the activation
was never closed, neither in a chain nor after loading a snapshot that holds one (b). I checked out `0f198d3`'s
`bank/on_chain_epoch_stakes.rs` and ran the new tests against it: `an_account_before_the_activation_is_closed` and
`an_account_before_the_activation_is_closed_after_a_snapshot_is_loaded` failed, the test for (a) passed.

**One reading gives both.** The sentences of "Activation, Retention, and Closure":

> After processing the boundary into epoch `E`, the retained range is `max(A, E.saturating_sub(7)) <= snapshot_epoch <= E`.

> At each boundary, the runtime **MUST** clear the data and zero the lamport balance of every expired epoch stakes account, reducing
> capitalization by its full balance. The burn includes lamports transferred to the account by users. Closure **MUST** affect only
> accounts owned by the epoch stakes owner address.

together with "System-owned placeholders are left unchanged ... The owner check therefore remains necessary".

This reading defines "expired" only by the epoch being below `max(A, E.saturating_sub(7))`, and defines an epoch stakes account only
by its address (a per-epoch address) and its owner (the epoch stakes owner address) - the second sentence would be pointless if
closure were decided by anything else, and the text nowhere says that only accounts the runtime itself published are closed. Under
it both (a) and (b) are expired at the boundary that puts them below the range, and both must be cleared, while a system-owned
placeholder at those same addresses stays: the owner check decides, not the history of the runtime.

The other reading - that an "epoch stakes account" means only an account this runtime published - is not consistent with (a) either
(no snapshot is taken for an epoch without blocks, so an account there was never published by the runtime) and would leave (b) for
ever; and it would make the owner check unnecessary, which the text says is the thing that decides.

**What I changed** (`rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs`, in
`close_expired_epoch_stakes_accounts`): the scan now starts at epoch zero instead of at the activation epoch and still ends at
`max(A, E.saturating_sub(7))`, so at every boundary every account of the owner at a per-epoch address below the retained range is
cleared, whether the epoch is before the activation, after the activation without blocks, or an epoch that published long ago. The
owner check is unchanged, so system-owned placeholders are still left alone, and nothing above the range is touched. The scan is
independent of the length of an epoch; its cost is one derived address and one account lookup per epoch below the range, once per
boundary.

The rest of the engine needed no change: the loader's window still starts at `A` (the retained range of the text), it does not
refuse a snapshot that carries such an account, and the boundary after the load clears it like any other expired account.

**Result of the tests.** New `stakes-tests/tests/round4.rs`, three tests, all passing in about one second:

* `an_account_after_the_activation_in_an_epoch_without_blocks_is_closed`: the genesis file holds an account of the owner at the
  address of epoch 3, the feature is pending at genesis (so `A = 1`), the chain jumps to epoch 5 (epochs 2, 3, 4 have no blocks)
  and then to epoch 12. The account is still there at epoch 5, where the range is `1..=5`, and is cleared at epoch 12, where the
  range is `5..=12`; the account of epoch 5 is kept, and the books balance.
* `an_account_before_the_activation_is_closed`: the account is at the address of epoch 0 with `A = 1`. It is cleared at the first
  boundary, and the capitalization of the chain is afterwards exactly that of the same chain without the account - the whole balance
  is burnt - and stays so for the next epochs.
* `an_account_before_the_activation_is_closed_after_a_snapshot_is_loaded`: a snapshot of a chain in epoch 3 that holds an account of
  the owner at epoch 0 loads (the loader does not refuse it), the restored bank still has it, and the boundary into epoch 4 clears
  it; afterwards the chain has exactly the capitalization and the bank hash of the same chain whose snapshot did not hold the
  account.

All 40 tests of `fang/stakes-tests` pass (18 + 4 + 5 + 3 new + 7 + 3), and `cargo check --locked` in `fang/replay` passes.

## Commit of round 4

`ef127be79593bae5fb33c0f32896987b713b567a`, on top of `0f198d3`, not amended: `rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs`
(the scan of expired accounts starts at epoch zero), `stakes-tests/tests/round4.rs` (new).

---

# Round 5. A snapshot whose manifest lost an entry that a published account covers

**Reproduced.** With `ef127be` (checked out and run against the new tests): a snapshot of epoch 9 whose manifest lost the entry for
consensus epoch 6 loads and leaves the bank with epoch stakes for 7 to 10 only; the same for the entries of 7, 8, 10, and removing
the entry of epoch 9 makes `Bank::new_from_snapshot` panic before anything could look at it ("epoch stakes should contain current
epoch"). The test for the entry no account can cover (`an_entry_no_published_account_can_have_may_be_absent`) passed already.

**Decision: the engine was wrong.** "Snapshot Loading and Migration":

> For a published snapshot epoch `S`, clients **MUST** rebuild the corresponding cache fields from `epoch_stakes(S)` when loading a
> validator snapshot. Its consensus epoch is `S + 1`.

Epoch 5 is a published snapshot epoch and its account is in the snapshot and intact, so the cache fields for consensus epoch 6 have
to be rebuilt from it whether or not the snapshot's own epoch stakes still carry an entry for epoch 6. "Leader Schedule Availability"
says the same from the other side: "Bootstrap from published accounts, exact retained legacy epoch-stakes entries, or schedules
derived from those entries", and "Missing inputs must not be replaced with live vote state, another epoch's stakes, or an empty
set" - which is what dropping the entry silently did.

That reading also settles what to do with the entries the manifest no longer reaches at all: the window of epoch 9 is 2..=9, so the
accounts of epochs 2, 3 and 4 serve epochs 3, 4 and 5, which the manifest had already pruned. After loading, the memory holds the
epoch stakes of every consensus epoch of the window, 3 to 10, rebuilt from the accounts.

**What the account can and cannot supply.** "Reconstruction MUST preserve the selected VAT membership ... Restore stake and identity
mappings, commissions, BLS keys and indices, pending delegator rewards, collectors, location, and the latest reward tuple" - all of
that is in the account. A vote account's votes, root, authorized voters and earlier reward history are not, and the text says "Do
not synthesize complete vote accounts with invented values for omitted fields", so the vote accounts of an entry rebuilt from the
account alone carry every published field (identity, collectors, commissions, pending delegator rewards, BLS key, and the latest
reward tuple as their only epoch-credits entry) and are otherwise an account that never voted. Nothing in this engine reads the
other fields of an epoch stakes entry: the leader schedule reads the stake and the identity, the reward calculation the commissions
and the latest tuple, and `epoch_authorized_voters` is not read anywhere at all (checked: no use outside `epoch_stakes.rs`), so no
consumer of a rebuilt epoch is left short. Where the snapshot still carries its own epoch stakes, they are still checked against the
account and the cache is rebuilt from the account with them, as before.

**What I changed.**

* `rattlesnake/patch/solana-runtime/src/epoch_stakes.rs`: `VersionedEpochStakes::rebuilt_from_epoch_stakes_account_alone` builds
  the entry of the consensus epoch `S + 1` from the account of epoch `S` alone - vote accounts from the entries
  (`vote_account_of_snapshot_entry`), the stake and identity mappings from the entries (straight from `node_pubkey` and
  `delegated_stake`, because `parse_epoch_vote_accounts` only counts a vote account whose authorized voter for the epoch it knows,
  which the format does not carry), the total stake, and the canonical BLS signer index map.
* `rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs`: the restore is now the free function
  `restore_published_epoch_stakes(load_account, epoch_schedule, slot, epoch_stakes, consensus_epochs)`, reading everything through
  a `load_account` closure, so that it can run on a state that has no bank yet. It rebuilds from the account alone when the manifest
  has no entry, from the account with the manifest entry when it has one, keeps refusing a missing account of an epoch that
  published, and now also refuses, with an error instead of a panic, a snapshot that has neither epoch stakes nor a published
  account for the epoch the bank is in or the one its leader schedule comes from. The feature and its prerequisites are read from
  the feature accounts of the restored state (`feature_active_at`), the same rule `compute_active_feature_set` uses.
* `rattlesnake/patch/solana-runtime/src/serde_snapshot.rs`: the restore runs in `reconstruct_bank_from_fields` *before*
  `Bank::new_from_snapshot`, because the bank's slot leader is computed from the epoch stakes of the epoch the snapshot is in, which
  is exactly the entry a manifest may have lost. The call after the bank was built is gone with `Bank::restore_epoch_stakes_from_accounts`.
* `rattlesnake/patch/solana-runtime/src/bank.rs`: `remove_epoch_stakes_for_test`, a test-only helper next to
  `set_epoch_stakes_for_test`, under `dev-context-only-utils` like it.

**Result of the tests.** New `stakes-tests/tests/round5.rs`, five tests, all passing in about five seconds:

* `a_missing_manifest_entry_is_rebuilt_from_the_published_account`: the chain of the report (below the activation, entry of epoch 6
  removed). The snapshot loads, the memory holds 3..=10, and for every one of them the entry says exactly what the published
  account says: total stake, the stake, identity, commissions, pending delegator rewards, BLS key and credits of every vote
  account, the canonical signer indices, the identity mapping; and the leader schedule of epoch 6 is the one the chain had before
  the entry was lost.
* `other_missing_manifest_entries_are_rebuilt_too`: entries 7, 8, 9 and 10 removed in turn, each rebuilt from the account of the
  epoch before it; for 10 the leader schedule of epoch 10 is the one the chain had.
* `an_entry_no_published_account_can_have_may_be_absent`: a snapshot right after the activation (`A = 1`, epoch 2) whose manifest
  lost the entries of epochs 0 and 1, which lie before the activation and are served by no account. The snapshot loads, those two
  are absent, and 2 and 3 are rebuilt from the accounts of epochs 1 and 2.
* `a_snapshot_in_the_activation_epoch`: a snapshot in epoch 1 itself. The entry for the epoch the bank is in cannot be rebuilt from
  anything (epoch 0 is before the activation) and the snapshot is refused with an error; the entry of the genesis stakes for epoch
  zero, which no snapshot epoch serves, may be gone and the snapshot loads with 1 and 2 intact.
* `mainnet_epochs_a_missing_manifest_entry_is_rebuilt`: the same as the first test with 432,000 slots to an epoch, 310 blocks in
  epoch 9: entry 6 removed, it is rebuilt from the account of epoch 5, the schedule of epoch 6 is there, and the memory holds
  3..=10.

An intact snapshot loads as before (the 40 earlier tests pass unchanged), and it too now holds the epoch stakes of all eight
epochs of the window instead of only the five the manifest carries - the same rule, applied to the epochs the manifest had already
pruned. All 45 tests of `fang/stakes-tests` pass, and `cargo check --locked` in `fang/replay` passes.

## Commit of round 5

`840663875676873b86f74a16e85d63f1477ffd96`, on top of `ef127be`, not amended: `epoch_stakes.rs` (the entry from the account alone),
`bank/on_chain_epoch_stakes.rs` (the restore as a function of the restored state), `serde_snapshot.rs` (the restore before the bank
is built), `bank.rs` (`remove_epoch_stakes_for_test`), `stakes-tests/tests/round5.rs` (new).

---

# Round 6. A snapshot of a chain that was loaded from a snapshot

**Reproduced.** With `8406638`, on a chain below the activation: snapshot at epoch 10, load it (fine), make one more block,
snapshot again, load: refused with

```text
epoch stakes account of epoch 3 is refused: the identity stakes of the manifest of epoch 4 disagree with the on-chain snapshot of
epoch 3: manifest {E3SJ...: NodeVoteAccounts { vote_accounts: [Act2...], total_stake: 99997717120 }, dPEb...: NodeVoteAccounts
{ vote_accounts: [4n51...], total_stake: 299997717120 }}, account {}
```

**The cause.** Round 5's entries built from an account alone take their identity mapping straight from the entries (that is what the
account publishes). Loading them again went through the *manifest* path, which recomputed the identity mapping with
`parse_epoch_vote_accounts` - and that helper counts a vote account only when it knows its authorized voter for the epoch. Round 5's
vote accounts are built from an account, and the format has no authorized voters, so the recomputation came out empty and disagreed
with a manifest that was right. Two halves of the engine disagreed about where the identity mapping comes from, and a validator that
restarted wrote snapshots that only it could read.

**Decision: the engine was wrong; the identity mapping comes from what the account publishes in both paths.** Text: "Restore stake
and identity mappings ... using their definitions above"; the identity of a vote account and its delegated stake are published, its
authorized voters are not.

**What I changed** (`rattlesnake/patch/solana-runtime/src/epoch_stakes.rs`): one helper `totals_and_identities_of_entries` computes
the total stake and the identity mapping from the entries of the account, and both the manifest path
(`rebuilt_from_epoch_stakes_account`) and the account-only path (`rebuilt_from_epoch_stakes_account_alone`) use it. The manifest's
own identity mapping is still compared against it and still refuses a manifest that disagrees (round 2's test still passes), but it
is no longer compared against a value that cannot exist for an account-only entry. Loading is now idempotent: load, snapshot, load,
snapshot, load.

**What may go into memory, and from there into the next manifest, for an epoch of which only the account is left** - the question the
sentence "Do not synthesize complete vote accounts with invented values for omitted fields" asks. My answer, from the text:

* The account publishes, and memory may hold: the membership (the vote accounts of the selected set), the stake and identity
  mappings, the commissions, the BLS key and signer index, the pending delegator rewards, the collectors, the location and the latest
  reward tuple - the very list "Snapshot Loading and Migration" says reconstruction must restore.
* It publishes nothing else. The vote accounts that this engine's epoch stakes cache needs (`VoteAccounts` holds `VoteAccount`s, and
  they must be real enough to have a `VoteStateView`) are built with those published fields and are otherwise an account that never
  voted and never authorized anybody: no invented authorized voter, no invented votes, no invented entries of the reward history -
  the history holds the one published tuple and nothing more, which is the honest statement "this is the latest tuple and the rest
  is not known".
* Two values have to be filled in for the type to exist and are named here so nobody is surprised: the withdrawer of such a vote
  account is the default key and its balance is the rent-exempt minimum of a vote account. Neither is read from an epoch stakes
  entry anywhere in this engine.
* Nothing this engine reads from an epoch stakes entry is among the omitted fields: the leader schedule reads the stake and the
  identity, the Alpenglow reward state the stake and the total, the partitioned rewards the commission, certificates the BLS key,
  the stake and the identity; `epoch_authorized_voters` is not read anywhere. So no consumer is handed an invented value.
* The inputs the text says a client must *retain* rather than rebuild - the full reward history that Tower and the migration epoch
  need, legacy authorized-voter state - stay in the snapshot's own epoch stakes wherever they exist, are carried over untouched when
  a manifest entry is there, and where they are missing and the bank cannot run without the entry at all (its own epoch, the epoch
  its leader schedule comes from) with no account either, the snapshot is refused rather than filled in.
* The next manifest a restarted validator writes carries these entries as they are, which is what makes "two validators with the
  same chain must be able to load each other's snapshots" true; a validator that never restarted accepts them and ends up with the
  same memory.

**Neighbours checked, and what the tests show.** New `stakes-tests/tests/round6.rs`, four tests; all 49 tests of `fang/stakes-tests`
pass, including every snapshot test of the earlier rounds, and `cargo check --locked` in `fang/replay` passes.

* `a_snapshot_of_a_restored_chain_loads_again`: the case of the report - snapshot at epoch 10, load, one more block, snapshot, load.
  The second snapshot loads, with the same slot, hash and epoch stakes (4..=11).
* `a_snapshot_loads_again_and_again`: loaded, one more block, saved and loaded three times over; every time the same accounts, the
  same bank hash, the same epoch stakes for 4..=11, and each round holds exactly what the round before held; the epochs 4 to 6 say
  what the published accounts say at every round.
* `snapshots_are_interchangeable_between_a_restarted_and_a_fresh_validator`: a chain that never restarted and one that loaded its
  snapshot make the same block and each loads the other's snapshot; both end with the same epoch stakes for 4..=11 (the same hash
  too, now that the tests fill ticks with fixed hashes instead of random ones), the entries of 7..=11 are the ones the never
  restarted chain had all along, and the entries of 4..=6 say what the published accounts say.
* `an_incremental_snapshot_of_a_restored_chain_loads`: a full snapshot of a loaded chain at epoch 9 and an incremental one over the
  boundary into epoch 10, loaded together; the accounts and the epoch stakes are the loaded chain's.

Two things in the test harness, not in the engine, that the round needed: the directory the loaded bank reads its accounts from was
deleted when `snapshot_and_load` returned (so a loaded bank could not be used to build a block), and
`Bank::fill_bank_with_ticks_for_tests` fills ticks with fresh random hashes, so two banks of the same state got different bank
hashes; the tests now keep the directory and fill ticks with fixed hashes (`fill_ticks_deterministically`).

## Commit of round 6

`26e37f1cb17c6820f40c22bbd519a52ed8875bcf`, on top of `8406638`, not amended: `epoch_stakes.rs` (the identity mapping from the entries in both
paths), `stakes-tests/tests/round6.rs` (new), `stakes-tests/src/lib.rs` (the two harness fixes).

---

# Round 7. An account at the address of an epoch without blocks

**Reproduced.** With `26e37f1`: a chain with no blocks in epoch 4 that goes on in epoch 5 (set forward by a warp), a snapshot taken
in epoch 9 while epoch 4 is still in the retained range, and an account of the epoch stakes owner with enough lamports and a
well-formed body put at the address of epoch 4: the snapshot loads, and after loading the bank's memory holds epoch stakes for
consensus epoch 5 that the chain never selected and that the manifest of the snapshot does not carry. The same with the two epochs
3 and 4 without blocks and the account at the address of epoch 3, which produced stakes for consensus epoch 4. I checked out
`26e37f1`'s file and ran the new tests against it: the three tests for the missing-block cases failed, the round-5 test passed.

**Decision: the engine was wrong. An account at the address of an epoch without blocks is not a published snapshot and no stakes
may be made from it.**

The sentences I rely on:

> On the first block of each epoch `E` after activation, before processing any transactions, the runtime **MUST**: 1. Publish the
> snapshot ... at `epoch_stakes(E)`.

> If an epoch has no blocks, no snapshot is taken for that epoch, so its account remains absent.

> A funded PDA alone does not prove publication. (and: "Neither owner nor non-zero balance proves publication" - the shape of the
> account, owner, version, header epoch and length authenticated a snapshot only in the sense of what it must look like)

> For a published snapshot epoch `S`, clients **MUST** rebuild the corresponding cache fields from `epoch_stakes(S)`.

> Missing inputs must not be replaced with live vote state, another epoch's stakes, or an empty set. (Leader Schedule Availability)

Epoch 4 is not a published snapshot epoch: the chain had no blocks in it and no snapshot was ever taken for it. My loader took any
account of the owner at a per-epoch address of the window as a published snapshot, which is exactly what "a funded PDA alone does
not prove publication" warns against: memory then held stakes for consensus epoch 5 that no chain had selected, the next manifest
carried them, and a validator that had loaded the tampered snapshot would compute the leader schedule of epoch 5 - and reward the
stake - from a set the chain never chose, and would keep doing so for the epochs after that as long as no manifest entry
overwrote it. Where the snapshot's own epoch stakes carry an epoch, they still say that the chain published it (the `EpochStakes`
inside them names the boundary it was taken at); where they do not, the restored stake history and slot history say whether the
chain had a block in the epoch - the same two witnesses round 3 introduced for the other direction.

**What I changed** (`rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs`,
`restore_published_epoch_stakes`): when the snapshot's own epoch stakes carry no entry for the consensus epoch `S + 1`, the
account of epoch `S` is taken as a published snapshot only if the chain had a block in `S`; otherwise it is left as it is and
gives no stakes. The account is not validated either, because it is not a published account: the checks the text asks for
(address, owner, version, header epoch, length) authenticate a snapshot of an epoch that published. The account itself stays
untouched in the restored state, owned by the epoch stakes owner, and the closure of round 4 burns it when its epoch falls below
the retained range, like any other account of the owner. Everything else is as it was: where the manifest carries the entry the
account is still checked against it and the cache is rebuilt; where the manifest lost the entry of an epoch in which the chain did
have blocks, the account still rebuilds it (round 5); loading again and again still works (round 6).

**Neighbours, and what the tests show.** New `stakes-tests/tests/round7.rs`, four tests; all 53 tests of `fang/stakes-tests` pass
and `cargo check --locked` in `fang/replay` passes.

* `an_account_at_an_epoch_without_blocks_gives_no_stakes`: the case of the report - epoch 4 without blocks, a well-formed account
  at its address, snapshot in epoch 9. The snapshot loads, the bank has no stakes for consensus epoch 5, and the account is still
  there, owned by the owner.
* `accounts_at_two_epochs_without_blocks_give_no_stakes`: epochs 3 and 4 without blocks, an account at the address of each of
  them; the loaded bank holds no entry for 4 and no entry for 5, but does hold 3 (epoch 2 published and its account is there) and
  6 to 10 (the chain's own). The snapshot of the loaded chain carries none of them either and loads in turn, and the two accounts
  are still there.
* `mainnet_epochs_an_account_without_blocks_gives_no_stakes`: the same with 432,000 slots to an epoch, epoch 3 without blocks, a
  well-formed account at its address, 310 blocks in epoch 9; the loaded bank has no stakes for consensus epoch 4 and keeps 5, 6
  and 7.
* `an_entry_lost_for_an_epoch_that_published_is_still_rebuilt`: round 5 stands - with epoch 4 without blocks, an entry for
  consensus epoch 6 (published in epoch 5) removed from the manifest is rebuilt from the account of epoch 5, while epoch 4 gives
  nothing.

What gets into the next manifest of a tampered snapshot: nothing of the stray account, since no entry is made in memory - the
manifest of the loaded chain is the chain's own stakes plus the entries rebuilt from published epochs, as the second test checks.

## Commit of round 7

`433d0bcb6bcbf2111d82ea61b720c9d49eb4dbf0`, on top of `26e37f1`, not amended: `rattlesnake/patch/solana-runtime/src/bank/on_chain_epoch_stakes.rs`
(a published snapshot is one of an epoch the chain had blocks in), `stakes-tests/tests/round7.rs` (new).
