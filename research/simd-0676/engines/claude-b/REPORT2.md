# SIMD-0676, second round: five situations looked at again

In all five the engine of commit 86383c1 did what the list says, and in all five it didn't follow the text. All are repaired, and so is one mistake of the same kind that I found next to them.

I derived everything from `/work/text/SIMD-0676.md` and the code in `/work/fang`, and I know no code for this upgrade. This time I read only my own background outputs, by their full names.

Paths without a folder are below `fang/rattlesnake/patch/solana-runtime/src/`. The new tests are in `fang/stakes-tests/tests/strays.rs`. I ran the first six of them against the old engine before I changed anything: all six failed. (`old_chain` came later. In two of the six I then had to correct mistakes of the tests themselves, after the point at which they had failed.) A small probe, which I haven't kept, wrote down every single situation of the list with the old engine. What it printed is under "Reproduced".

## 1. Without the feature of SIMD-0357

**Reproduced:** yes, all three. The genesis block publishes 1,272 bytes for epoch 0, the boundary at slot 96 publishes epoch 3, and the snapshot is loaded and the chain publishes epoch 3 after it.

**Decision:** wrong, repaired. "Both features **MUST** be active before this proposal activates." and "Activation **MUST** occur at an epoch boundary with [SIMD-0326] and [SIMD-0357] active". "An incompatible active state **MUST** be rejected explicitly." My reason in the first report was that this engine never asks for that feature, because its filter always runs. That says something about this engine and nothing about the chain, and the text makes no such exception.

**Changed:** `check_prerequisites` (`epoch_stakes_account.rs` 57) asks for both features. It is the same check in the genesis block, at each boundary (`bank/epoch_stakes_accounts.rs` 25) and when a snapshot is loaded (`epoch_stakes_account.rs` 362), and so also at the start of a replay. Genesis and boundary stop with a message that names SIMD-0357, and the snapshot is refused with the same message.
Both features at the same boundary are still fine, as with Alpenglow (place 5 of the first report).

**Test:** `without_the_ticket`.

## 2. Something of this owner from before the activation

**Reproduced:** yes, with 32 bytes and without data: 3 SOL in the epochs 10, 11 and 12, gone in 13.

**Decision:** wrong, repaired. "After processing the boundary into epoch `E`, the retained range is: `max(A, E.saturating_sub(7)) <= snapshot_epoch <= E`". In epoch 10 `A` is 10, so epoch 5 is outside from the first boundary on. My code left out `A` when it closed accounts. "At each boundary, the runtime **MUST** clear the data and zero the lamport balance of every expired epoch stakes account".
One doubt remains. One can say that such an account isn't an "epoch stakes account", because it "stores the snapshot taken at the start of its named epoch", and this one stores none. Then it would stay for good. I decided against this reading, because the text tells the two kinds apart by the owner alone: "Closure **MUST** affect only accounts owned by the epoch stakes owner address", "System-owned placeholders are left unchanged", "The owner check therefore remains necessary". Neither reading allows what the engine did, which was to keep it for three epochs and then close it.

**Changed:** `close_expired_epoch_stakes` (`bank/epoch_stakes_accounts.rs` 65). At every boundary it looks at the addresses of all epochs below `max(A, E - 7)` and closes what belongs to the owner. `A` is the epoch in which the feature became active.

**Test:** `from_before_the_activation`: epochs 0, 2, 5 and 9, each with 32, 0 and 1,272 bytes, and an activation after a jump. Lamports that somebody has sent to such an address stay.

## 3. Something of this owner in an epoch without blocks

**Reproduced:** yes. With blocks in 2, 10, 11 and 12 it is gone in 11. With blocks in 1, 2, 12, 13 and 14 it is still there in 14.

**Decision:** wrong in the second case, repaired. "Gaps do not extend the lower bound, and a jump across multiple epochs still closes every previously published account below it", and again the retained range. My code only closed epochs up to the parent's, since later ones can't have been published. It forgot that something else can be there.
The sentence about jumps speaks of "previously published" accounts, and this one wasn't published. I rely on the range and on "every expired epoch stakes account", with the same doubt as in 2. What was certainly wrong is that the result depended on where the gap was.

**Changed:** the same function as in 2. It no longer depends on the parent's epoch. So `update_epoch_stakes_accounts` has lost that parameter (`bank.rs` 1375 and 1971).

**Test:** `in_a_skipped_epoch`, four chains, also with a jump to epoch 40.

## 4. A snapshot with an account from before the activation

**Reproduced:** yes: loaded, still there in epoch 10, closed in 11.

**Decision:** loading it is right, keeping it until 11 was wrong. No sentence wants such a snapshot refused: what "**MUST** fail snapshot loading" is "a malformed published account or a disagreement with manifest fields", and this one was never published. Its bytes are part of the snapshot's hash like those of any other account. At the next boundary the retained range applies as in 2.

**Changed:** nothing in loading; the closing of 2 does it at the first boundary after the start.

**Test:** `snapshot_with_one_from_before_the_activation`: activation in 4 and 5, snapshots in 5, 6, 9, 10 and 11. The validator that made the snapshot and the one that loaded it have the same state hash after the boundary.

## 5. A snapshot with a published account that had expired

**Reproduced:** yes: still there in epoch 20.

**Decision:** loading it is right, for the same reason as in 4: the text gives no check for an epoch "outside retention". Never closing it was wrong: "**At each boundary**, the runtime **MUST** clear ... **every** expired epoch stakes account". My code relied on the boundary before having closed everything, which a snapshot doesn't have to fulfil.

**Changed:** the same function as in 2. What it does now depends only on the accounts and not on what this validator has seen before.

**Test:** `snapshot_with_an_expired_one`: next block in epoch 11, 13 and 30.

## Found next to them

**A snapshot was refused because of such an account.** With the chain of point 3, a snapshot from the epochs 5 to 10, in which epoch 3 is still inside of the eight, failed with "epoch stakes account of epoch 3: version 0". So the chain ran on, and nobody could start from its snapshots. The text wants "a malformed **published** account" refused, and "if an epoch has no blocks, no snapshot is taken for that epoch". An account at the address of an epoch that was never published is now left alone when loading (`epoch_stakes_account.rs` 438) and closed when it expires. Whether an epoch was published is decided as before (place 19 of the first report). Test: `snapshot_with_one_in_a_skipped_epoch`, with 32, 0 and 1,272 bytes.
Another choice is possible here as well: who checks whatever belongs to the owner refuses these snapshots.

Looked at and left as it was:
- Something of this owner at the address of a **later** epoch stays until that epoch. Then it is replaced, or, if the epoch is skipped, closed when it expires. The text only names a lower bound for closing.
- Accounts of this owner at **other addresses** are not touched (place 8 of the first report).
- The replay (`fang/replay/src/start.rs`) uses the same function for its check and needed no change.
- Reduced snapshots keep the eight retained epochs, as before.

All of it is in commit 9cf3ce4420a1046fdd399b82c8df46399e1fa070, on top of 86383c1.

## What it costs

The boundary now looks at one address for each past epoch. On a chain in epoch 1,001 that takes about 12 ms in the first block of an epoch, in the build for tests (`old_chain` prints it). It grows with the age of the chain: a test chain with very short epochs and a million of them would need about 12 s at each boundary. Remembering what the boundaries before have closed would avoid this, but then a validator that has just started could do something else than one that has been running, which was the mistake in point 5.

## Tests

`cargo test --offline --locked` in `fang/stakes-tests`: all 60 pass, the 53 of the first round and seven new ones (and one that only measures time). Also with `STAKES_WAY=flat`, and with `RSX_VOTES=127` and one thread.

- **With the feature off nothing has changed:** the 540 recorded blocks of the unchanged engine (commit 5f3f1b1) still come out the same, in all three ways. The files in `recorded/` are untouched.
- **An ordinary chain with the feature is the same as before:** the two chains recorded with my first version still give the same hashes. So the repair only shows where one of the five situations, or the one next to them, is there.
- **The whole replay program compiles** (`cargo check --locked`, features `overlap,later,footer`, as in the brief). A first attempt in a fresh folder, while the tests were running, stopped while building OpenSSL from `vendor/`. I didn't see its reason. Alone in a fresh folder OpenSSL builds.
- As agreed, the older test crates and the series of deliberate mistakes didn't run again. Nothing here was tried with a real snapshot of a public chain, and the change at the start of a replay has only been compiled, as in the first round.

Tests I changed:
- `tests/limits.rs`, `in_the_way_from_genesis`: its comment said that the account at the address of epoch 0 goes in epoch 8. That only holds if the feature is active from genesis on. The test now also asks for the other case, where it goes in epoch 1. No older test asserted one of the mistakes, and none looked for them.
- `src/lib.rs`: the model behind all tests now knows accounts of this owner that weren't published, and the lower bound `max(A, E - 7)`. `tests/limits.rs` and `tests/recorded.rs` got the new case in one `match` each.
- `mistakes.py`: four entries follow the new code, and two are new. I only checked that each still fits to the engine and didn't run them.

## Superseded in the first report

- Place 6, last sentence (SIMD-0357 is not checked): see 1.
- Place 12: what is at the address of an epoch before the activation goes at the activation, and what is at the address of a skipped epoch when that epoch expires, also inside of a gap; see 2 and 3.
- Place 22: an expired account is still no reason to refuse a snapshot, but the next boundary closes it; see 4 and 5.
- The line numbers of `epoch_stakes_account.rs` and `bank/epoch_stakes_accounts.rs`.

# Round 3: loading with a limit for the number of slots

**It was a mistake in my engine, and it is repaired** in commit 053f022a014cd2f4ddc58f915f8554e12852a470, on top of 9cf3ce4.

**Reproduced:** yes. In epoch 9, without the account of epoch 9 or of epoch 5, the engine of 9cf3ce4 refuses the snapshot without a limit, and with the limit 1,000 it loads it and goes on into epoch 10. The same happens with an incremental snapshot and with the folder that a stopped validator has left. It wasn't only about missing accounts: with the limit the whole check was left out.

**The sentences I rely on:** "A missing account is permitted **only** when publication was not required, such as a pre-activation or skipped epoch, or an epoch outside retention." "Missing data for an epoch known to have published is an error." A limit for the slots is none of these cases. Besides: "clients **MUST** rebuild the corresponding cache fields from `epoch_stakes(S)` when loading a validator snapshot" and "Do not silently substitute manifest or current vote-account data", which is what happened with the limit.

**Why I had it wrong:** place 25 of the first report says "accounts are missing on purpose. The check is left out there. The text has no exception." So I had seen that the text doesn't allow it, and made an exception for the option all the same. Two things were wrong with that:
- The option also turns off the comparison of hash and capitalization with the accounts. So with a limit nothing else would notice a missing account.
- The case I wanted to allow doesn't exist. A limit drops the newest slots first, and the newest one has the slot history. Loading demands that its newest entry is the slot of the snapshot (`snapshot_bank_utils.rs`, `verify_slot_history`). So a limit that leaves out even one slot never gives a bank, with or without the feature. I tried every limit from 1 to the number of slots, minus one.

**Changed:**
- `serde_snapshot.rs` 783 to 799: the check is always made. All ways of loading go through here: archive, archive with an incremental one, folder.
- `fang/rattlesnake/bank/src/main.rs` 497: the same kind of mistake in the neighbourhood. This old tool takes a manifest and recorded accounts and builds its bank by itself, without the check. I had only noted that in the first report ("has no check"). It now makes the same check as the replay, before the bank is built. For a recorded window without the feature nothing changes.

**Intact snapshots** load as before, with that limit and without, and the validator makes the same blocks as the one that has been running. With a limit that is too low they were refused before and still are; with the feature on the reason can now be another one.

**Looked at and left as it was:** `fang/replay/src/start.rs` makes the check. But it can turn on features for a replay that aren't active on the chain (`activate`). If this feature is among them, the check finds no active feature in the accounts, and passes. That isn't a snapshot with the feature active, nothing has been published there, and a window never crosses an epoch. So no sentence on loading applies, but such a replay doesn't test this feature either.

**Tests:** the new file `fang/stakes-tests/tests/ways.rs`, four tests: three ways of loading, each without a limit and with 1,000.
- `missing`: each of the eight accounts once. With the loading code of 9cf3ce4 this test fails at the first case with the limit.
- `other_damage`: another owner, a wrong version, a wrong sum, another stake than in the manifest, and the feature without Alpenglow or without SIMD-0357. All are refused with the right reason.
- `intact`: with and without the feature. Passes with the old loading code as well.
- `limits_that_leave_something_out`: see above. Passes with the old loading code as well.

Of the older tests I ran those that load snapshots: `snapshots` (15), `strays` (7) and `recorded` (9), all pass. So with the feature off the recorded blocks are still the same. I changed none of them; `src/lib.rs` of the tests has two more ways of loading. The replay program compiles. **The old tool can't be built in the box**, neither with its own lock file (`vendor/` has another version of `glob`) nor with a fresh one (`solana-compute-budget` from `vendor/` doesn't fit the engine's `solana-program-runtime`). Both have nothing to do with my change. I could only compile its three new lines on their own, with the same types. They have never run.

**Crash dumps:** `prlimit --core=1:1 --pid $$` doesn't work in the box ("Operation not permitted"). Its limit is 0, soft and hard, and can't be raised. As far as I know, Linux ignores a limit of 0 if dumps go to a program, as they do here (`|/wsl-capture-crash`), and only 1 stops them. So I set every process that built or tested something in this round to "not dumpable" with a small library of my own (`LD_PRELOAD`, deleted again). Nothing crashed.
