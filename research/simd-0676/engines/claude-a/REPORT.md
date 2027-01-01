# SIMD-0676, on-chain epoch stakes: what was built, and where the text is open

The engine has the upgrade behind the feature `on_chain_epoch_stakes` (`2cuCgLgm8oGdMYMJquJQrCqPNCvsipCPibgAXWHuFLuR`). While the feature is
inactive nothing changes: 24 chains by chance were recorded with the engine as it was (commit `64d32cc`), and the changed engine comes to the same
hash of every slot.

I know no code for SIMD-0676 or for an earlier form of it. I know Agave in general, as the engine in front of me is made from it. Every decision
below comes from the texts in `/work/text` and from the code of this engine.

In this report "epoch stakes of `E`" means what was taken at the start of `E`. The engine has them in `bank.epoch_stakes` under the key `E + 1`, on
the chain they are `epoch_stakes(E)`.


## 1. What I changed and why

All paths are below `/work/fang/rattlesnake/patch/`.

**The feature.** `agave-feature-set/src/lib.rs`: line 87 and 199 (the fast copy of the active features), 1622 (the key), 2774 (the name).

**The new file `solana-runtime/src/bank/on_chain_epoch_stakes.rs`.** All of the upgrade is here.

| Lines | What |
|---|---|
| 36–56 | owner, seed, sizes, the address of an epoch |
| 58–110 | the errors, each with the numbers that somebody needs who has to find out why a snapshot is refused |
| 112–245 | one entry of 248 bytes: writing, reading, the first field in which two differ |
| 250–309 | the entries from the vote accounts, sorted; the older formats of vote accounts as the text wants them |
| 329–417 | reading an account with all checks: version, epoch, number of entries, exact length, zero padding, ascending addresses, the sum with an overflow check, and every signer index made anew |
| 445–467 | what has to be true: the offset, Alpenglow, the admission ticket |
| 471–473 | which epochs are kept |
| 489–566 | publication with funding, then closure |
| 587–648 | loading: which accounts have to be there, and the checks |
| 651–700 | comparing with the snapshot's own copy, and the fields that are made from the account |

**The two places where it is called.** `solana-runtime/src/bank.rs` line 1377 (genesis bank) and 1973 (first block of an epoch). The second one is right
after the stakes were taken and before anybody is paid. The data come from the same object that the leader schedule and the certificates of
the next epoch are made from, so the two can't be different.

**Loading.** `solana-runtime/src/serde_snapshot.rs` lines 784–804. After the accounts of the snapshot (full and incremental together) are there and before
there is a bank. Both ways to start go through here: from archives, and from the folders that a stopped validator leaves.

**The signer list.** `solana-runtime/src/epoch_stakes.rs` lines 58–64, 84–150, 405–427, 497–500. The list could only be made from vote accounts. Now the same code
makes it from any list of validators, so publication, loading and consensus can't have different rules.

**The snapshot minimizer.** `solana-runtime/src/snapshot_minimizer.rs` lines 146–152: it keeps the accounts, because a snapshot without them is refused.

**The helpers that make a genesis for development.** `solana-runtime/src/genesis_utils.rs` lines 179, 305 and 424: the three ways to get "all features without
Alpenglow" leave this feature out as well, because it can't be active without Alpenglow. Otherwise no such chain would start any more. Two of the engine's test crates have
a list of their own for this: `runtime-tests/src/world.rs` line 148 and `simd0670/src/lib.rs` line 147 (below `/work/fang/`). They name the key and not the feature, so they can still be compiled with
the older engine that their recordings come from.

**What the engine keeps in memory** (`known_votes.rs`, `flat*`): the new accounts are written with `store_account_and_update_capitalization`, as all
others of the runtime, and read from the accounts database. Nothing of them is remembered elsewhere. The vote accounts that are published come from
the stakes of the epoch and not from `known_votes`. Tested with real footers in five combinations of these ways, see 3.


## 2. Where the text is open

**(!)** = another choice leads to another state hash, or one client loads a snapshot that the other refuses.

### Publication

**1. (!) Is `epoch_stakes(0)` published when the feature is in the genesis?**
"On the first block of each epoch `E` after activation". *Read one way*, the genesis itself is the first block of epoch 0, and the account exists from slot 0
on. *Read the other way*, a genesis is no block and nothing is "after" it: then the first account is `epoch_stakes(1)`, or `epoch_stakes(0)` comes with slot 1.
I publish it in the genesis bank, `A` = 0. Reason: "including when the feature is enabled at genesis" and "`epoch_stakes(0)` must not be treated as epoch zero's
input", which speaks of it as something that exists. Who chooses differently has another hash from slot 0 on and misses one account during eight epochs.

**2. (!) Before or after the payments of the same boundary?**
The text fixes when the snapshot is *taken* ("before sweeping pending delegator rewards or distributing inflation rewards"), but not when the account is
*written* and when the old one is *closed*. That matters, because anybody can name one of these addresses as the collector of his commission. I write
and close right after the snapshot is taken, before anybody is paid. Reason: it is where the engine stores the same data for itself, and "the snapshot" and
its publication are one step in the list of the text. What comes out of it:
- A commission to the address that is published at this boundary: the account already belongs to the owner address, so SIMD-0232 burns the commission.
  If the payment comes first, the address (often empty until then) gets the commission as a system account, and the publication keeps these lamports.
- A commission to the address that is closed at this boundary: the account is gone, the commission makes a new system account there, and it stays. If
  the payment comes first, it is burned, and nothing remains.

Different balances, capitalization and hash. Test `collectors`. One sentence would do: "publication and closure take place before any reward is paid at this
boundary".

**3. (!) In which order are publication and closure?**
"1. Publish … 2. … 3. Close expired accounts". I do it in this order. Both are in one block and touch different addresses, so the order changes no
result. Only if somebody reads "after processing the boundary" as one of the later blocks would the state differ.

**4. (!) Who is in the snapshot: vote accounts without stake?**
"Include exactly the vote accounts selected under [SIMD-0357]". SIMD-0357 has two conditions, the balance and a BLS key. It doesn't ask for stake. The BLS
amendment of SIMD-0326 even says to leave out "accounts with zero delegated stake" *of those admitted*, as if there were some. The engine doesn't select them (they pay no
ticket either). I publish what the engine selects. Reason: "The published vote addresses, identities, and delegated stakes **MUST** match the inputs selected for the leader
schedule", and "Publication does not alter stake selection". Who takes SIMD-0357 by its word has 248 bytes more for each such account, another rent and another hash,
and more than 2,000 accounts (the limit) sooner.

**5. (!) The balance for the admission.**
SIMD-0357: "a balance of at least VAT plus the necessary storage rent amount". With the feature for sharing block revenue the engine first takes off the
`pending_delegator_rewards` that are in the balance, because they are paid out at this boundary. Same choice and same reason as in 4, same consequence for a validator whose balance is between the two numbers.

**6. (!) Do the new and the burned lamports count for the inflation of the same boundary?**
Publication makes lamports, closure burns them, and the inflation at the same boundary is computed from the capitalization. The text says nothing about it.
In this engine the inflation is computed with the stakes, before the publication, and the capitalization for the vote rewards of the new epoch is the
one of the parent block. So neither counts at this boundary, and both count from the next one on. Who publishes first and then computes has other rewards for
everybody.

**7. (!) "The current rent-exempt minimum".**
Current before or after the features of the same boundary (several features change the rent)? I take the new one: "take the snapshot after applying feature
activations". An account that was published earlier keeps its balance when the rent goes up later. With the old rent the minted lamports differ.
On a chain with free rent the engine's minimum for an account with data is 1 lamport, not 0.

**8. (!) What is "already published"?**
"Repeating publication for an already-published epoch leaves both its data and balance unchanged". On a running chain the first block of an epoch does it once
on each fork. The only case that I found is a genesis that has the account already. I call it published if owner *and* data are the same; then nothing
changes, even if the balance is below the minimum. If the owner is the same but the data are others, I write the right data and keep the lamports. Another client
could refuse that genesis, or go by the owner alone and leave wrong data.

**9. (!) Something else is at the address.**
"Preserve any existing lamports at the PDA being published." Transactions can only make system accounts without data there. A genesis could
have anything: another owner, data, the mark for programs. I keep the lamports and replace everything else, and the mark for programs is off. The text doesn't name `executable` and
`rent_epoch`. I leave `rent_epoch` as it is (it isn't in the hash).

**10. Nobody is in the signer set, or nobody is selected at all.**
Not mentioned. I publish an account with `u16::MAX` everywhere, or only the 32 bytes of the header. Reason: "Missing entries" and "a missing account" have their own
meaning in the text, and "the runtime **MUST** publish".

**11. Invalid BLS keys.**
"The vote state's 48-byte compressed BLS public key, or 48 zero bytes if it has no BLS key". What if the vote state has 48 bytes that are no point of the curve, or 48 zero bytes? I publish
the bytes as they are, with `u16::MAX`. A reader can't tell a key of 48 zero bytes from no key. Nothing follows from it, because neither can sign.
The engine's own check of keys agrees with the amendment (not the identity, and in the subgroup).

**12. The separator that the migration to Alpenglow leaves in `epoch_credits`.**
"Copy all three values from its last entry" and "Preserve migration offsets and counter resets exactly". The engine puts an entry into the history that only
separates Tower's credits from Alpenglow's lamports. If it is the last one, I copy it like any other. Somebody could take it for "no reward recorded" and publish
`u64::MAX`, 0, 0. That would be another hash, but I think that the text is clear enough here. An example in the text would help.

### Activation

**13. (!) What happens if the feature is switched on without its conditions?**
"An incompatible active state **MUST** be rejected explicitly" and "do not … skip required publication". The text doesn't say what rejecting is for a chain that runs already. I
stop: the first block of that epoch can't be made, with an error that says which number is wrong and which would be right. The same for a missing Alpenglow or admission
ticket. For these two the text has only "**MUST** be active", without the word "reject". Another client could wait until the conditions are true ("activation
**MUST** occur at an epoch boundary *with* … active") and publish later. Then one client stops and the other goes on.
The cluster would stand still at that boundary, for good in the case of the offset. Maybe the authors want the feature to stay pending instead.

**14. (!) Do all three features count that become active at the same boundary?**
"Both features **MUST** be active before this proposal activates." *Before* could mean "one boundary earlier". I check after the features of this boundary were
applied, so all three can come together, as in every genesis with all features. Who wants them one epoch earlier refuses such a chain.

**15. Is Alpenglow active when its feature is, or when the migration is finished?**
The feature of SIMD-0326 is switched on first, and the chain goes over to Alpenglow some blocks later. In between the feature is active, but Tower still votes. I
go by the feature. Nothing in the account depends on the difference.

**16. Genesis and other tools.**
"Genesis and activation tooling **MUST** reject enabling this feature with an incompatible schedule offset." These tools aren't in this folder. Here the genesis bank itself refuses. An
ordinary consequence: every development chain with "all features" and another offset doesn't start any more.

### Retention and closure

**17. Which accounts are looked at after a jump over many epochs?**
"A jump across multiple epochs still closes every previously published account below it." I go through the range that was kept at the *parent's* epoch. Everything older was
closed then. The result is the same as looking at all accounts of the owner, as long as only the runtime makes such accounts.

**18. (!) Accounts of the owner address that the runtime hasn't published.**
Only a genesis can have them, for example `epoch_stakes(3)` in a genesis whose feature becomes active in epoch 5. "Zero the lamport balance of every *expired epoch stakes account*" and
"affect only accounts owned by the epoch stakes owner address". If it counts as an epoch stakes account, it has to be burned at the first boundary. I close only from
`A` on, so it stays for ever. Another client that looks at all accounts of this owner burns it. A sentence about the range `A` … `E - 8` would settle it.

**19. A system account at the address of a closed epoch.**
"System-owned placeholders are left unchanged." I don't touch them. Together with 2 this means that a closed address can exist again in the same block.

### Loading a snapshot

**20. (!) When is an epoch "known to have published"?**
"Missing data for an epoch known to have published is an error", and a missing account is fine for "a pre-activation or skipped epoch". The text doesn't say where a client
knows it from. I take three signs: it is the epoch of the snapshot itself; or the stake history has an entry for it (the first block of an epoch writes one for the epoch before, so every
epoch with blocks has one); or the snapshot's own copy has stakes that were taken in it. A client that only looks at the accounts themselves loads a
snapshot from which an account was removed, and this one refuses it. Recommendation: name the stake history in the text.

**21. (!) Which fields of the snapshot's own copy have to agree?**
"A disagreement with manifest fields representing the same historical inputs **MUST** fail snapshot loading." I compare: the set of the vote accounts, every field that an entry has, the
sum of the stakes, and for every identity its vote accounts and their stake. Not compared, because the account doesn't have them: the older credits, the authorized voters, the balances of the
vote accounts. Since everything that both have must be equal, "rebuild from the account" and "compare with the copy" lead to the same bank. I do both: sum, identities
and signer list are made from the account.

**22. (!) The copy is missing although it should be there.**
The snapshot's own format has the stakes of the last five epochs, the chain has eight. For the newest ones that the format must have I refuse a snapshot without the copy ("reject a snapshot lacking a
required input from either source"), because the full credits and the authorized voters are only there. For the older ones the account is checked by itself. A client that only needs the account loads it.

**23. (!) Accounts in the snapshot that shouldn't be there.**
An account of the owner address for a future epoch, or for one that should be closed. It can only come from a wrong snapshot (or from a genesis, see 18). I
look only at the range that is kept and ignore others. An account of the owner for a *skipped* epoch in the range is checked like the others. If it is well formed, it is accepted when the epoch is older than the
snapshot's own copies, and refused otherwise, because the copy is missing (22). Another client could refuse all of them, or ignore all of them.

**24. Only a part of the accounts is loaded.**
The engine has a switch for debugging that loads a part of a snapshot. Then I check nothing, because nothing can be said about a missing account.

### Words

**25.** "For vote-state formats with only a legacy inflation commission percentage … a block-revenue commission of 10,000": built for the formats 1.14.11 and 3. They can't occur on a
chain, because an account without a BLS key is never selected. The sentence could say so.
**26.** "The snapshot for consensus in `A` is therefore unavailable" – right, and the same is true for every epoch after a skipped one. It would help readers to have this next to the table.
**27.** "Closure … zero the lamport balance … reducing capitalization by its full balance" and "burn": I lower the capitalization directly. The ticket of SIMD-0357 goes to the incinerator
account instead. If somebody did the same here, the incinerator would have a balance until the end of the block, and a program could see it. The words "reducing capitalization" at the boundary are clear enough, I think.

### What this engine doesn't have

Vote accounts of version 5, schedules of commissions (SIMD-0701 and later) and the location (SIMD-0674). As the text says for such formats: the single commission rates are
published, the location is zero. No rule for choosing from a schedule is built, because there is no format that has one.


## 3. Tests

The crate `/work/fang/stakes-tests`. `cargo test --locked`, about two minutes without compiling. The proposal is in it a second time, written from the text alone and without the engine's code
(`src/text.rs`): selection, signer indices, every byte of the account. After **every** start of an epoch of **every** chain the engine's accounts are compared with that, byte by byte, and so
are the balances, the minted and burned lamports, the capitalization (counted again from all accounts), the leader schedule and the signer list.

| File | Tests | What |
|---|---|---|
| `tests/epochs.rs` | 25 | the feature from the genesis on, and switched on in epoch 1, 5 and 30, also together with what it needs and by a jump; up to epoch 109; jumps over 1 to 76 epochs; accounts funded before with too little, exactly enough and too much; transfers to published, expired and future addresses; another owner or other data at the address; shared identities and BLS keys, invalid keys, no key, nobody with a key, equal stakes, more than 2,000 validators; every field; the same start of an epoch made twice, and earlier and later, on four forks; commissions to these addresses; short epochs first; chains by chance |
| `tests/snapshots.rs` | 27 | a snapshot in the first, a middle and the last slot of each of twelve epochs, full and incremental, loaded, compared, and both chains run on side by side; after jumps and a warp; then the damaged ones: account missing, other owner, every field of the header and of an entry, the padding, the length, the order, the sum, the signer indices, another epoch, fewer and more entries; the snapshot's own copy missing or wrong in every field; a state that can't be; the minimizer |
| `tests/transactions.rs` | 3 | a program that flips bytes, takes and gives lamports, changes owner and length, and reads; the system program without a signature; withdrawals from a vote account; at published, expired and future addresses, in the first and in the last block of an epoch. Only giving and reading work |
| `tests/conditions.rs` | 6 | seven wrong offsets, in the genesis and at an activation; Alpenglow or the ticket missing; all three at once or one after the other; the genesis helpers |
| `tests/formats.rs` | 3 | vote accounts in the formats 1.14.11, 3 and 4 with any numbers; 20,000 accounts of any bytes, to see that the reader never panics |
| `tests/ways.rs` | 2 | 24 chains without the feature against `tests/before.txt`, which the untouched engine has written; 24 chains with it; both in five ways of the engine, each in a process of its own. These chains have real footers with signed certificates, so the vote accounts change in every block |

All 66 pass. I ran `epochs`, `snapshots`, `transactions` and `conditions` also with the engine's own table of accounts (`STAKES_WAY=flat`) and with everything remembered and compared
(`RSX_FOOTER=1 RSX_VOTES=63`; there without three of the parts with damaged entries, `entry_fields_1` to `_3`, which take too long that way). In `ways` the engine changed about 1,400 remembered vote accounts and compared about 7,900 of them with the usual way, with no difference.

**Do the tests find mistakes?** I built 14 mistakes into a copy of the engine, one after the other: nine epochs kept instead of eight, closure without the check of the owner, the excess burned,
publication after the payments, two fields swapped, only one account closed after a jump, nothing in the genesis, a missing old account not noticed, the stake history read by index, the snapshot's copy not
compared, the identities not compared, signer indices not checked, the accounts not used at all when loading, the offset not checked. The tests found 13. For the 14th (the identities) there was none; I wrote it, and it finds it.

**The engine's other test crates.** I ran all four with the untouched engine (`64d32cc`) and with the changed one, in copies outside `fang`.
`simd0670` passes with both. In the other three the same ten tests fail with both engines, with the same messages. In three of them (one in each crate) the results that are stored in the crate (`last-tests/tests/before` and others) don't fit
the engine in this box. The other seven are in `last-tests/tests/upgrades.rs`: a program is refused (`InvalidInstructionData`) before its feature is active. I didn't look for the reason. So that the
failures hide nothing, I let both engines write down all results and compared those: 5,233 lines of `loader-tests` (in the stock way), 2,836 lines of `runtime-tests` and the seven files of
`last-tests` are identical.


## 4. Not built, not tested

- **The whole replay program** isn't linked in the box. It compiles (`cargo check --locked` with the three features: no errors). No real blocks of mainnet were replayed.
- **The unit tests in the engine's own crates** can't be built here (`criterion`, `proptest` and `test-case` are not in `vendor`). Two of them make a genesis with all features and another schedule
  offset, which is refused now. I took the feature out of their genesis (`bank/tests.rs` lines 3068 and 8663), unbuilt and untested. Tests with a written-down hash of a chain with all features
  (for example `bank/tests.rs` lines 5566–5581 and 5893) need new numbers, as after every new feature.
- **Starting from the folders of a stopped validator** uses the same function as the archives, but only archives were tested.
- **The replay program's own start** (`replay/src/start.rs`) builds a bank from a part of a snapshot, without the loader, so nothing is checked there. It works inside one epoch only (line 74), so it never
  publishes or closes anything either. Transactions of a later epoch that run before the bank of their block exists (feature `overlap`) can therefore not meet a boundary.
- **The thread that computes rewards ahead** (`RSX_VOTES` bit 64) needs the replay program and was not tested.
- **The migration from Tower to Alpenglow with real blocks** was not run. What was run is a boundary at which all three features become active together.
- **Tools** that make a genesis or switch on a feature are not in this folder (see 16).
- **Two forks of a real cluster**, with votes that come from the network, were not run. The forks in the tests are banks in one process.
- **No RPC method or leader schedule source** was changed. The text doesn't ask for it ("does not by itself authorize retiring").


## 5. Found in the existing engine, not caused by this upgrade and not changed

- **Three test crates can't be compiled with `--locked`** (`loader-tests`, `runtime-tests`, `simd0670`): their lock files are older than their dependencies. `loader-tests` and `simd0670` also lack lines in
  `[patch.crates-io]` (`solana-compute-budget`; for `simd0670` also `solana-bpf-loader-program`, `solana-syscalls`, `solana-program-runtime` and `solana-transaction-context`). I added them in my copies only.
  And ten tests of these crates fail without my change, see 3.
- **Epochs without blocks.** `StakeHistory::get` computes the place of an epoch in the list as if no epoch were missing. After a jump it returns the numbers of another epoch. Stake that has ended can count
  again, and a bank that was loaded from a snapshot then comes to another state than the one that went on running. This happens without the feature, too. The new code doesn't use that function.
- **A snapshot of the first block after a jump over more than one epoch** can't be loaded ("reward epoch delegated stakes must match rewarded epoch"), and one from the epoch right after such a jump can't
  either ("epoch stakes should contain current epoch"). Both without the feature, too.
- **`bank/account_sums.rs` line 213.** The counter of the held bytes can be below zero for a moment when two threads have the same long account. In a build with overflow checks that is a panic, in a normal
  build only an early clean-up. No hash depends on it. It came up because my tests run many chains in one process.
