# On-Chain Epoch Stakes (SIMD-0676) in this engine

At the start of every epoch the chain now writes down, in an account that everybody can read, which validators count in the next epoch: their stake, identity, commissions, BLS key, signer number and reward counter. Eight of these accounts exist at a time. A validator that starts from a snapshot compares them with its own list and refuses the snapshot if the two don't agree.

I know no code for this upgrade and no earlier form of it. What I know is Agave in general. Every decision below comes from the texts in `/work/text` and from the code in `/work/fang`.

**One slip against the rules of the blind test.** Shortly before the end, all code was finished, I read the output of my own compile check with a `*` in the file name. That also printed the last lines of output files of other tasks on this PC: a few counts ("45 of 45 the same", "on: 10 of 10 the same, off: 6 of 10 the same", under the name "all12 run"), the free memory, and the end of a build log of `lean-svm-jit` with a test file `simd_0706`. Nothing in it was about this text or about code for it, and nothing was changed because of it.

Paths without a folder are below `fang/rattlesnake/patch/solana-runtime/src/`.

## What I changed, and why

| Where | What |
|---|---|
| `../../agave-feature-set/src/lib.rs` 87, 199, 1622, 2772 | The feature `on_chain_epoch_stakes` with the given address. Inactive until the chain turns it on. |
| `epoch_stakes_account.rs` (new) | The address (44), the format (78 to 297), the checks of one account (`parse` 251, `rebuild_signers` 306), what has to be active (`check_prerequisites` 56), and loading (`rebuild_epoch_stakes` 338, `published_accounts` 411). |
| `bank/epoch_stakes_accounts.rs` (new) | Publishing with funding (31) and closing (59). |
| `bank.rs` 1375 | Publishes `epoch_stakes(0)` in the genesis block. |
| `bank.rs` 1971 | At a boundary: right after the stakes of the next epoch are captured, before commissions are paid and pending rewards are swept, before any transaction. |
| `epoch_stakes.rs` 97 | The rule for the BLS signer numbers now takes either vote accounts or the entries of an account, so there is one rule and not two. The rule itself is as it was. |
| `epoch_stakes.rs` 410 | Compares an entry of the manifest with its account, then takes total stake, identities and signer numbers from the account. |
| `serde_snapshot.rs` 786 | Every normal way to load a snapshot goes through here. It looks at the accounts after the incremental snapshot has been applied. |
| `snapshot_minimizer.rs` 142 | Reduced snapshots keep the eight accounts. Without them they couldn't be loaded. |
| `genesis_utils.rs` 178, 303, 422; `fang/runtime-tests/src/world.rs` 147; `fang/simd0670/src/lib.rs` 146 | Test helpers that turn on "all features but Alpenglow" leave out this one too, because it needs Alpenglow. |
| `fang/replay/src/start.rs` 88, 112, 138 | The replay builds its first bank itself, from a manifest and the accounts that its blocks touch. It makes the same check there. |

The published data is made from the very entry that consensus uses for `E + 1`, not calculated a second time, so the two can't drift apart. All writes go through the bank's normal `store_account...`, which keeps the engine's own tables (`flat*`, `known_votes`) in step. The format of snapshots is unchanged.

Cost with 2,000 validators on this PC, built for tests and not for speed: the first block of an epoch takes about 0.15 s instead of 0.03 s. Nearly all of that is decoding 2,000 BLS keys. The engine did this before as well, but later, at first use.

## Open places in the text

**(!)** means: another choice gives another state hash or a refused snapshot.

### Publishing

**1. (!) The genesis block.** "On the first block of each epoch `E` after activation"; "Let `A` be the first epoch boundary at which this feature publishes snapshots"; "`epoch_stakes(0)` must not be treated as epoch zero's input".
Ways to read it: (a) the genesis block is the first block of epoch 0 and publishes `epoch_stakes(0)`; (b) the first block after it does; (c) genesis is no boundary, so `A` is 1.
Chosen: (a), because the text speaks of `epoch_stakes(0)` as something that exists, and because the engine captures the stakes of epoch 1 in the genesis block.
With (b) or (c) the state hash differs from the first block on, and a snapshot of epoch 0 from such a validator is refused here because the account is missing.

**2. (!) Who is in the set at genesis.** "Include exactly the vote accounts selected under SIMD-0357 at the boundary into `E`, from which VAT is deducted". At genesis nobody pays the ticket.
Ways: (a) all that the filter admits, though nobody pays; (b) an empty set; (c) all vote accounts without the filter.
Chosen: (a), since this is the set that the engine uses for epoch 1, and "the published vote addresses ... MUST match the inputs selected for the leader schedule in `E + 1`".

**3. (!) SIMD-0357 doesn't describe the set that is really used.** Its text has two conditions: balance and BLS key. The engine has two more: accounts without stake are out, and the balance counts without `pending_delegator_rewards`.
Ways: the letter of SIMD-0357, or the set that is used.
Chosen: the set that is used, because of the same sentence as in 2. A validator that follows the letter publishes more entries. SIMD-0676 should name both conditions, or SIMD-0357 should be corrected.

**4. (!) Does the epoch of the activation publish?** "On the first block of each epoch `E` after activation".
Ways: the block that turns the feature on publishes, or the one an epoch later.
Chosen: the same block, because the snapshot is taken "after applying feature activations" and "The snapshot for consensus in `A` is therefore unavailable ... during the activation epoch".
The other choice has one account less for one epoch, so another hash.

**5. (!) "Both features MUST be active before this proposal activates."** May Alpenglow and this feature arrive at the same boundary? And is Alpenglow "active" when its feature is on, or only when the chain has really moved over (there is a block that proves it, and until then the chain still votes the old way)?
Chosen: the same boundary is fine, and the feature being on is enough. The signer numbers can be made in both cases, and "Activation MUST occur at an epoch boundary with SIMD-0326 and SIMD-0357 active" says nothing of the move.
A stricter validator stops at a block that this one accepts.

**6. (!) What happens if it is active although it must not be.** "An incompatible active state MUST be rejected explicitly." A feature account can be created for any chain, and then the boundary comes.
Ways: stop (the chain stands still); treat the feature as inactive; publish anyway.
Chosen: stop with a message, at genesis, at the boundary and when loading, because "do not ... skip required publication". It deserves a sentence, as it means that a wrong activation halts the whole cluster.
SIMD-0357 is not checked here: in this engine its filter always runs, and the ticket belongs to Alpenglow.

**7. (!) Order within the first block.** The text puts publishing before the sweep and the rewards. It doesn't say where closing belongs; the list (publish, fund, close) only suggests it.
It matters, because a validator may name any system account as its collector, also the address of an epoch. If that account is closed at this boundary before commissions are paid, the commission makes it a new ordinary account. If it is closed afterwards, the commission is burned, since the owner isn't the system program yet.
For the address that is published at this boundary: it has an owner already when commissions are paid, so the commission is burned. If it were published after them, the commission would count as "existing lamports".
Chosen: publish, close, then everything else. `chains.rs`, test `collectors`, has the four cases. Another order gives other balances and another capitalization.

**8. (!) Which capitalization does inflation start from?** Publishing mints rent and closing burns balances at the same boundary where the inflation of the epoch is fixed.
Chosen: nothing of it counts until the next boundary, because the engine takes the capitalization of the parent block for this, and the rewards are calculated before.
The other choice changes the inflation by a few lamports, and that is another hash. My test with two chains side by side shows that the rent does reach the inflation: some epochs after the activation the accounts of the inflation differ.

**9. (!) "the current rent-exempt minimum".** If a feature changes the rent at the same boundary: the old or the new rate? And if rent is free: nothing, or one lamport?
Chosen: the new rate, since activations come first; and at least one lamport, as the engine does for every account it creates, because an account without lamports doesn't exist.

**10. (!) Nobody is admitted, or nobody can be a signer.** The text doesn't speak of it.
Chosen: an account of 32 bytes with zero entries, or entries that all have `u16::MAX`. Skipping the account or stopping would be another result. "Missing entries" and "an empty validator set" are mentioned only for reading.

**11. (!) What is an "epoch stakes account" when closing?** "Closure MUST affect only accounts owned by the epoch stakes owner address." Anybody can give an account of his own to this owner, at any other address.
Ways: close by address, or close everything of this owner that is too old.
Chosen: by address. An imitation is never touched and stays forever, with its lamports locked. Who searches by owner burns it.

**12. (!) Something of this owner is at the address of an epoch before it was published.** Only a genesis block can do that.
Chosen: publishing replaces it and keeps its lamports; if its epoch is never published, it is closed when that epoch expires. Ways: refuse the genesis block, or leave it.

**13. Repeated publication.** "Repeating publication for an already-published epoch leaves both its data and balance unchanged." I can't see when it would be repeated. Two forks each have a first block of their own, with states of their own, and may end with different balances. Nothing depends on it here.

### The fields

**14. (!) A BLS key that is no key.** The entry is admitted, since SIMD-0357 asks only whether there is one. "the vote state's 48-byte compressed BLS public key, or 48 zero bytes if it has no BLS key".
Chosen: the 48 bytes as they are, and `u16::MAX`. Zero bytes for a bad key would be another hash. The text names only a shared identity or a shared key as reasons for `u16::MAX`; SIMD-0326 has the bad key and zero stake as well.

**15. (!) The entry that marks the change to Alpenglow.** In this engine the last entry of `epoch_credits` can be a mark and no reward: `(u64::MAX, u64::MAX, u64::MAX)`. "copy all three values from its last entry".
Chosen: copied as it is. But then `last_reward_epoch` says "none" while both counters are full, and "none" is defined with zero counters. Who treats the mark as an empty history writes zeros, and has another hash. The text should name the mark.

**16. "Effective in `E + 1`" and what is really paid.** The table says that the inflation commission in `epoch_stakes(E)` is the one for rewards in `E + 1`. The engine looks there first and takes an older or the live value if the validator is missing there. Nothing of it changes, but a program that trusts the table can be wrong for new validators.

**17. Old formats of vote accounts can't occur.** The text says what to write for accounts without BLS key, without collectors, with a commission in percent. Accounts without a BLS key are never admitted, and only format 4 has one here. I built it and tested it on single entries; on a chain it never happens.

**18. `rent_epoch` and the executable flag** of the new accounts aren't mentioned. Chosen: 0 and false. `rent_epoch` isn't in the state hash but is seen by clients; the flag is in the hash, and the text only says it for the owner's own address.

### Loading a snapshot

**19. (!) How does a validator know that an epoch was published?** "Missing data for an epoch known to have published is an error", and a skipped epoch may be missing. The snapshot has no list of published epochs.
Chosen: an epoch counts as published if it is the current one, if the stake history has an entry of it, or if the manifest has stakes that were captured in it. Who only looks at the manifest doesn't notice that one of the three oldest accounts is missing, and loads what is refused here.
A trap: `StakeHistory::get` of the crate in use counts positions back from the newest entry. After a gap it returns the entry of another epoch. My first version used it and refused good snapshots.

**20. (!) Which fields are "representing the same historical inputs"?** Chosen: everything that an entry has, the total stake, the epoch of the capture, and which vote accounts belong to an identity. Not compared, as the accounts don't have it: authorized voters, balances, votes, older credits. Who compares less loads a snapshot that is refused here.

**21. (!) The account is there, and the manifest has no stakes for it.** The manifest keeps the captures of `E - 4` and later, so for the three oldest accounts there is nothing to compare with. They are checked on their own: a changed commission in them isn't found by this, only by the hash of the snapshot. If the manifest lacks one that it should have, the snapshot is refused. An account alone can't replace it, since it has no authorized voters. Another client may keep fewer epochs in its manifest, and then its snapshot would be refused here.

**22. (!) What else has to be right?** The text doesn't mention the balance, accounts outside of the eight epochs, or an expired account that is still there. Chosen: none of it is looked at; hash and capitalization of the snapshot cover them. Who checks the rent-exempt minimum, or that expired ones are gone, may refuse more.

**23. (!) The epoch right after a gap.** The text wants snapshots to load "across ... skipped epochs". This engine refuses every snapshot of the epoch right after a gap, with and without the feature: `epoch_stakes(E - 1)` was never captured, so the stakes of the current epoch are missing. I left it so ("reject a snapshot lacking a required input from either source"). An epoch later they load. In that first epoch the engine doesn't know a leader's vote account either, so no block with fees can be made in it.

**24. Entries from before the activation** come from the manifest alone, as the text says. They aren't checked against anything.

**25. "Load it from the same bank's restored account state."** If only some of the slots are loaded (a debugging option), accounts are missing on purpose. The check is left out there. The text has no exception.

## Tests

`fang/stakes-tests`, run with `cargo test --offline`. `src/model.rs` works out from the text what has to be on the chain, without the new code of the engine. Three things it can't take from the text: the effective stake comes from the crate of the stake program, the price of the ticket from the bank, and the two conditions of place 3 are written as the engine has them. `src/lib.rs` makes the blocks and compares after **every** block: data, balance and owner of each account of an epoch, which ones are gone, that nothing else has appeared, and that the capitalization is the sum of all accounts.

All 53 tests pass (and one that only measures time):

| File | What it shows |
|---|---|
| `tests/chains.rs`, 15 | The feature from genesis on, at a later epoch, together with Alpenglow, two epochs after it. Addresses funded beforehand with too little, one lamport less than enough, enough, one more, far too much. Transfers to current, old, expired and future addresses. Jumps of 2, 3, 7, 8, 9, 15, 16 and 40 epochs, each from three starting points. 30 kinds of validators: shared identity, shared key, no key, five bad keys, equal stakes, strange commissions, other collectors, pending rewards, old formats, balances at the edge. Nobody admitted. Stake that moves. Short first epochs. 2,040 validators, with the rule for equal stakes at the limit. Three forks that begin the same epoch. The same chain twice. A chain with and one without the feature side by side: outside of the new accounts only slot hashes and the two accounts of the inflation differ. |
| `tests/snapshots.rs`, 15 | Full and incremental snapshots from 39 situations: first block of an epoch, while rewards are being paid, last block, before and after the activation, after jumps. The loaded bank makes the same blocks with the same hashes. Snapshots of loaded chains, reduced snapshots. Damage in every field of header and entries, in length, order, owner, sum and signer number, in the manifest, and missing accounts: all refused, with the reason. Changes that no check can find (21, 22) are written down as such. |
| `tests/limits.rs`, 7 | A program and the system program try to write, take lamports, change length and owner, also with seeds of the address. Each attempt fails with the expected error. Imitations of the accounts. Things in the way from genesis. Wrong offset or no Alpenglow: rejected. Other rents. |
| `tests/format.rs`, 7 | Seven addresses that a Python program of its own has worked out; every byte of two entries; every single bit flipped; 400 random signer sets against the model; old formats. |
| `tests/recorded.rs`, 9 | **Without the feature nothing has changed:** 540 blocks of 9 chains, recorded with the unchanged engine (commit 5f3f1b1), come out the same: state hash, capitalization and a hash over every byte of every account. Old and new consensus, the change between them, other schedules, jumps, 2,040 validators, loaded snapshots, and the time between ordering the feature and its epoch. |

All of it also passes with the engine's other ways of working, alone and together: `STAKES_WAY=flat`, and `RSX_VOTES=127`, where the tables in memory are compared with the accounts at every step. Two recorded chains with the feature give the same hashes in all of them, and with `RSX_VOTES=0` and `123`.

`mistakes.py` puts eleven mistakes into a copy of the engine, one at a time. The tests notice every one of them: seven epochs instead of eight, the lamports of others ignored, publishing after the commissions, closing without a look at the owner, closing only one epoch after a jump, nothing at genesis, the stake history read by position, signer numbers not checked, no check of Alpenglow, a wrong order in the signer rule, no comparison with the manifest.

**The older test crates.** `runtime-tests`: 23 of 24 pass; `last-tests`: 49 of 57. `simd0670` and `loader-tests` don't compile with the crates in the box. I ran the failing ones with the unchanged engine, except `loader-tests`: the same tests fail there, `runtime-tests` with the same hash in the same line, and `simd0670` has the same errors. `loader-tests` stops at the same errors in the same crate from `vendor/`, which I haven't touched.

## Not built, not tested

- The whole program can't be linked in the box. The change in `replay/src/start.rs` has only been compiled, never run. Blocks of a recorded window never cross an epoch, so nothing is published there; the old tool `rattlesnake/bank` reads a manifest for its fixed window by itself and has no check.
- The tools that create a genesis block or order a feature aren't part of this engine, so "tooling MUST reject" is only done by the bank itself.
- Commission schedules, location and format 5 of vote accounts don't exist here. The location is always `[0, 0, 0]`.
- Nothing has been removed from the manifest, and no RPC method has changed. The text leaves both for later.
- Agave's own unit tests of `solana-runtime` can't be compiled in the box, as `criterion`, `proptest` and `test-case` aren't in `vendor/`. So the changed helpers in `genesis_utils.rs` are only tested through the crates above.
- Not tested: a chain that `ledger-tool` has moved to another slot; the error for a stake entry that is missing in the manifest (21); a mark of the migration made by a real move to Alpenglow (15, the test puts it there by hand); real snapshots of a public chain.
- Rewards in the tests are written into the vote accounts directly and don't come from certificates in blocks.
- The compile check of the whole replay program (`cargo check --locked`, features `overlap,later,footer`) passes.
- Seen on the way and left alone: with `RSX_VOTES=127` and several chains in one process, the counter `HELD` in `bank/account_sums.rs` 213 can drop below zero for a moment. It only shows when overflow checks are on, as in this test crate. The unchanged engine does it too. Use `--test-threads 1` for that mode.
