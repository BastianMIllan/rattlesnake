//! Chains with the feature: what is published, funded and closed. [`stakes_tests::Chain`] compares everything in every block, so most of these
//! tests only have to bring the chain into the right places.

use {
    solana_account::{AccountSharedData, ReadableAccount},
    solana_epoch_schedule::EpochSchedule,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::bank::Bank,
    stakes_tests::{model::address, *},
    std::collections::BTreeMap,
};

fn votes(start: &Start) -> Vec<Pubkey> {
    start.validators.iter().map(|v| v.vote).collect()
}
fn earn_all(chain: &Chain, votes: &[Pubkey]) {
    for (i, vote) in votes.iter().enumerate() {
        chain.earn(vote, 1_000_000 * (i as u64 + 1));
    }
}
fn epochs(chain: &Chain) -> Vec<u64> {
    chain.there.keys().copied().collect()
}
fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}
/// An account with five validators needs that much
fn minimum() -> u64 {
    Rent::default().minimum_balance(32 + 5 * 248)
}
/// A vote account needs that much to be admitted once
fn enough() -> u64 {
    Chain::new(&Start::default()).bank.minimum_vote_account_balance_for_vat()
}

/// From the genesis block on, block after block, with rewards, for more epochs than are kept.
#[test]
fn from_genesis() {
    let start = Start::default();
    let mut chain = Chain::new(&start);
    assert_eq!(epochs(&chain), [0], "the genesis block is the first one of epoch 0");
    while chain.epoch() < 12 {
        if chain.slot() % 7 == 3 {
            earn_all(&chain, &votes(&start));
        }
        chain.next();
    }
    assert_eq!(epochs(&chain), (5..=12).collect::<Vec<_>>());

    // the example of the text, with the numbers of this chain: what was earned during epoch 10 is the difference of 11 and 10
    let lamports = |epoch: u64, i: usize| u64_at(chain.account(&address(epoch)).data(), 32 + i * 248 + 72);
    let of = |vote: &Pubkey| {
        let data = chain.account(&address(11)).data().to_vec();
        (0..5).find(|i| &data[32 + i * 248..][..32] == vote.as_ref()).unwrap()
    };
    let times = (10 * SLOTS..11 * SLOTS).filter(|slot| slot % 7 == 3).count() as u64;
    for (i, vote) in votes(&start).iter().enumerate() {
        assert_eq!(lamports(11, of(vote)) - lamports(10, of(vote)), times * 1_000_000 * (i as u64 + 1));
    }
}

/// Ordered in epoch 2: the first snapshot is the one of epoch 3, and nothing is there for the epochs before.
#[test]
fn activation_later() {
    let start = Start::never();
    let mut chain = Chain::new(&start);
    chain.stride_to(2);
    earn_all(&chain, &votes(&start));
    chain.order(&simd_0676());
    chain.next();
    assert!(!chain.is_active() && chain.there.is_empty());
    chain.stride_to(3);
    assert!(chain.is_active());
    assert_eq!(epochs(&chain), [3]);
    for epoch in 4..14 {
        earn_all(&chain, &votes(&start));
        chain.stride_to(epoch);
        assert_eq!(epochs(&chain), (3.max(epoch.saturating_sub(7))..=epoch).collect::<Vec<_>>());
    }
}

/// Alpenglow and this feature arrive at the same boundary, on a chain that has voted with transactions until then; or Alpenglow comes earlier.
#[test]
fn activation_with_alpenglow() {
    for earlier in [0, 2] {
        let start = Start { alpenglow: false, ..Start::never() };
        let mut chain = Chain::new(&start);
        chain.stride_to(1);
        earn_all(&chain, &votes(&start));
        chain.order(&agave_feature_set::alpenglow::id());
        if earlier > 0 {
            chain.stride_to(1 + earlier);
        }
        chain.order(&simd_0676());
        let first = chain.epoch() + 1;
        chain.stride_to(first);
        assert!(chain.is_active() && chain.bank.feature_set.is_active(&agave_feature_set::alpenglow::id()));
        for epoch in first + 1..first + 10 {
            earn_all(&chain, &votes(&start));
            chain.stride_to(epoch);
        }
        assert_eq!(epochs(&chain).len(), 8);
    }
}

/// Lamports that were there before: too little, one lamport less than enough, exactly enough, one more, far too much. The runtime adds only what is
/// missing. The other chain gets the same lamports somewhere else, so there the runtime pays all of it.
#[test]
fn funded_beforehand() {
    let least = Rent::default().minimum_balance(0);
    for lamports in [least, minimum() - 1, minimum(), minimum() + 1, 10 * SOL] {
        let mut chain = Chain::new(&Start::default());
        let mut other = Chain::new(&Start::default());
        chain.stride_to(1);
        other.stride_to(1);
        chain.send(2, lamports).unwrap();
        // two epochs ahead, in two parts
        chain.send(3, least).unwrap();
        chain.send(3, lamports).unwrap();
        for lamports in [lamports, least, lamports] {
            let transfer = solana_system_interface::instruction::transfer(&other.payer.pubkey(), &key("somewhere else"), lamports);
            other.run(&[transfer], &[]).unwrap();
        }
        chain.stride_to(2);
        other.stride_to(2);
        assert_eq!(chain.account(&address(2)).lamports(), lamports.max(minimum()));
        let saved = lamports.min(minimum());
        assert_eq!(other.bank.capitalization() - chain.bank.capitalization(), saved, "{lamports}");
        chain.stride_to(3);
        other.stride_to(3);
        assert_eq!(chain.account(&address(3)).lamports(), (least + lamports).max(minimum()));
        // the rewards of an epoch depend on the capitalization, so this can only be seen in a chain without rewards, as this one
        assert_eq!(other.bank.capitalization() - chain.bank.capitalization(), saved + (least + lamports).min(minimum()));
        // all of it is burned in the end
        chain.stride_to(11);
        other.stride_to(11);
        assert_eq!(chain.account(&address(2)), Default::default());
        assert_eq!(other.bank.capitalization() - chain.bank.capitalization(), 2 * lamports + least, "what users sent is gone");
    }
}

/// Transfers to the addresses of the current snapshot, of older ones, of the one that expires next, of expired ones, and of epochs to come.
#[test]
fn transfers() {
    let mut chain = Chain::new(&Start::default());
    chain.stride_to(9);
    assert_eq!(epochs(&chain), (2..=9).collect::<Vec<_>>());
    for epoch in [9, 6, 2, 1, 0, 10, 11, 12] {
        let before = chain.account(&address(epoch));
        chain.send(epoch, SOL + epoch).unwrap();
        assert_eq!(chain.account(&address(epoch)).data(), before.data());
        assert_eq!(chain.account(&address(epoch)).owner(), if epoch < 2 || epoch > 9 { &solana_sdk_ids::system_program::ID } else { before.owner() });
    }
    chain.send(9, 1).unwrap();
    // too little for an account that is new
    chain.send(1_000, 5).unwrap_err();
    let burned = chain.account(&address(2)).lamports();
    chain.stride_to(10);
    assert_eq!(chain.account(&address(2)).lamports(), 0);
    assert!(burned > SOL);
    assert_eq!(chain.account(&address(10)).lamports(), SOL + 10);
    // the address of 2 has expired a moment ago, and somebody sends again
    chain.send(2, 3 * SOL).unwrap();
    // the placeholders at the addresses of 0, 1 and 2 stay for as long as the chain runs, and are no snapshots
    chain.stride_to(22);
    assert_eq!(chain.there.iter().filter(|(_, there)| matches!(there, There::Placeholder(_))).map(|x| *x.0).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(epochs(&chain), [0, 1, 2, 15, 16, 17, 18, 19, 20, 21, 22]);
}

/// Epochs without blocks: there is no snapshot of them, the others close as if they had been there, and lamports that wait there stay.
#[test]
fn jumps() {
    for jump in [2, 3, 7, 8, 9, 15, 16, 40] {
        for before in [0, 3, 9] {
            let mut chain = Chain::new(&Start::default());
            chain.stride_to(before);
            let from = chain.epoch();
            let to = from + jump;
            for epoch in [from + 1, to - 1, to, to + 1] {
                chain.send(epoch, SOL).unwrap();
            }
            chain.next();
            // not in the first slot of the epoch
            chain.go_to(chain.first_slot(to) + jump % 5);
            let published: Vec<_> = chain.there.iter().filter(|(_, t)| matches!(t, There::Published { .. })).map(|x| *x.0).collect();
            let wanted: Vec<_> = (0..=from).chain([to]).filter(|e| *e + 7 >= to).collect();
            assert_eq!(published, wanted, "from {from} to {to}");
            // and once more, so that the gap itself leaves the window
            chain.next();
            chain.stride_to(to + 2);
            chain.go_to(chain.first_slot(to + 2 + jump));
            chain.stride_to(to + 2 + jump + 9);
            // those at from + 1 and to - 1 are the same one if only one epoch was skipped
            assert_eq!(chain.there.len(), 8 + if jump == 2 { 1 } else { 2 });
        }
    }
}

/// Validators that share an identity or a BLS key or have none, equal stakes, strange commissions, other collectors, pending rewards, a history
/// with an offset, old formats, too little for the ticket.
#[test]
fn all_kinds_of_validators() {
    let v = |i: usize, stake: u64| Validator::new(i, stake * SOL);
    let point = |f: &dyn Fn(&mut [u8; 48])| {
        let mut key = bls_key("bls 1");
        f(&mut key);
        key
    };
    let mut infinity = [0; 48];
    infinity[0] = 0xc0;
    let mut validators = vec![
        // the same stake, so that the keys decide
        v(0, 5_000),
        v(1, 5_000),
        v(2, 5_000),
        v(3, 5_000),
        // the same identity, one of them with the highest stake of all
        v(4, 90_000).with(|s| s.node_pubkey = key("shared")),
        v(5, 7).with(|s| s.node_pubkey = key("shared")),
        // the same BLS key three times
        v(6, 80_000).with(|s| s.bls_pubkey_compressed = Some(bls_key("shared bls"))),
        v(7, 6_000).with(|s| s.bls_pubkey_compressed = Some(bls_key("shared bls"))),
        v(8, 6_000).with(|s| s.bls_pubkey_compressed = Some(bls_key("shared bls"))),
        // no key: not admitted at all
        v(9, 70_000).with(|s| s.bls_pubkey_compressed = None),
        // keys that are no keys: admitted, but without an index. Zeros, no point, a point outside of the subgroup or none, infinity
        v(10, 60_000).with(|s| s.bls_pubkey_compressed = Some([0; 48])),
        v(11, 50_000).with(|s| s.bls_pubkey_compressed = Some([0xff; 48])),
        v(12, 40_000).with(|s| s.bls_pubkey_compressed = Some(point(&|k| k[47] ^= 1))),
        v(13, 30_000).with(|s| s.bls_pubkey_compressed = Some(infinity)),
        // the same identity as one without a good key, which doesn't count as the second one
        v(14, 20_000).with(|s| s.node_pubkey = key("half shared")),
        v(15, 10_000).with(|s| {
            s.node_pubkey = key("half shared");
            s.bls_pubkey_compressed = Some([0; 48]);
        }),
        // every commission is possible, also nonsense
        v(16, 9_000).with(|s| (s.inflation_rewards_commission_bps, s.block_revenue_commission_bps) = (u16::MAX, 10_001)),
        v(17, 8_000).with(|s| (s.inflation_rewards_commission_bps, s.block_revenue_commission_bps) = (0, 0)),
        v(18, 7_000).with(|s| (s.inflation_rewards_collector, s.block_revenue_collector) = (key("first collector"), key("second collector"))),
        v(19, 6_500).with(|s| s.pending_delegator_rewards = 123_456_789),
        // the history of a chain that has changed its counter, and the entry that separates both
        v(20, 6_400).with(|s| s.epoch_credits = vec![(0, 70_000, 0), (u64::MAX, u64::MAX, u64::MAX)]),
        v(21, 6_300).with(|s| s.epoch_credits = vec![(0, 7, 5)]),
        v(22, 6_200).with(|s| s.epoch_credits = vec![(0, 5, 7)]),
        // the old formats have no BLS key
        v(23, 6_100),
        v(24, 6_050),
        // a balance that is just enough for the first ticket, then no more
        v(25, 6_000),
        v(26, 6_000),
        // no stake
        v(27, 0),
        // its balance is enough, but not without the rewards that belong to others; and the same with just enough
        v(28, 6_000).with(|s| s.pending_delegator_rewards = 10),
        v(29, 6_000).with(|s| s.pending_delegator_rewards = 10),
    ];
    validators[23].format = 3;
    validators[24].format = 1;
    validators[25].lamports = enough();
    validators[26].lamports = enough() - 1;
    validators[28].lamports = enough() + 9;
    validators[29].lamports = enough() + 10;
    let start = Start { validators, ..Start::default() };
    let mut chain = Chain::new(&start);
    let indices = |chain: &Chain, epoch: u64| -> BTreeMap<Pubkey, u16> {
        let account = chain.account(&address(epoch));
        let entries = account.data()[32..].chunks(248);
        entries.map(|e| (Pubkey::try_from(&e[..32]).unwrap(), u16::from_le_bytes([e[84], e[85]]))).collect()
    };
    let first = indices(&chain, 0);
    let index = |i: usize| first.get(&Validator::new(i, 0).vote).copied();
    for none in [9, 23, 24, 26, 27, 28] {
        assert_eq!(index(none), None, "validator {none} is admitted");
    }
    for out in [4, 5, 6, 7, 8, 10, 11, 12, 13, 15] {
        assert_eq!(index(out), Some(u16::MAX), "validator {out}");
    }
    assert!(index(25).is_some() && index(29).is_some());
    assert_eq!(index(14), Some(0), "the highest stake of those who are left");
    assert_eq!(index(16), Some(1));
    let mut equal: Vec<_> = (0..4).map(|i| (bls_key(&format!("bls {i}")), index(i).unwrap())).collect();
    equal.sort();
    assert!(equal.windows(2).all(|w| w[0].1 + 1 == w[1].1), "{equal:?}");

    for epoch in 1..11 {
        for (i, v) in start.validators.iter().enumerate() {
            if v.format == 4 && i != 20 && i % 3 != 0 {
                chain.earn(&v.vote, 1_000 * i as u64);
            }
        }
        // some change while the chain runs
        let v = |i: usize| start.validators[i].vote;
        match epoch {
            2 => chain.vote(&v(5), |s| s.node_pubkey = key("its own")),
            3 => chain.vote(&v(6), |s| s.bls_pubkey_compressed = Some(bls_key("another one"))),
            4 => chain.vote(&v(0), |s| s.inflation_rewards_commission_bps = 10_000),
            5 => chain.vote(&v(18), |s| s.inflation_rewards_collector = key("third collector")),
            6 => chain.store(&v(3), &AccountSharedData::new(0, 0, &solana_sdk_ids::vote::id())), // closed
            7 => chain.vote(&v(1), |s| s.pending_delegator_rewards = 1),
            _ => {}
        }
        chain.stride_to(epoch);
    }
}

/// Nobody is admitted, nobody has a good BLS key: snapshots without entries or without an index.
#[test]
fn nobody() {
    // they can pay for an epoch or two, and then nobody has enough
    let mut validators: Vec<_> = (0..3).map(|i| Validator::new(i, 1_000 * SOL)).collect();
    validators.iter_mut().for_each(|v| v.lamports = enough());
    let mut chain = Chain::new(&Start { validators, ..Start::default() });
    while chain.account(&address(chain.epoch())).data().len() == 32 + 3 * 248 {
        assert!(chain.epoch() < 4);
        chain.stride_to(chain.epoch() + 1);
    }
    let account = chain.account(&address(chain.epoch()));
    assert_eq!(account.data(), [&1u32.to_le_bytes()[..], &[0; 4], &chain.epoch().to_le_bytes(), &[0; 16]].concat());
    assert_eq!(account.lamports(), Rent::default().minimum_balance(32));

    let validators = (0..3).map(|i| Validator::new(i, 1_000 * SOL).with(|s| s.bls_pubkey_compressed = Some([7; 48]))).collect();
    let chain = Chain::new(&Start { validators, ..Start::default() });
    let account = chain.account(&address(0));
    assert_eq!(account.data().len(), 32 + 3 * 248);
    assert!(account.data()[32..].chunks(248).all(|e| e[84..86] == [0xff; 2]));
}

/// The stakes of the snapshot are those of the boundary, with stake that is just arriving or leaving.
#[test]
fn stake_that_moves() {
    let start = Start::default();
    let votes = votes(&start);
    let mut chain = Chain::new(&start);
    for epoch in 1..12 {
        let voter = &votes[epoch as usize % 5];
        chain.store(&key(&format!("more {epoch}")), &stake_account_since(voter, 700 * SOL * epoch, epoch - 1));
        if epoch == 4 {
            let mut account = chain.account(&key("stake 2"));
            let mut state: solana_stake_interface::state::StakeStateV2 = bincode::deserialize(account.data()).unwrap();
            if let solana_stake_interface::state::StakeStateV2::Stake(_, stake, _) = &mut state {
                stake.delegation.deactivation_epoch = 3;
            }
            use solana_account::WritableAccount;
            let bytes = bincode::serialize(&state).unwrap();
            account.data_as_mut_slice()[..bytes.len()].copy_from_slice(&bytes);
            chain.store(&key("stake 2"), &account);
        }
        earn_all(&chain, &votes);
        chain.stride_to(epoch);
        // the same as what consensus uses in the next epoch
        let data = chain.account(&address(epoch)).data().to_vec();
        let used = chain.bank.epoch_vote_accounts(epoch + 1).unwrap();
        assert_eq!(data.len(), 32 + used.len() * 248);
        for e in data[32..].chunks(248) {
            let (stake, account) = &used[&Pubkey::try_from(&e[..32]).unwrap()];
            assert_eq!(u64_at(e, 64), *stake);
            assert_eq!(&e[32..64], account.node_pubkey().as_ref());
        }
    }
}

/// Short epochs at the beginning of a chain: the stakes of an epoch are still those of the boundary before it.
#[test]
fn warmup_epochs() {
    let start = Start { schedule: EpochSchedule::custom(512, 512, true), ..Start::default() };
    let mut chain = Chain::new(&start);
    assert_eq!(chain.first_slot(1), 32);
    for epoch in 1..13 {
        earn_all(&chain, &votes(&start));
        chain.stride_to(epoch);
    }
    assert_eq!(chain.first_slot(13) - chain.first_slot(12), 512);
}

/// More validators than are admitted: 2,000 entries, and those who have as little stake as the first one that is too much are out.
#[test]
fn the_limit() {
    let validators = (0..2_040).map(|i| Validator::new(i, if i < 1_990 { 1_000 * SOL + i as u64 % 50 } else { 500 * SOL - (i as u64 - 1_990) / 9 })).collect();
    let mut chain = Chain::new(&Start { validators, ..Start::default() });
    let data = chain.account(&address(0)).data().to_vec();
    // 1990 to 1998 have the same stake, 1999 to 2007 as well, and 2000 is the first one that is too much
    assert_eq!(data.len(), 32 + 1_999 * 248);
    chain.stride_to(2);

    let validators = (0..2_040).map(|i| Validator::new(i, 1_000 * SOL + i as u64)).collect();
    let chain = Chain::new(&Start { validators, ..Start::default() });
    let account = chain.account(&address(0));
    assert_eq!(account.data().len(), 496_032);
    assert_eq!(account.lamports() * 8, chain.bank.rent_collector().rent.minimum_balance(496_032) * 8);
}

/// How long the first block of an epoch takes with 2,000 validators, and the loading of a snapshot with eight full accounts. Not a check, only numbers:
/// cargo test --test chains -- --ignored --nocapture time
#[test]
#[ignore]
fn time() {
    let validators: Vec<_> = (0..2_000).map(|i| Validator::new(i, 1_000 * SOL + i as u64)).collect();
    for published_from_genesis in [false, true] {
        let mut chain = Chain::new_unchecked(&Start { validators: validators.clone(), published_from_genesis, ..Start::default() });
        for epoch in 1..9 {
            chain.close();
            let first = chain.first_slot(epoch);
            let start = std::time::Instant::now();
            let bank = Bank::new_from_parent(chain.bank.clone(), *chain.bank.leader(), first);
            println!("with the feature: {published_from_genesis}, epoch {epoch}: {:?}", start.elapsed());
            drop(bank);
            chain.go_to(first);
        }
        let (config, full) = chain.full();
        let start = std::time::Instant::now();
        chain.load(&config, &full, None).unwrap();
        println!("with the feature: {published_from_genesis}, loading: {:?}", start.elapsed());
    }
}

/// The collector of a validator is the address of a snapshot. Only an account of the system program can receive rewards, so a published address
/// gets nothing, and one that is still free gets them like any other.
#[test]
fn collectors() {
    for (from_now, name) in [(0i64, "published before the payment"), (1, "a later one"), (-3, "one that is there"), (-8, "expires at this boundary")] {
        let mut start = Start::default();
        // all of its rewards go to the collector
        start.validators[4].state.inflation_rewards_commission_bps = 10_000;
        let votes = votes(&start);
        let mut chain = Chain::new(&start);
        chain.stride_to(9);
        let target = (10 + from_now) as u64;
        chain.vote(&votes[4], |s| s.inflation_rewards_collector = address(target));
        chain.vote(&votes[4], |s| earn(s, 9, 5 * SOL));
        chain.checked = false;
        chain.next();
        let before = chain.account(&address(target)).lamports();
        chain.stride_to(10);
        let after = chain.account(&address(target));
        println!("{name}: {before} -> {} {}", after.lamports(), after.owner());
        chain.check_capitalization();
        match from_now {
            0 => assert_eq!((after.lamports(), *after.owner()), (minimum(), model::owner())),
            1 => assert_eq!((after.lamports(), *after.owner()), (5 * SOL, solana_sdk_ids::system_program::id())),
            -3 => assert_eq!((after.lamports(), *after.owner()), (before, model::owner())),
            // it is closed first, and then it is an address like any other
            _ => assert_eq!((after.lamports(), *after.owner()), (5 * SOL, solana_sdk_ids::system_program::id())),
        }
    }
}

/// The same blocks on two chains, one of them without the feature: which accounts are different in the end? Only the snapshots, the feature, and what
/// is made from the capitalization or from the hashes of blocks. The stakes that consensus uses are the same.
#[test]
fn twins() {
    let start = Start::never();
    let (mut with, mut without) = (Chain::new(&start), Chain::new(&start));
    for chain in [&mut with, &mut without] {
        chain.stride_to(2);
    }
    with.order(&simd_0676());
    // the same lamports leave the bag
    let feature = with.account(&simd_0676());
    without.store(&key("no feature"), &AccountSharedData::new(feature.lamports(), 0, &solana_sdk_ids::system_program::id()));
    for epoch in 3..14u64 {
        for chain in [&mut with, &mut without] {
            earn_all(chain, &votes(&start));
            chain.send(epoch.saturating_sub(12), SOL).unwrap();
            chain.stride_to(epoch);
        }
        let (a, b) = (with.accounts(), without.accounts());
        let mut different: Vec<_> = a.keys().chain(b.keys()).filter(|k| a.get(k) != b.get(k)).copied().collect();
        different.sort();
        different.dedup();
        different.retain(|k| *k != simd_0676() && *k != key("no feature"));
        different.retain(|k| !(0..14).any(|e| *k == address(e)));
        // the capitalization has the rent of the snapshots in it, and the inflation of an epoch starts from the capitalization
        let inflation: Pubkey = "3vJzniWALu2qGFJ1ZY6JD3Y2ZmA5zWqmVdDX7yBXHgu7".parse().unwrap();
        let expected = [solana_sdk_ids::sysvar::slot_hashes::id(), solana_sdk_ids::sysvar::epoch_rewards::id(), inflation];
        assert!(different.iter().all(|k| expected.contains(k)), "epoch {epoch}: {different:?}");
        for epoch in [epoch, epoch + 1] {
            let (a, b) = (with.bank.epoch_stakes(epoch).unwrap(), without.bank.epoch_stakes(epoch).unwrap());
            assert_eq!(a.total_stake(), b.total_stake());
            assert!(a.stakes().vote_accounts().iter().all(|(k, v)| b.stakes().vote_accounts().get(k).is_some_and(|w| w.vote_state_view().node_pubkey() == v.vote_state_view().node_pubkey())));
        }
    }
}

/// Two blocks begin the same epoch on two forks, one of them later than the other and with lamports that were sent on its fork only.
#[test]
fn forks() {
    let start = Start::default();
    let mut chain = Chain::new(&start);
    chain.stride_to(8);
    earn_all(&chain, &votes(&start));
    chain.next();
    let border = chain.first_slot(9);
    let mut one = chain.fork();
    let mut two = chain.fork();
    let mut three = chain.fork();
    one.go_to(border);
    two.go_to(border + 1);
    three.go_to(border - 5);
    three.send(9, 2 * SOL).unwrap();
    three.send(1, 2 * SOL).unwrap();
    earn_all(&three, &votes(&start));
    three.go_to(border + 2);
    // the same snapshot on the first two, with the same balance
    assert_eq!(one.there, two.there);
    assert_ne!(one.there[&9], three.there[&9]);
    assert_eq!(three.account(&address(9)).lamports(), 2 * SOL);
    for epoch in 10..13 {
        for (i, chain) in [&mut one, &mut two, &mut three].into_iter().enumerate() {
            chain.go_to(chain.first_slot(epoch) + i as u64);
        }
        assert_eq!(one.there, two.there);
    }
    // the older blocks still have what they had
    chain.check();
}

/// The same chain twice has the same hash in every block.
#[test]
fn twice_the_same() {
    let run = || {
        let start = Start::default();
        let mut chain = Chain::new(&start);
        let mut hashes = vec![];
        while chain.epoch() < 10 {
            earn_all(&chain, &votes(&start));
            chain.send(chain.epoch() + 1, SOL).unwrap();
            hashes.push(chain.close());
            chain.go_to(chain.slot() + 7);
        }
        hashes
    };
    assert_eq!(run(), run());
}

use solana_signer::Signer;
