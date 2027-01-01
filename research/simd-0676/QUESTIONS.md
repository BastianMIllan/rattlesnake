# SIMD-0676: places where the text leaves a choice

As of 1 January 2027, for the text of [23 December 2026](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0676-on-chain-epoch-stakes.md).

We found these places by building the proposal three times from its text, comparing the three engines block by block, and writing its rules down in Lean. "Shown" says what a [test chain](chains/CHAINS.md) really showed. "Prototype" is the author's own code in a fork of Agave ([4049709](https://github.com/sam0x17/agave/commit/4049709d0067b38ac50a9f87f94b507cf346453d), 14 December 2026). We read it and didn't run it, and there may be a newer version.

The proposal isn't active on any network, so nothing here is a fault of a running one. And it may well be that the text settles a point and we have missed the sentence.

## Can matter on a live network

1. **At a boundary, what comes first: writing and closing the accounts, or paying the commissions?**
   SIMD-0232 lets a validator name a collector for its commission, and that can be the address of a later epoch stakes account, if somebody has put money there first. The text says which vote state is copied ("before sweeping pending delegator rewards or distributing inflation rewards at this boundary"), but not whether the accounts themselves are written and closed before or after the commissions are paid.
   - An account that expires at this boundary. Closed first: the commission makes a new system account that stays, if it is enough to be rent-exempt. Paid first: the commission is burned, because the address still has another owner, and nothing stays.
   - An account that is published at this boundary, at an address with money in it. Published first: the commission is burned. Paid first: it stays. The balances differ if the money and the commission together are more than the rent-exempt minimum.
   - Shown: all three engines publish and close first. In o028 and o125 the commission lies at the address of the closed account afterwards. In o022 the balance alone doesn't show the order, as the commission is smaller than the rent-exempt minimum, but the block's list of rewards does: the commission isn't in it ([recordings](lean/recordings.tar.xz)).
   - Prototype: the other way round. `process_new_epoch` calls `begin_partitioned_rewards`, and `update_on_chain_epoch_stakes` comes after it. That's also the order that seemed nearest to the text when we wrote the rules in Lean (`rewardsFirst`), so here our three engines differ from our own first reading, too.
   - Either sentence would settle it: "Steps 1 to 3 are complete before any inflation commission of this boundary is paid", or "Steps 1 to 3 follow the payment of the inflation commissions of this boundary".

2. **How many epochs of stakes must a snapshot's manifest hold, and what if one is missing?**
   The text keeps eight accounts and names no number for the manifest. It says "clients MUST rebuild the corresponding cache fields" from a published account, and also "reject a snapshot lacking a required input from either source". The account lacks some of what the cache has today, for example the authorized voters.
   - Shown (o088, o089, o090, o115, o129), with the stakes of one epoch taken out of the manifest: in the last versions one engine rebuilds them from the account and goes on, and the other two refuse the snapshot. From the text alone none of them rebuilt anything. DeepSeek began to after we had asked it about o090.
   - Agave's manifest has five epochs today. Our engines write five as well, DeepSeek's eight once it has been loaded from a snapshot. All three load a snapshot in which older accounts have no stakes in the manifest (o103, o130).
   - Prototype: it keeps eight epochs while the feature is active, and refuses a snapshot if an account is there and the manifest has no stakes for it (`MissingLegacy`). If we read that rightly, it wouldn't load a snapshot of a client that goes on writing five, as soon as there are more than five accounts.

## Matters on a test network that starts with the feature

3. **The feature is on in the genesis block. Is `epoch_stakes(0)` published?**
   "On the first block of each epoch `E` after activation" and the sentence that "`epoch_stakes(0)` must not be treated as epoch zero's input" speak for it. "Let `A` be the first epoch boundary at which this feature publishes snapshots" speaks against it, if genesis isn't a boundary.
   - Shown (o001): all three engines publish it in slot 0.
   - Prototype: the first account is that of epoch 1. A comment in `restore_epoch_stakes` says so: "The first publication is at the first actual epoch boundary, even when the feature starts active."
   - So the accounts would differ from the first block on.

4. **May a genesis file contain accounts of this owner?**
   If so: are they closed when their epoch expires, and are they written anew when it is published? "Only the runtime creates and closes the epoch stakes accounts" can be read as a no.
   - Shown, closing: the last versions of all three engines close such an account. In the first versions each of the three left one in at least one chain (o052, o053 and o057 from the genesis file, o069 from a snapshot), with other state hashes.
   - Shown, publishing (o061, o063): with the right data there already and the account marked as executable, two engines clear that mark and one keeps it, in the last versions (in the first ones, one cleared it and two kept it). The state hashes differ.
   - Prototype: when an epoch is published, an account of this owner at its address is left as it is. When such an account expires, it is closed only if its epoch is one of the eight up to the epoch of the last block. After a longer gap it stays.
   - One sentence would settle it: "Genesis MUST NOT contain accounts owned by the epoch stakes owner address."
