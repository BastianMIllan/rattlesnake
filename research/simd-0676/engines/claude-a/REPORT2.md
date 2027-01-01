# SIMD-0676, round 2: accounts that were never closed

Both points were mistakes of my engine, with one cause, and both are repaired. A third one next to them, in the loader, came out on the way and is repaired, too.
`REPORT.md` describes the first version (`3185be1`) and stays as it is; what is no longer true in it is listed at the end.

Engine paths are below `/work/fang/rattlesnake/patch/solana-runtime/src/`, tests below `/work/fang/stakes-tests/`.


## Point 1: an account of the owner in the genesis, at an epoch without blocks

**Reproduced.** Blocks in 1, 2, 12, 13, 14: the account of epoch 3 is still there after the start of epoch 12, and no later boundary looks at it again.

**Why.** At a boundary I only went through the range that was retained at the *parent's* epoch, and took for granted that everything else below the new range had been closed earlier or had never existed. With blocks in 2 and 12
epoch 3 is above the one and below the other. With blocks in 2 and 10 it is still in the range at 10, so the boundary after that found it. The same account was closed or not, depending on which
epochs had blocks.

**Decision: a mistake, repaired.** The sentences I rely on:
- "At each boundary, the runtime **MUST** clear the data and zero the lamport balance of **every** expired epoch stakes account, reducing capitalization by its full balance."
- "Closure **MUST** affect only accounts owned by the epoch stakes owner address" and "System-owned placeholders are left unchanged. These can exist before first publication, **in skipped epochs**, or at expired addresses
  … The owner check therefore remains necessary". So the closure does look at the addresses of skipped epochs, and the *owner* decides, not whether the epoch had blocks. The exception would not be needed otherwise.
- "Gaps do not extend the lower bound."

**Changed.** `bank/on_chain_epoch_stakes.rs`, `close_expired_epoch_stakes`: each boundary looks at all epochs from 0 up to the lower bound and closes what belongs to the owner. Nothing is concluded from earlier blocks any more, so the
result depends on the state alone. `update_on_chain_epoch_stakes` doesn't need the parent's epoch for that, so the parameter is gone (`bank.rs` lines 1377 and 1973).

**What it costs.** One address takes about 8 µs, once per epoch: 8 ms for 1,000 epochs, 0.8 s for 100,000 (measured in the test build). It grows with the number of epochs, which only matters for a test chain with very short epochs that runs for
years.


## Point 2: a snapshot still holds the expired account of epoch 1

**Reproduced.** The snapshot of epoch 10 with the published account of epoch 1 is loaded, and the account is still there after the start of epoch 11.

**Decision: loading it is right, never closing it was the mistake.** Repaired by the same change; it was the same wrong assumption.
- Closing: "At each boundary … **every** expired epoch stakes account", as above. The next boundary closes it now and burns its balance, also after a jump.
- Loading: I still load such a snapshot and leave the account alone until then. What the text wants to be refused is "a malformed published account or a disagreement with manifest fields" and "missing data for an epoch known to have
  published". An account too many is neither, and closure happens "at each boundary", not when loading. If all validators have this state, one that refuses the snapshot couldn't join them.


## The same kind of mistake in neighbouring places

**A. Accounts of the owner from before the activation: the same mistake, repaired with it.** Example: the genesis has one for epoch 3, and the feature becomes active in epoch 5. I had left it there for good (open place 18 in `REPORT.md`). The retained range
begins at `max(A, E - 7)`, so epoch 3 is below it, the owner fits, and the sentence says "every". The first start of an epoch with the feature closes it now.

**B. Loading a snapshot while such an account is still in the range: a mistake, repaired.** With blocks in 1, 2, 4 and 5 and a genesis account at epoch 3, my loader refused the snapshot of a perfectly valid chain ("the epoch stakes account of epoch 3 is
malformed"), so a validator that had been stopped could not have started again. The text wants "a malformed **published** account" to be refused, and "if an epoch has no blocks, no snapshot is taken for that epoch". Now the loader passes over every epoch that hasn't
published, whatever is at its address. Epochs that have published are checked as strictly as before. (`restore_from_accounts` in the same file.)

**C. Looked at and left alone:**
- Publication reads the state at the address itself and concludes nothing from earlier blocks.
- Accounts of the owner for *future* epochs stay until their epoch comes or has expired: the text closes only expired ones.
- The snapshot minimizer keeps the retained range. An expired account is thrown away there, and the next boundary then finds nothing to close.


## Tests

New. Each of them failed before the repair (the last one with the old loader put back):

| Test | What |
|---|---|
| `tests/epochs.rs`, `owner_accounts_of_skipped_epochs` | an account of epoch 3 from the genesis, in six orders of blocks (among them both of point 1) and three sizes: unchanged while it is retained, gone at the first boundary from 11 on, the full balance burned |
| `tests/epochs.rs`, `owner_accounts_from_before_the_activation` | nine such accounts, activation in epoch 5 and in epoch 30, there also by a jump (A) |
| `tests/snapshots.rs`, `owner_accounts_that_have_expired` | point 2; then jumps over 1, 2, 7 and 30 epochs; the loaded chain and the one that ran on stay the same |
| `tests/snapshots.rs`, `owner_accounts_of_skipped_epochs` | a snapshot in four epochs in a row with such accounts in the range (B) |

**Changed:** no earlier test asserted the wrong behaviour, so none was changed. My checker (`src/chain.rs`) runs at every start of an epoch of every chain. It now looks at *all* epochs from 0 on (before: from ten before the parent), also demands the closure of accounts from before the
activation, and accepts an account from the genesis that nobody has changed.

**Results.**
- All 70 tests pass (66 earlier ones and the four new ones).
- **Feature off:** the 24 recorded chains still have the hashes of the untouched engine (`64d32cc`), in all five ways of the engine.
- `epochs`, `transactions`, `conditions` and `snapshots` also pass in three other ways: `STAKES_WAY=flat`, `RSX_FOOTER=1 RSX_VOTES=63`, and `flat` with `RSX_FOOTER=1 RSX_VOTES=59`. There I left out `entry_fields_1` to `_3`, the three slow parts
  about damaged entries.
- In the mode `RSX_VOTES=63` the tests need `--test-threads 1`. I first ran `snapshots` with six threads there, and two tests stopped in `bank/account_sums.rs` line 213. That is the counter of the existing engine that is described in part 5 of
  `REPORT.md`; the file is unchanged. With one thread all 26 pass.
- The replay program compiles (`cargo check --locked` with the three features).

Not run again, as agreed: the engine's older test crates and the series of deliberate mistakes. Not tested, only read: what the snapshot minimizer does with an expired account.


## What is still open in the text

**(!)** "Every expired epoch stakes account" can also be read more narrowly. The text defines such an account as one that "stores the snapshot taken at the start of its named epoch", and says of a jump that it closes "every *previously published* account below it". Who reads it
that way never closes what a genesis has put at a skipped epoch or before `A`, and has another capitalization and another hash. I find the owner to be the test that the text names. One sentence would settle it: "An account at `epoch_stakes(S)` with the owner address is
expired if `S` is below the lower bound, whoever made it, also for skipped epochs and for epochs before `A`."

**(!)** Nothing is said about an account of the owner in a snapshot at an epoch that is expired, skipped or still to come. I load the snapshot and don't use the account.

This replaces the places 17, 18 and 23 in `REPORT.md`. All others are unchanged.


# Round 3: a damaged snapshot was accepted with a limit for the number of slots

**Reproduced.** Feature on, full snapshot in epoch 9, the published account of epoch 4 (or 9) removed. Without a limit it is refused, with `limit_load_slot_count_from_snapshot` = 1000 it was loaded.

**Decision: a mistake, repaired.** With any limit my loader left out the whole check. The reason that I had written down (place 24 in `REPORT.md`) was that nothing can be said about a missing account if only a part was loaded. The text
doesn't know that reason:
- "A missing account is permitted **only** when publication was not required, such as a pre-activation or skipped epoch, or an epoch outside retention."
- "Missing data for an epoch known to have published is an error."
- "Do not silently substitute manifest or current vote-account data." That is what happened: the bank went on with the snapshot's own copy, unchecked.

Besides, 1000 is more than the chain has, so nothing was left out at all.

**What changed**
- `solana-runtime/src/serde_snapshot.rs`, `reconstruct_bank_from_fields`: the condition is gone, the check always runs. Archives and the folders of a stopped validator both go through this function.
- `bank/on_chain_epoch_stakes.rs`: `restore_from_accounts` is public now, for the next point.

**Neighbours of the same kind**
- **Starting from the folders of a stopped validator** (`bank_from_snapshot_dir`) had the same gap with a limit. Repaired by the same line, and tested now; in round 1 I had tested archives only.
- **The replay program's own start** (`/work/fang/replay/src/start.rs`) makes its bank from a snapshot without that function, so it used the snapshot's own copy without any check. It calls the same check now. While the feature is inactive, that is one look at one account and
  nothing else. If a recording comes from a chain with the feature active, its list of accounts has to have the epoch stakes accounts and the stake history, otherwise the program stops with an error that says so. This only compiles here; I couldn't run it, because the program can't be linked in the box.
- `bank_fields_from_snapshot_archives` reads a snapshot without making a bank. Its only user is the replay program.
- I found no other function that makes a bank from a snapshot.

**Intact snapshots.** They load as before with such a limit, and the bank is the same as without one. What about a limit that really leaves slots out? The limit drops the *newest* ones, and this engine never made a bank then, with or without the
feature: the slot history has to end with the slot of the snapshot. So the repair takes no intact snapshot away that could be loaded before. Only the error can be another one.

**Tests** (`/work/fang/stakes-tests/tests/snapshots.rs`; both new ones fail with the old loader)

| Test | What |
|---|---|
| `limit_changes_nothing` | archive and folders, each without a limit, with 1000 and with the highest number. Intact: loaded, same bank (also without the feature, with skipped epochs, and activated later). Damaged: each of the eight retained accounts missing, with another owner, or malformed: refused in all six ways with the same message |
| `limit_leaves_slots_out` | full and incremental snapshot, every limit from 1 to 20: what is loaded is complete and the same bank; the damaged one is loaded with none |

- All 31 tests in `snapshots.rs` pass, and 28 of them also with `STAKES_WAY=flat` (without the three slow `entry_fields`).
- The replay program compiles (`cargo check --locked` with the three features).
- No earlier test was changed. Not run again, as agreed: everything that this doesn't touch.

**In the text:** one sentence would help readers who write such a switch: "This applies to every way of restoring a bank, also to partial loading for debugging."

This replaces place 24 in `REPORT.md`, and the two points "Starting from the folders of a stopped validator" and "The replay program's own start" in part 4 there.


# Round 4: an account from the genesis with the right data, but too little money

**Reproduced.** The genesis has an account of the owner at the address of epoch 3, with exactly the bytes that are published there and 5 lamports. After the first block of epoch 3 it still has 5 lamports.

**Decision: a mistake, repaired.** I had read the right owner and the right data as "already published" (place 8 in `REPORT.md`). The text says something else:
- "On the first block of **each** epoch `E` after activation … the runtime **MUST** … Set its balance to the greater of its existing balance and the current rent-exempt minimum for the serialized data." There is no exception for
  an account that is there already; the step even speaks of its "existing balance".
- "Repeating publication for an **already-published** epoch leaves both its data and balance unchanged." Epoch 3 was not published yet: "Only the runtime creates and closes the epoch stakes accounts", and it publishes an epoch in its first block. What
  the genesis has put there is no publication, whatever it looks like.

**What changed.** `bank/on_chain_epoch_stakes.rs`, `publish_epoch_stakes`: the early return for "the same owner and the same data" is gone. The balance is always the greater of the two, and only the shortfall is new money.

**A real repetition** still changes nothing, and needs no rule of its own: the stakes of the epoch are the same, and the balance is at least the minimum, because the rent changes only at the start of an epoch. No chain of this engine ever repeats a publication (one call per
start of an epoch, and one in the genesis). To test it I added a function that only exists for tests, `repeat_on_chain_epoch_stakes_for_tests`.

**Neighbours of the same kind**, all with the right data from the genesis. They had the same cause and are repaired by the same change:
- **Some money, but below the minimum:** filled up to the minimum now. At the minimum or above it keeps what it has.
- **The rent goes up at the same boundary:** an account with the old minimum gets the new one now. If the rent goes down, it keeps what it has. An account that was published in an earlier epoch keeps its balance when the rent changes later; that was right before.
- **Epoch 0:** the genesis bank left such an account at 5 lamports, too.
- **The mark for programs (`executable`):** it stayed on with the right data, and now goes off as for every other account.
- The closure and the loader don't ask whether an account looks published (repaired in round 2), so there is nothing of this kind there.

**Tests** (`/work/fang/stakes-tests/tests/epochs.rs`, three new ones)

| Test | What |
|---|---|
| `the_right_data_from_the_genesis` | epochs 0, 1 and 3; seven balances from 1 lamport to 3 SOL; the owner's account, the same marked as a program, and one of another owner: balance, owner and mark after the publication, unchanged for seven epochs, then closed and burned in full |
| `the_right_data_and_another_rent` | the rent goes from 6,960 to 696 and back, five epochs, six balances |
| `repetition` | twelve epochs, in each of them several repetitions: right after the publication, after a transfer, after a change in a vote account, and in a bank from a snapshot. No account and no lamport changes, and the hash is the one of a second chain that doesn't repeat |

- The first two fail with the old version. `repetition` is there to show that the repair breaks nothing; I ran it in its final form only with the new one.
- All 30 tests in `epochs.rs` pass, also with `STAKES_WAY=flat` and with `RSX_FOOTER=1 RSX_VOTES=63`.
- `ways` (2), `conditions` (6) and `transactions` (3) pass. With the feature off the 24 recorded chains still have the hashes of the untouched engine.
- The replay program compiles (`cargo check --locked` with the three features).
- No earlier test was changed. Not run again: `snapshots` and `formats`, because nothing in the loader or the format was touched.

**In the text:** the sentence about repeating could say who has published: "Repeating publication for an epoch that the runtime has already published …; an account that a genesis has put there is not published." Somebody who goes by the look of the account, as I did, gets another
balance, another capitalization and another hash.

This replaces place 8 in `REPORT.md`.
