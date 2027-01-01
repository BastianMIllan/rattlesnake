//! Snapshots of chains with the feature, loaded by a validator that starts from them: it goes on with the same blocks and the same hashes, or it
//! refuses a snapshot whose accounts are damaged, missing, or not what the manifest says.

use {
    solana_account::{AccountSharedData, ReadableAccount, WritableAccount},
    solana_clock::Epoch,
    solana_epoch_schedule::EpochSchedule,
    solana_feature_gate_interface::{self as feature, Feature},
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::epoch_stakes::VersionedEpochStakes,
    solana_signer::Signer,
    stakes_tests::{model::address, *},
};

fn earn_all(chain: &Chain) {
    for (i, v) in Start::default().validators.iter().enumerate() {
        chain.earn(&v.vote, 1_000_000 * (i as u64 + 1));
    }
}
/// Both make the same blocks for more than one window of epochs, and have to agree on everything.
fn go_on(a: &mut Chain, b: &mut Chain, epochs: u64) {
    assert_eq!(a.close(), b.close(), "the loaded bank");
    let last = a.epoch() + epochs;
    while a.epoch() < last {
        for chain in [&mut *a, &mut *b] {
            chain.next();
            let epoch = chain.epoch();
            if chain.slot() % 5 == 0 {
                chain.send(epoch + 1, SOL).unwrap();
                chain.send(epoch, SOL).unwrap();
                earn_all(chain);
            }
        }
        assert_eq!(a.close(), b.close(), "slot {}", a.slot());
        assert_eq!(a.bank.capitalization(), b.bank.capitalization());
        // the next ones are some slots later
        if a.slot() % 32 == 11 {
            for chain in [&mut *a, &mut *b] {
                chain.go_to(chain.slot() + 10);
            }
        }
    }
    assert_eq!(a.accounts().into_iter().collect::<Vec<_>>(), b.accounts().into_iter().collect::<Vec<_>>());
}
fn same_stakes(a: &Chain, b: &Chain) {
    let (a, b) = (a.bank.epoch_stakes_map(), b.bank.epoch_stakes_map());
    assert_eq!(a.len(), b.len());
    for (epoch, x) in a {
        let y = &b[epoch];
        assert_eq!(x.total_stake(), y.total_stake());
        assert_eq!(x.stakes().vote_accounts(), y.stakes().vote_accounts());
        assert_eq!(x.epoch_authorized_voters(), y.epoch_authorized_voters());
        assert_eq!(x.node_id_to_vote_accounts().len(), y.node_id_to_vote_accounts().len());
        for (node, x) in x.node_id_to_vote_accounts().iter() {
            let y = &y.node_id_to_vote_accounts()[node];
            assert_eq!(x.total_stake, y.total_stake);
            let sorted = |list: &[Pubkey]| {
                let mut list = list.to_vec();
                list.sort();
                list
            };
            assert_eq!(sorted(&x.vote_accounts), sorted(&y.vote_accounts));
        }
        let order = |s: &VersionedEpochStakes| s.bls_pubkey_to_rank_map().iter().map(|(i, e)| (i, e.vote_account_pubkey)).collect::<Vec<_>>();
        assert_eq!(order(x), order(y));
    }
}

/// In the first block of an epoch (the rewards are calculated, but not paid yet), in the next ones (they are being paid), in the middle, and in the
/// last block; in the epoch of the activation, before it, while the window fills, and much later; after a jump over some epochs.
#[test]
fn load_and_go_on() {
    for (activation, epoch, slots) in
        [(0, 0, 0), (0, 0, 9), (0, 1, 0), (0, 3, 1), (0, 9, 0), (0, 9, 2), (0, 12, 17), (0, 11, 31), (4, 3, 5), (4, 4, 0), (4, 4, 6), (4, 7, 3), (4, 13, 0)]
    {
        for jump in [0, 2, 9] {
            let start = if activation == 0 { Start::default() } else { Start::never() };
            let mut chain = Chain::new(&start);
            for e in 1..=epoch {
                if e == activation {
                    chain.order(&simd_0676());
                }
                earn_all(&chain);
                chain.stride_to(e);
            }
            earn_all(&chain);
            if jump > 0 {
                let (x, y) = (chain.epoch() + jump - 1, chain.epoch() + 1);
                chain.send(x, SOL).unwrap();
                chain.send(y, SOL).unwrap();
                chain.go_to(chain.first_slot(epoch + jump));
                // not in the epoch right after the gap, see `after_a_jump`
                chain.stride_to(epoch + jump + 1);
            }
            for _ in 0..slots {
                chain.next();
            }
            let (config, full) = chain.full();
            let mut loaded = chain.load(&config, &full, None).unwrap_or_else(|e| panic!("{activation} {epoch} {slots} {jump}: {e}"));
            assert_eq!(loaded.is_active(), chain.is_active());
            same_stakes(&chain, &loaded);
            go_on(&mut chain, &mut loaded, 2);
        }
    }
}

/// In the first epoch after a gap the engine refuses every snapshot: the manifest has to have the stakes of this epoch, which would have been
/// captured in the one that was skipped. (In its first blocks another check is before that one.) This is so without SIMD-0676 as well, and stays so.
#[test]
fn after_a_jump() {
    for start in [Start::default(), Start::never()] {
        for slots in 0..4 {
            let mut chain = Chain::new(&start);
            chain.stride_to(3);
            chain.go_to(chain.first_slot(5));
            for _ in 0..slots {
                chain.next();
            }
            let (config, full) = chain.full();
            let why = if slots == 0 { "reward epoch delegated stakes must match rewarded epoch" } else { "stakes not found for epoch 5" };
            match chain.load(&config, &full, None) {
                Ok(_) => panic!("loaded"),
                Err(e) => assert!(e.contains(why), "{slots}: {e}"),
            }
            chain.stride_to(6);
            let (config, full) = chain.full();
            let mut loaded = chain.load(&config, &full, None).unwrap();
            go_on(&mut chain, &mut loaded, 1);
        }
    }
}

/// A full snapshot and an incremental one, with epochs between them that publish, close and receive transfers. What counts is the state after both.
#[test]
fn incremental() {
    for (base, epochs, slots) in [(2, 1, 0), (9, 1, 0), (9, 3, 4), (9, 10, 1), (0, 0, 5)] {
        let mut chain = Chain::new(&Start::default());
        chain.stride_to(base);
        let config = chain.config();
        let full = chain.full_in(&config);
        let slot = chain.slot();
        for epoch in base + 1..=base + epochs {
            chain.next();
            earn_all(&chain);
            chain.send(epoch.saturating_sub(4), SOL).unwrap();
            chain.send(epoch, SOL).unwrap();
            chain.stride_to(epoch);
        }
        for _ in 0..slots {
            chain.next();
        }
        let second = chain.incremental_in(&config, slot);
        let mut loaded = chain.load(&config, &full, Some(&second)).unwrap();
        same_stakes(&chain, &loaded);
        go_on(&mut chain, &mut loaded, 9);
    }
}

/// A snapshot that was reduced to what some blocks need (ledger-tool makes those) still has the accounts, or nobody could load it. What others have
/// sent to addresses without a snapshot is not in it.
#[test]
fn minimized() {
    use {dashmap::DashSet, solana_runtime::snapshot_minimizer::SnapshotMinimizer};
    for (epoch, activation) in [(3, 0), (10, 0), (6, 4)] {
        let mut chain = Chain::new(&if activation == 0 { Start::default() } else { Start::never() });
        for e in 1..=epoch {
            if e == activation {
                chain.order(&simd_0676());
            }
            earn_all(&chain);
            chain.stride_to(e);
        }
        chain.next();
        chain.send(epoch + 1, SOL).unwrap();
        chain.next();
        chain.close();
        chain.bank.squash();
        chain.bank.force_flush_accounts_cache();
        let needed = DashSet::from_iter([chain.payer.pubkey(), key("bag")]);
        SnapshotMinimizer::minimize(&chain.bank, chain.slot(), needed, true);
        chain.there.remove(&(epoch + 1)).unwrap();
        chain.check();
        let (config, full) = chain.full();
        let mut loaded = chain.load(&config, &full, None).unwrap();
        loaded.stride_to(epoch + 9);
    }
}

/// A snapshot of a chain that was loaded from a snapshot, and again.
#[test]
fn again_and_again() {
    let mut chain = Chain::new(&Start::default());
    let mut other = Chain::new(&Start::default());
    for _ in 0..4 {
        for chain in [&mut chain, &mut other] {
            chain.next();
            earn_all(chain);
            chain.stride_to(chain.epoch() + 3);
            chain.next();
        }
        let (config, full) = chain.full();
        chain = chain.load(&config, &full, None).unwrap();
        same_stakes(&chain, &other);
    }
    go_on(&mut chain, &mut other, 2);
}

/// Changes one account of the chain and makes a snapshot that is otherwise right: hash and capitalization belong to it.
fn damaged(epoch_of_snapshot: Epoch, change: impl FnOnce(&Chain)) -> Result<Chain, String> {
    let mut chain = Chain::new(&Start::default());
    for epoch in 1..=epoch_of_snapshot {
        earn_all(&chain);
        chain.stride_to(epoch);
    }
    chain.next();
    chain.checked = false;
    change(&chain);
    let (config, full) = chain.full();
    chain.load(&config, &full, None)
}
/// The same for the data of one account
fn with_data(epoch: Epoch, change: impl FnOnce(&mut Vec<u8>)) -> Result<Chain, String> {
    damaged(10, |chain| {
        let mut account = chain.account(&address(epoch));
        let mut data = account.data().to_vec();
        change(&mut data);
        account.set_data_from_slice(&data);
        chain.store(&address(epoch), &account);
    })
}
fn refused(result: Result<Chain, String>, why: &str) {
    match result {
        Ok(_) => panic!("loaded, in spite of: {why}"),
        Err(e) => {
            println!("{e}");
            assert!(e.contains(why) && !e.starts_with("panic"), "{why}: {e}");
        }
    }
}
fn add(data: &mut [u8], at: usize, n: u64) {
    let x = u64::from_le_bytes(data[at..at + 8].try_into().unwrap());
    data[at..at + 8].copy_from_slice(&x.wrapping_add(n).to_le_bytes());
}

#[test]
fn unchanged_is_fine() {
    with_data(10, |_| ()).unwrap();
}

#[test]
fn missing() {
    // the current epoch, one before, and the oldest one: only the stake history still says that there was one
    for epoch in [10, 9, 6, 5, 3] {
        refused(damaged(10, |chain| chain.store(&address(epoch), &AccountSharedData::default())), "is missing");
    }
    // this one has expired
    damaged(10, |chain| assert_eq!(chain.account(&address(2)).lamports(), 0)).unwrap();
}

#[test]
fn another_owner() {
    for owner in [solana_sdk_ids::system_program::id(), solana_sdk_ids::sysvar::id(), address(10)] {
        let change = |chain: &Chain| {
            let mut account = chain.account(&address(8));
            account.set_owner(owner);
            chain.store(&address(8), &account);
        };
        refused(damaged(10, change), "is missing");
    }
}

#[test]
fn damaged_header() {
    refused(with_data(10, |d| d[0] = 2), "version 2");
    refused(with_data(10, |d| d[0] = 0), "version 0");
    refused(with_data(10, |d| d[8] = 9), "epoch 9 in the header");
    refused(with_data(4, |d| d[8] = 12), "epoch 12 in the header");
    refused(with_data(10, |d| d[24] = 1), "padding of the header");
    refused(with_data(3, |d| d[31] = 1), "padding of the header");
    refused(with_data(10, |d| d[4] = 4), "1272 bytes for 4 entries");
    refused(with_data(10, |d| d[4] = 6), "1272 bytes for 6 entries");
    refused(with_data(10, |d| d[4..8].fill(0xff)), "more than 2000");
    refused(with_data(10, |d| add(d, 16, 1)), "total stake");
    refused(with_data(3, |d| add(d, 16, 1)), "total stake");
}

#[test]
fn damaged_length() {
    refused(with_data(10, |d| d.truncate(0)), "only 0 bytes");
    refused(with_data(10, |d| d.truncate(31)), "only 31 bytes");
    refused(with_data(10, |d| d.truncate(32)), "32 bytes for 5 entries");
    refused(with_data(10, |d| d.push(0)), "1273 bytes for 5 entries");
    refused(with_data(7, |d| d.truncate(32 + 4 * 248)), "for 5 entries");
    refused(
        with_data(7, |d| {
            d.resize(32 + 2_001 * 248, 0);
            d[4..8].copy_from_slice(&2_001u32.to_le_bytes());
        }),
        "more than 2000",
    );
    // a right account without one of the validators
    refused(
        with_data(7, |d| {
            let stake = u64::from_le_bytes(d[32 + 4 * 248 + 64..][..8].try_into().unwrap());
            d.truncate(32 + 4 * 248);
            d[4] = 4;
            add(d, 16, stake.wrapping_neg());
        }),
        "", // the signer indices or the manifest, whatever comes first
    );
}

#[test]
fn damaged_entries() {
    const ENTRY: usize = 32 + 2 * 248;
    for epoch in [10, 6] {
        for at in [86, 95, 244, 247] {
            refused(with_data(epoch, |d| d[ENTRY + at] = 1), "padding of entry 2");
        }
        // the order, and the same one twice
        let swap = |d: &mut Vec<u8>| {
            let (a, b) = d[32..].split_at_mut(248);
            a.swap_with_slice(&mut b[..248]);
        };
        refused(with_data(epoch, swap), "strictly ascending");
        refused(with_data(epoch, |d| d.copy_within(ENTRY..ENTRY + 248, ENTRY + 248)), "strictly ascending");
        // the index
        refused(with_data(epoch, |d| d[ENTRY + 84..ENTRY + 86].fill(0xff)), "signer index 65535");
        refused(with_data(epoch, |d| d[ENTRY + 84] = d[ENTRY + 84].wrapping_add(1)), "signer index");
        // the sum is right, but not the stake
        let more = |d: &mut Vec<u8>| {
            add(d, ENTRY + 64, 1);
            add(d, 16, 1);
        };
        refused(with_data(epoch, more), "but in the manifest");
        // a sum that doesn't fit
        let too_much = |d: &mut Vec<u8>| {
            let rest = u64::from_le_bytes(d[ENTRY + 64..ENTRY + 72].try_into().unwrap());
            d[ENTRY + 64..ENTRY + 72].fill(0xff);
            add(d, 16, u64::MAX - rest);
        };
        refused(with_data(epoch, too_much), "total stake");
        // everything else that the manifest has as well: identity, counter, commissions, key, pending rewards, tuple, collectors, location
        for at in [32, 72, 80, 82, 144, 152, 160, 168, 200, 232] {
            refused(with_data(epoch, |d| d[ENTRY + at] ^= 1), "but in the manifest");
        }
        let another_key = |d: &mut Vec<u8>| d[ENTRY + 96..ENTRY + 144].copy_from_slice(&bls_key("nobody's"));
        // the sorting by stake is the same with another key
        refused(with_data(epoch, another_key), "but in the manifest");
    }
}

/// The manifest has the stakes of the next epoch and of four before it, so for the three oldest accounts there is nothing to compare them with. They
/// are still checked on their own. A change that keeps them in order is not found here, only by the hash of the snapshot.
#[test]
fn older_than_the_manifest() {
    for epoch in [3, 5] {
        with_data(epoch, |d| d[32 + 80] ^= 1).unwrap();
        refused(with_data(epoch, |d| d[32 + 84] ^= 1), "signer index");
    }
}

/// The balance is not part of any check, and neither are lamports at other addresses.
#[test]
fn balances() {
    let change = |chain: &Chain| {
        let mut account = chain.account(&address(9));
        account.set_lamports(1);
        chain.store(&address(9), &account);
        for epoch in [2, 11, 12] {
            chain.store(&address(epoch), &AccountSharedData::new(SOL, 0, &solana_sdk_ids::system_program::id()));
        }
    };
    damaged(10, change).unwrap();
}

/// The accounts are right, and the manifest is not.
#[test]
fn damaged_manifest() {
    let chain = || {
        let mut chain = Chain::new(&Start::default());
        chain.stride_to(10);
        chain.next();
        chain
    };
    let reload = |change: &dyn Fn(&mut solana_runtime::bank::Bank)| {
        let mut chain = chain();
        let (config, full) = chain.full();
        let mut second = chain.load_and(&config, &full, None, |bank| change(bank)).unwrap();
        let (config, full) = second.full();
        second.load(&config, &full, None)
    };
    reload(&|_| ()).unwrap();
    for epoch in [11, 10, 8] {
        let total = |bank: &mut solana_runtime::bank::Bank| {
            let mut stakes = bank.epoch_stakes(epoch).unwrap().clone();
            stakes.set_total_stake(stakes.total_stake() + 1);
            bank.set_epoch_stakes_for_test(epoch, stakes);
        };
        refused(reload(&total), "total stake");
        // the stakes of another epoch in its place
        let other = |bank: &mut solana_runtime::bank::Bank| {
            let stakes = bank.epoch_stakes(epoch - 1).unwrap().clone();
            bank.set_epoch_stakes_for_test(epoch, stakes);
        };
        refused(reload(&other), &format!("were captured in epoch {}", epoch - 2));
    }
}

/// The feature is active in the snapshot, and the chain is one that can't have it.
#[test]
fn rejected_schedule() {
    let active = |start: Start| {
        let mut chain = Chain::new(&start);
        chain.stride_to(2);
        chain.next();
        chain.checked = false;
        let lamports = Rent::default().minimum_balance(Feature::size_of());
        let activated_at = Some(chain.first_slot(2));
        chain.store(&simd_0676(), &feature::create_account(&Feature { activated_at }, lamports));
        let (config, full) = chain.full();
        chain.load(&config, &full, None)
    };
    refused(active(Start { schedule: EpochSchedule::custom(32, 64, false), ..Start::never() }), "leader_schedule_slot_offset is 64");
    refused(active(Start { schedule: EpochSchedule::custom(32, 16, false), ..Start::never() }), "leader_schedule_slot_offset is 16");
    refused(active(Start { alpenglow: false, ..Start::never() }), "Alpenglow");
    // a chain that says it is active, but has never published
    refused(active(Start::never()), "is missing");
    // without the feature every schedule is as good as before
    for offset in [16, 64] {
        let mut chain = Chain::new(&Start { schedule: EpochSchedule::custom(32, offset, false), ..Start::never() });
        chain.stride_to(2);
        let (config, full) = chain.full();
        chain.load(&config, &full, None).unwrap();
    }
}
