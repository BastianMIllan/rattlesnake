//! Snapshots of chains with the feature: loaded again at every stage, and damaged ones, which must be refused with the right reason. The damage is
//! done to the bank before the snapshot is made, so the hash and the capitalization of the snapshot are right, and only the check of the epoch
//! stakes can find it.

use {
    solana_account::{AccountSharedData, ReadableAccount, WritableAccount, state_traits::StateMutWincode as _},
    solana_feature_gate_interface::Feature,
    solana_pubkey::Pubkey,
    solana_runtime::{
        bank::Bank,
        epoch_stakes::{NodeIdToVoteAccounts, VersionedEpochStakes},
        leader_schedule_utils::leader_schedule,
        snapshot_minimizer::SnapshotMinimizer,
        stakes::{SerdeStakesToStakeFormat, Stakes},
    },
    solana_sdk_ids::sysvar,
    solana_system_interface::program as system_program,
    solana_vote::vote_account::{VoteAccount, VoteAccounts, VoteAccountsHashMap},
    solana_vote_interface::state::VoteStateVersions,
    stakes_tests::{
        chain::{Archive, Stopped, Chain, EPOCH, Loaded, Robot, SOL, Setup, Validator, bls, feature_account, key, reload, same_bank},
        text::{self, ENTRY, FIELDS, HEADER, address},
    },
    std::{
        panic::{AssertUnwindSafe, catch_unwind},
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        },
    },
};

/// The chain from the snapshot and the one it was made from go on in the same way.
fn go_on(chain: &mut Chain, loaded: Loaded, epochs: u64) {
    // No transaction twice: the forks of a test remember them together.
    static CALLS: AtomicU64 = AtomicU64::new(1);
    let more = CALLS.fetch_add(1, Ordering::Relaxed);
    same_bank(&chain.bank, &loaded);
    let mut other = chain.resume(loaded);
    for _ in 0..epochs {
        for chain in [&mut *chain, &mut other] {
            chain.go_to(chain.slot() + 1);
            if chain.has_leader() {
                chain.transfer(&address(chain.epoch() + 1), 2 * SOL + more).unwrap();
                if chain.is_published(chain.epoch()) {
                    chain.transfer(&address(chain.epoch()), more).unwrap();
                }
            }
            chain.start(chain.epoch() + 1, 0);
        }
        assert_eq!(chain.published(), other.published());
    }
    chain.end();
    other.end();
    same_bank(&chain.bank, &other.bank);
    assert_eq!((chain.made, chain.burned), (other.made, other.burned));
}

fn stages(active: bool, seed: u64) {
    let mut robot = Robot::new(seed);
    let mut chain = Chain::new(&Setup::new(active, robot.validators.clone()));
    for epoch in 0..=11 {
        if !active && epoch == 2 {
            chain.order(&text::feature());
        }
        robot.step(&chain);
        robot.earn(&chain);
        // in the first block of the epoch, where the rewards aren't paid out yet; in the middle; and in the last one
        let first = chain.slot();
        for slot in [first, first + EPOCH / 2, first + EPOCH - 1] {
            if slot > chain.slot() {
                chain.go_to(slot);
                robot.step(&chain);
            }
            let loaded = reload(&mut chain).unwrap();
            same_bank(&chain.bank, &loaded);
            for epoch in 0..=12 {
                assert!(chain.account(&address(epoch)) == loaded.get_account(&address(epoch)));
            }
            go_on(&mut chain.fork(), loaded, 1 + epoch / 11 * 9);
        }
        chain.start(epoch + 1, 0);
    }
}
#[test]
fn every_stage_from_the_genesis_on() {
    stages(true, 1);
}
#[test]
fn every_stage_turned_on_later() {
    stages(false, 2);
}

#[test]
fn full_and_incremental() {
    let mut chain = Chain::new(&Setup::usual(true));
    chain.walk_to(5);
    let archive = Archive::new(&chain);
    let full = archive.full(&mut chain);
    // the later one has accounts that the full one doesn't have, and some of the full one are closed in it
    chain.walk_to(9);
    chain.transfer(&address(10), 5 * SOL).unwrap();
    archive.incremental(&mut chain, full);
    let loaded = archive.load().unwrap();
    assert_eq!(loaded.slot(), chain.slot());
    assert_eq!(chain.published(), (2..=9).collect::<Vec<_>>());
    go_on(&mut chain, loaded, 9);
}

/// Epochs without blocks. The stake history has holes then.
#[test]
fn after_jumps() {
    for jumps in [vec![2], vec![1, 1, 2], vec![1, 3, 1, 2], vec![5, 1, 1, 7], vec![1, 1, 1, 9], vec![3, 3, 3, 3], vec![40, 1, 1, 1, 1, 1, 1, 1]] {
        let mut chain = Chain::new(&Setup::usual(true));
        for jump in &jumps {
            // the skipped ones are addresses like any other
            for epoch in chain.epoch() + 1..(chain.epoch() + jump).min(chain.epoch() + 4) {
                chain.store_and_count(&address(epoch), &AccountSharedData::new(SOL, 0, &system_program::id()));
            }
            chain.start(chain.epoch() + jump, 0);
        }
        if jumps.last() != Some(&1) {
            // The engine stops at a snapshot that doesn't have the stakes of its own epoch, and nobody has taken them. This has nothing to do
            // with the feature.
            let (mut with, mut without) = (chain.fork(), Chain::new(&Setup::usual(false)));
            without.start(2, 0);
            for chain in [&mut with, &mut without] {
                let error = catch_unwind(AssertUnwindSafe(|| reload(chain).map(|_| ()))).unwrap_err();
                assert_eq!(error.downcast_ref::<String>().unwrap(), "epoch stakes should contain current epoch");
            }
            chain.walk_to(chain.epoch() + 1);
        }
        for _ in 0..3 {
            let loaded = reload(&mut chain).unwrap();
            go_on(&mut chain.fork(), loaded, 1);
            chain.walk_to(chain.epoch() + 1);
        }
        let loaded = reload(&mut chain).unwrap();
        go_on(&mut chain, loaded, 9);
    }
}

/// A validator can be told to make a bank in a later slot without the blocks between.
#[test]
fn after_a_warp() {
    for active in [false, true] {
        warp(active);
    }
}
fn warp(active: bool) {
    for epochs in [1, 2, 5, 9] {
        println!("{active} {epochs}");
        let mut chain = Chain::new(&Setup::usual(active));
        chain.walk_to(4);
        chain.end();
        let slot = chain.slot() + epochs * EPOCH + 3;
        // the leader of that slot is known when the warp has taken the stakes
        let bank = Bank::warp_from_parent(chain.bank.clone(), *chain.bank.leader(), slot);
        let leader = leader_schedule(4 + epochs, &bank).unwrap()[3u64];
        drop(bank);
        let bank = Bank::warp_from_parent(chain.bank.clone(), leader, slot);
        let mut expected: Vec<u64> = (0..=4).filter(|epoch| epoch + 7 >= 4 + epochs).collect();
        expected.push(4 + epochs);
        chain.bank = Arc::new(bank);
        assert_eq!(chain.published(), if active { expected } else { vec![] });
        if epochs > 1 {
            // The engine can't load a snapshot of the first block after such a warp, also without the feature: the rewards of an epoch without
            // blocks are on their way. Two blocks later they are paid.
            chain.go_to(slot + 1);
            chain.go_to(slot + 2);
        }
        let loaded = reload(&mut chain).unwrap();
        go_on(&mut chain, loaded, 9);
    }
}

/// Without the feature nobody looks at the accounts.
#[test]
fn without_the_feature() {
    let mut setup = Setup::usual(false);
    setup.accounts = vec![(address(1), AccountSharedData::new(SOL, 77, &text::owner()))];
    let mut chain = Chain::new(&setup);
    chain.bank.store_account(&address(2), &AccountSharedData::new(SOL, 0, &key("somebody", 1)));
    chain.bank.set_capitalization_for_tests(chain.bank.capitalization() + SOL);
    for epoch in 1..4 {
        chain.start(epoch, 1);
        reload(&mut chain).unwrap();
    }
    // ordered, but not active yet
    chain.go_to(chain.slot() + 1);
    chain.order(&text::feature());
    let loaded = reload(&mut chain).unwrap();
    assert!(!loaded.feature_set.is_active(&text::feature()));
    assert!(chain.account(&address(1)).is_some() && chain.account(&address(2)).is_some());
    let mut chain = chain.resume(loaded);
    chain.start(4, 0);
    assert_eq!(chain.first, Some(4));
    let loaded = reload(&mut chain).unwrap();
    go_on(&mut chain, loaded, 9);
}

/// Chains by chance. From time to time they go on from a snapshot, and the one that didn't has the same states.
///
/// Either epochs are left out or stake ends, not both: then the engine comes to another state after a snapshot, also without the feature. The
/// stake history has a hole, what is read from it is wrong, and stake that has ended counts again. A bank that was there when it ended has
/// forgotten it (SIMD-0599), the one from the snapshot knows it again.
fn by_chance(seed: u64) {
    let mut robot = Robot::new(seed);
    robot.stake_ends = seed % 2 == 0;
    let active = seed % 3 != 0;
    let mut chain = Chain::new(&Setup::new(active, robot.validators.clone()));
    for round in 0..12 {
        if !active && round == seed % 5 {
            chain.order(&text::feature());
        }
        for _ in 0..robot.chance.below(5) {
            robot.step(&chain);
        }
        robot.earn(&chain);
        // not in slot 0: its leader is the one with the most stake, and the robot has changed the stakes
        if robot.chance.below(3) == 0 && chain.slot() > 0 && chain.bank.epoch_stakes(chain.epoch()).is_some() {
            let loaded = reload(&mut chain).unwrap();
            let original = chain;
            chain = original.resume(loaded);
            // the same start of the next epoch in both
            let mut original = original;
            let mut next = chain.fork();
            let slot = chain.bank.epoch_schedule().get_first_slot_in_epoch(chain.epoch() + 1) + robot.chance.below(3);
            for chain in [&mut original, &mut next] {
                chain.go_to(slot);
                chain.end();
            }
            same_bank(&original.bank, &next.bank);
            chain = next;
        }
        let epochs = if !robot.stake_ends && robot.chance.below(5) == 0 { 2 + robot.chance.below(9) } else { 1 };
        chain.start(chain.epoch() + epochs, robot.chance.below(4));
    }
}
#[test]
fn by_chance_1() {
    (100..112).for_each(by_chance);
}
#[test]
fn by_chance_2() {
    (112..124).for_each(by_chance);
}
#[test]
fn by_chance_3() {
    (124..136).for_each(by_chance);
}

// ---------------------------------------------------------------- damage

/// Epoch 10, so there are the accounts of 3 to 10, and the snapshot's own stakes for the epochs 7 to 11, taken in 6 to 10
fn chain() -> Chain {
    let mut setup = Setup::usual(true);
    // two with one identity
    setup.validators.push(Validator::new(5, 9_000 * SOL).with(|v| v.state.node_pubkey = key("node", 1)));
    let mut robot = Robot::new(3);
    robot.validators = setup.validators.clone();
    let mut chain = Chain::new(&setup);
    for epoch in 1..=10 {
        robot.earn(&chain);
        chain.start(epoch, 0);
    }
    chain.go_to(chain.slot() + 5);
    assert_eq!(chain.published(), (3..=10).collect::<Vec<_>>());
    chain
}
fn refused(chain: &mut Chain, expected: &str) {
    let error = match reload(chain) {
        Ok(_) => panic!("loaded, although: {expected}"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains(expected), "expected: {expected}\n      is: {error}");
}
/// Every account from 3 to 10 with this damage. `expected` for those whose epoch is in the snapshot's own stakes, and for the others.
fn damaged(damage: impl Fn(u64, &mut AccountSharedData), expected: impl Fn(u64) -> Option<String>) {
    for epoch in 3..=10 {
        let mut chain = chain();
        let mut account = chain.account(&address(epoch)).unwrap();
        damage(epoch, &mut account);
        chain.store_and_count(&address(epoch), &account);
        match expected(epoch) {
            Some(expected) => refused(&mut chain, &expected),
            None => assert!(reload(&mut chain).is_ok(), "epoch {epoch}"),
        }
    }
}
fn malformed(epoch: u64, reason: &str) -> Option<String> {
    Some(format!("the epoch stakes account of epoch {epoch} is malformed: {reason}"))
}

#[test]
fn missing_account() {
    damaged(
        |_, account| *account = AccountSharedData::default(),
        |epoch| Some(format!("the epoch stakes account of epoch {epoch} is missing, although")),
    );
}
#[test]
fn wrong_owner() {
    damaged(
        |_, account| account.set_owner(key("somebody", 0)),
        |epoch| Some(format!("the epoch stakes account of epoch {epoch} belongs to {}", key("somebody", 0))),
    );
    // closed, and then somebody has paid into it
    damaged(
        |_, account| *account = AccountSharedData::new(SOL, 0, &system_program::id()),
        |epoch| Some(format!("the epoch stakes account of epoch {epoch} belongs to 11111111111111111111111111111111")),
    );
}
#[test]
fn header() {
    let put = |at: usize, bytes: &'static [u8]| move |_: u64, account: &mut AccountSharedData| account.data_as_mut_slice()[at..at + bytes.len()].copy_from_slice(bytes);
    damaged(put(0, &[0]), |epoch| malformed(epoch, "the version is 0"));
    damaged(put(0, &[2]), |epoch| malformed(epoch, "the version is 2"));
    damaged(put(4, &[5]), |epoch| malformed(epoch, "5 entries, but 1520 bytes"));
    damaged(put(4, &[7]), |epoch| malformed(epoch, "7 entries, but 1520 bytes"));
    damaged(put(4, &[0xd1, 7]), |epoch| malformed(epoch, "2001 entries are too many"));
    damaged(put(4, &[255; 4]), |epoch| malformed(epoch, "4294967295 entries are too many"));
    damaged(put(8, &[77]), |epoch| malformed(epoch, "the header names epoch 77"));
    damaged(put(15, &[1]), |epoch| malformed(epoch, &format!("the header names epoch {}", epoch + (1 << 56))));
    damaged(put(16, &[1, 2]), |epoch| malformed(epoch, "the header says"));
    damaged(put(31, &[1]), |epoch| malformed(epoch, "the padding of the header is not zero"));
}
#[test]
fn length() {
    let resize = |change: fn(usize) -> usize| {
        move |_: u64, account: &mut AccountSharedData| {
            let mut data = account.data().to_vec();
            data.resize(change(data.len()), 0);
            account.set_data_from_slice(&data);
        }
    };
    damaged(resize(|_| 0), |epoch| malformed(epoch, "0 entries, but 0 bytes"));
    damaged(resize(|_| 31), |epoch| malformed(epoch, "0 entries, but 31 bytes"));
    damaged(resize(|_| 32), |epoch| malformed(epoch, "6 entries, but 32 bytes"));
    damaged(resize(|len| len - 1), |epoch| malformed(epoch, "6 entries, but 1519 bytes"));
    damaged(resize(|len| len + 1), |epoch| malformed(epoch, "6 entries, but 1521 bytes"));
    damaged(resize(|len| len + ENTRY), |epoch| malformed(epoch, "6 entries, but 1768 bytes"));
}
/// One bit in every field of an entry. What the account itself can't know is compared with the snapshot's own stakes, and those begin with the
/// stakes taken in epoch 6.
fn entry_fields(entries: [usize; 2]) {
    for entry in entries {
        let at = HEADER + entry * ENTRY;
        // four of them sign, the two with one identity don't
        let is_signer = chain().account(&address(3)).unwrap().data()[at + 84..][..2] != [255; 2];
        for (name, offset, len) in FIELDS {
            damaged(
                move |_, account| account.data_as_mut_slice()[at + offset + len - 1] ^= 1,
                move |epoch| match name {
                    "_padding" | "_padding_tail" => malformed(epoch, &format!("the padding of entry {entry} is not zero")),
                    "bls_signer_index" => malformed(epoch, &format!("entry {entry} has the signer index")),
                    "delegated_stake" => malformed(epoch, "the header says"),
                    // 48 bytes that are no key any more: a signer less. Or the two with one identity are one now, and that one can sign.
                    "bls_pubkey_compressed" => Some(format!("the epoch stakes account of epoch {epoch} is malformed: entry ")),
                    "node_pubkey" if !is_signer => Some(format!("the epoch stakes account of epoch {epoch} is malformed: entry ")),
                    _ if epoch >= 6 => Some(format!("epoch {epoch} and the snapshot's own copy disagree: {name} of the vote account")),
                    _ => None,
                },
            );
        }
    }
}
#[test]
fn entry_fields_1() {
    entry_fields([0, 1]);
}
#[test]
fn entry_fields_2() {
    entry_fields([2, 3]);
}
#[test]
fn entry_fields_3() {
    entry_fields([4, 5]);
}
#[test]
fn order_and_sums() {
    let swap = |_: u64, account: &mut AccountSharedData| {
        let (a, b) = account.data_as_mut_slice()[HEADER..][..2 * ENTRY].split_at_mut(ENTRY);
        a.swap_with_slice(b);
    };
    damaged(swap, |epoch| malformed(epoch, "the vote address of entry 1 is not greater than the one before"));
    let twice = |_: u64, account: &mut AccountSharedData| account.data_as_mut_slice().copy_within(HEADER..HEADER + ENTRY, HEADER + ENTRY);
    damaged(twice, |epoch| malformed(epoch, "the vote address of entry 1 is not greater than the one before"));
    let overflow = |_: u64, account: &mut AccountSharedData| {
        for entry in 0..2 {
            account.data_as_mut_slice()[HEADER + entry * ENTRY + 64..][..8].fill(255);
        }
    };
    damaged(overflow, |epoch| malformed(epoch, "the sum of the stakes is greater than a u64"));
    // a lamport from one to another: the sum is the same. The signers keep their order.
    let moved = |_: u64, account: &mut AccountSharedData| {
        account.data_as_mut_slice()[HEADER + 64] ^= 1;
        let mut header = [0; 8];
        header.copy_from_slice(&account.data()[16..24]);
        let sum: u64 = account.data()[HEADER..].chunks(ENTRY).map(|entry| u64::from_le_bytes(entry[64..72].try_into().unwrap())).sum();
        account.data_as_mut_slice()[16..24].copy_from_slice(&sum.to_le_bytes());
    };
    damaged(moved, |epoch| (epoch >= 6).then(|| format!("of epoch {epoch} and the snapshot's own copy disagree: delegated_stake of the vote account")));
}
/// The right data of another epoch
#[test]
fn other_epochs() {
    for (to, from) in [(10, 9), (3, 4), (6, 7)] {
        let mut chain = chain();
        let account = chain.account(&address(from)).unwrap();
        chain.store_and_count(&address(to), &account);
        refused(&mut chain, &malformed(to, &format!("the header names epoch {from}")).unwrap());
        // also with the right number in the header
        let mut account = account;
        account.data_as_mut_slice()[8] = to as u8;
        chain = self::chain();
        chain.store_and_count(&address(to), &account);
        if to >= 6 {
            refused(&mut chain, &format!("the epoch stakes account of epoch {to} and the snapshot's own copy disagree: "));
        } else {
            assert!(reload(&mut chain).is_ok());
        }
    }
}
/// An entry is missing, one is too many.
#[test]
fn other_entries() {
    for epoch in [6, 10] {
        let chain = &mut chain();
        let rows = |skip: usize| {
            let account = chain.account(&address(epoch)).unwrap();
            let mut data = account.data()[..HEADER].to_vec();
            let entries: Vec<_> = account.data()[HEADER..].chunks(ENTRY).enumerate().filter(|(i, _)| *i != skip).collect();
            data[4] = entries.len() as u8;
            let sum: u64 = entries.iter().map(|(_, entry)| u64::from_le_bytes(entry[64..72].try_into().unwrap())).sum();
            data[16..24].copy_from_slice(&sum.to_le_bytes());
            entries.iter().for_each(|(_, entry)| data.extend_from_slice(entry));
            // the signer indices as they have to be for these entries
            let states: Vec<_> = entries
                .iter()
                .map(|(_, entry)| {
                    let state = text::State {
                        node: Pubkey::try_from(&entry[32..64]).unwrap(),
                        inflation_bps: 0,
                        revenue_bps: 0,
                        inflation_collector: Pubkey::default(),
                        revenue_collector: Pubkey::default(),
                        pending: 0,
                        bls: Some(entry[96..144].try_into().unwrap()),
                        last: None,
                    };
                    (u64::from_le_bytes(entry[64..72].try_into().unwrap()), state)
                })
                .collect();
            for (i, index) in text::signer_indices(&states).iter().enumerate() {
                data[HEADER + i * ENTRY + 84..][..2].copy_from_slice(&index.to_le_bytes());
            }
            let mut account = account;
            account.set_data_from_slice(&data);
            account
        };
        let account = rows(0);
        chain.store_and_count(&address(epoch), &account);
        refused(chain, &format!("epoch {epoch} and the snapshot's own copy disagree: 5 vote accounts and 6"));
    }
}

fn change(chain: &mut Chain, key: u64, change: impl FnOnce(&VersionedEpochStakes) -> VersionedEpochStakes) {
    let bank = Arc::get_mut(&mut chain.bank).expect("nobody else has the bank");
    let changed = change(bank.epoch_stakes(key).unwrap());
    bank.set_epoch_stakes_for_test(key, changed);
}
/// The snapshot's own stakes are the damaged ones.
#[test]
fn own_stakes() {
    // The key is the epoch that uses them, so the account is the one of the epoch before.
    for epoch in 7..=11 {
        let disagree = |what: &str| format!("the epoch stakes account of epoch {} and the snapshot's own copy disagree: {what}", epoch - 1);
        let mut total = chain();
        change(&mut total, epoch, |stakes| {
            let mut stakes = stakes.clone();
            stakes.set_total_stake(stakes.total_stake() + 1);
            stakes
        });
        refused(&mut total, &disagree("total_stake"));

        // the stakes of another epoch, whole and right
        let mut other = chain();
        let another = other.bank.epoch_stakes(if epoch == 7 { 8 } else { epoch - 1 }).unwrap().clone();
        change(&mut other, epoch, |_| another);
        refused(&mut other, &disagree("epoch"));
    }
}
/// Which vote accounts an identity has is in the snapshot's own stakes a second time.
#[test]
fn own_identities() {
    type Change = fn(&mut NodeIdToVoteAccounts, Pubkey);
    let changes: [(&str, Change); 6] = [
        ("more stake", |nodes, node| nodes.get_mut(&node).unwrap().total_stake += 1),
        ("a vote account less", |nodes, node| _ = nodes.get_mut(&node).unwrap().vote_accounts.pop().unwrap()),
        ("a vote account twice", |nodes, node| {
            let all = &mut nodes.get_mut(&node).unwrap().vote_accounts;
            all.push(all[0]);
        }),
        ("an identity less", |nodes, node| _ = nodes.remove(&node).unwrap()),
        ("an identity more", |nodes, _| _ = nodes.insert(key("somebody", 1), Default::default())),
        ("another identity", |nodes, node| {
            let entry = nodes.remove(&node).unwrap();
            nodes.insert(key("somebody", 1), entry);
        }),
    ];
    let node = key("node", 2);
    for epoch in [7, 9, 11] {
        let edit = |chain: &mut Chain, edit: &dyn Fn(&mut NodeIdToVoteAccounts)| {
            change(chain, epoch, |stakes| {
                let mut stakes = stakes.clone();
                let VersionedEpochStakes::Current { node_id_to_vote_accounts, .. } = &mut stakes;
                edit(Arc::make_mut(node_id_to_vote_accounts));
                stakes
            })
        };
        for (what, damage) in &changes {
            println!("epoch {epoch}: {what}");
            let mut chain = chain();
            edit(&mut chain, &|nodes| damage(nodes, node));
            refused(&mut chain, &format!("of epoch {} and the snapshot's own copy disagree: the vote accounts of the identities", epoch - 1));
        }
        // their order means nothing
        let mut chain = chain();
        edit(&mut chain, &|nodes| nodes.values_mut().for_each(|node| node.vote_accounts.reverse()));
        reload(&mut chain).unwrap();
    }
}
/// The snapshot's own copy of the stakes taken in an epoch is missing. The accounts of 3, 4 and 5 are older than its oldest one, and that is
/// right, but between the others there can't be a hole.
#[test]
fn own_stakes_are_missing() {
    let mut chain = chain();
    let bank = Arc::get_mut(&mut chain.bank).unwrap();
    assert!((7..=11).all(|epoch| bank.epoch_stakes(epoch).is_some()) && bank.epoch_stakes_map().len() == 5);
    bank.remove_epoch_stakes_for_test(9);
    refused(&mut chain, "the snapshot has an account with the stakes of epoch 8, but not its own copy of them");
}
/// A vote account in the snapshot's own stakes that isn't the one on the chain
#[test]
fn own_vote_accounts() {
    type Change = fn(&mut VoteAccountsHashMap);
    fn edit(all: &mut VoteAccountsHashMap, edit: impl FnOnce(&mut u64, &mut solana_vote_interface::state::VoteStateV4)) {
        let (stake, account) = all.get_mut(&key("vote", 2)).unwrap();
        let mut shared = account.account().clone();
        let VoteStateVersions::V4(mut state) = shared.state().unwrap() else { panic!() };
        edit(stake, &mut state);
        shared.set_state(&VoteStateVersions::V4(state)).unwrap();
        *account = VoteAccount::try_from(shared).unwrap();
    }
    let changes: [(&str, Change); 12] = [
        ("delegated_stake", |all| edit(all, |stake, _| *stake += 1)),
        ("node_pubkey", |all| edit(all, |_, state| state.node_pubkey = key("node", 77))),
        ("accumulated_lamports", |all| edit(all, |_, state| state.epoch_credits.last_mut().unwrap().1 += 1)),
        ("previous_accumulated_lamports", |all| edit(all, |_, state| state.epoch_credits.last_mut().unwrap().2 += 1)),
        ("last_reward_epoch", |all| edit(all, |_, state| state.epoch_credits.last_mut().unwrap().0 += 1)),
        ("inflation_rewards_commission_bps", |all| edit(all, |_, state| state.inflation_rewards_commission_bps = 1)),
        ("block_revenue_commission_bps", |all| edit(all, |_, state| state.block_revenue_commission_bps = 1)),
        ("bls_pubkey_compressed", |all| edit(all, |_, state| state.bls_pubkey_compressed = Some(bls(77)))),
        ("pending_delegator_rewards", |all| edit(all, |_, state| state.pending_delegator_rewards += 1)),
        ("inflation_rewards_collector", |all| edit(all, |_, state| state.inflation_rewards_collector = key("somebody", 1))),
        ("block_revenue_collector", |all| edit(all, |_, state| state.block_revenue_collector = key("somebody", 1))),
        ("6 vote accounts and 5", |all| {
            all.remove(&key("vote", 2)).unwrap();
        }),
    ];
    for epoch in [7, 11] {
        for (what, edit) in &changes {
            let mut chain = chain();
            change(&mut chain, epoch, |stakes| {
                let mut all: VoteAccountsHashMap = stakes.stakes().vote_accounts().as_ref().clone();
                edit(&mut all);
                stakes_taken_in(epoch - 1, all)
            });
            let what = if what.contains(' ') { what.to_string() } else { format!("{what} of the vote account {}", key("vote", 2)) };
            refused(&mut chain, &format!("of epoch {} and the snapshot's own copy disagree: {what}", epoch - 1));
        }
        // the same way without a change: nothing is wrong with the way
        let mut chain = chain();
        change(&mut chain, epoch, |stakes| stakes_taken_in(epoch - 1, stakes.stakes().vote_accounts().as_ref().clone()));
        reload(&mut chain).unwrap();
    }
}
fn stakes_taken_in(epoch: u64, all: VoteAccountsHashMap) -> VersionedEpochStakes {
    let stakes = Stakes::new(VoteAccounts::from(Arc::new(all)), epoch);
    VersionedEpochStakes::new(SerdeStakesToStakeFormat::from(stakes), epoch + 1)
}

/// The chain's state says that the feature is active, but it can't be.
#[test]
fn impossible_states() {
    // without the features that it needs
    for (id, name) in [
        (agave_feature_set::alpenglow::id(), "SIMD-0326, alpenglow"),
        (agave_feature_set::validator_admission_ticket::id(), "SIMD-0357, validator_admission_ticket"),
    ] {
        let mut chain = chain();
        chain.store_and_count(&id, &AccountSharedData::default());
        refused(&mut chain, &format!("a feature that they depend on isn't: {name}"));
    }
    // it is active, but no epoch has published anything
    let mut chain = Chain::new(&Setup::usual(false));
    chain.walk_to(4);
    chain.store_and_count(&text::feature(), &feature_account(Some(3 * EPOCH)));
    refused(&mut chain, "the epoch stakes account of epoch 3 is missing, although");
    // the same with a schedule that doesn't fit
    let mut setup = Setup::usual(false);
    setup.schedule = solana_epoch_schedule::EpochSchedule::custom(32, 64, false);
    let mut chain = Chain::new(&setup);
    chain.walk_to(4);
    chain.store_and_count(&text::feature(), &feature_account(Some(3 * EPOCH)));
    refused(&mut chain, "leader_schedule_slot_offset is 64, but it must be equal to slots_per_epoch, which is 32");
    // the stake history can't be read
    let mut chain = self::chain();
    let mut history = chain.account(&sysvar::stake_history::id()).unwrap();
    history.set_data_from_slice(&[255; 50]);
    chain.store_and_count(&sysvar::stake_history::id(), &history);
    refused(&mut chain, "the stake history can't be read");
}
/// An activation in a slot that hasn't come yet is none.
#[test]
fn activation_in_the_future() {
    let mut chain = Chain::new(&Setup::usual(false));
    chain.walk_to(2);
    chain.store_and_count(&text::feature(), &feature_account(Some(chain.slot() + 1)));
    let loaded = reload(&mut chain).unwrap();
    assert!(!loaded.feature_set.is_active(&text::feature()));
    assert_eq!(Feature::size_of(), 9);
}

/// Accounts of other epochs that somebody has made are none of the loader's business, whatever is in them.
#[test]
fn outside_the_range() {
    let mut chain = chain();
    for epoch in [0, 2, 11, 12] {
        let mut account = AccountSharedData::new(SOL, 100, &text::owner());
        account.data_as_mut_slice()[0] = 1;
        chain.store_and_count(&address(epoch), &account);
    }
    reload(&mut chain).unwrap();
}

/// The published account of epoch 1 is still there in epoch 10. It can be in a snapshot, and the next start of an epoch closes it.
#[test]
fn owner_accounts_that_have_expired() {
    let mut chain = Chain::new(&Setup::usual(true));
    chain.walk_to(1);
    let old = chain.account(&address(1)).unwrap();
    chain.walk_to(10);
    assert_eq!(chain.published(), (3..=10).collect::<Vec<_>>());
    chain.go_to(chain.slot() + 3);
    chain.store_and_count(&address(1), &old);
    let loaded = reload(&mut chain).unwrap();
    assert!(loaded.get_account(&address(1)) == Some(old));
    for jump in [1, 2, 7, 30] {
        let (mut chain, mut other) = (chain.fork(), chain.fork().resume(reload(&mut chain).unwrap()));
        for chain in [&mut chain, &mut other] {
            chain.start(10 + jump, 0);
            assert_eq!(chain.account(&address(1)), None, "a jump over {jump}");
            chain.end();
        }
        same_bank(&chain.bank, &other.bank);
    }
    go_on(&mut chain, loaded, 9);
}
/// Accounts of the owner from the genesis at epochs without blocks, while these are in the range: nothing was published there, so there is nothing
/// to check, and the chain can be loaded again at any time.
#[test]
fn owner_accounts_of_skipped_epochs() {
    for epochs in [vec![1, 2, 4, 5], vec![2, 10, 11], vec![1, 2, 12, 13], vec![5, 6, 7, 8]] {
        let mut setup = Setup::usual(true);
        let skipped: Vec<u64> = (1..*epochs.last().unwrap()).filter(|epoch| !epochs.contains(epoch)).collect();
        setup.accounts = skipped
            .iter()
            .map(|epoch| {
                let mut account = AccountSharedData::new(3 * SOL, [32, 0, 280][*epoch as usize % 3], &text::owner());
                account.data_as_mut_slice().fill((*epoch % 2) as u8);
                (address(*epoch), account)
            })
            .collect();
        let mut chain = Chain::new(&setup);
        for epoch in &epochs {
            chain.start(*epoch, 0);
        }
        for _ in 0..3 {
            let loaded = reload(&mut chain).unwrap_or_else(|err| panic!("{epochs:?}, in epoch {}: {err}", chain.epoch()));
            go_on(&mut chain.fork(), loaded, 1);
            chain.walk_to(chain.epoch() + 1);
        }
        let loaded = reload(&mut chain).unwrap();
        go_on(&mut chain, loaded, 9);
        assert_eq!(chain.published(), (chain.epoch() - 7..=chain.epoch()).collect::<Vec<_>>());
    }
}

/// Every way to load a snapshot: from the archive and from the folders of a stopped validator, each of them also with a limit for the number of slots
/// that is higher than what is there.
fn every_way(mut chain: Chain) -> Vec<(String, Result<solana_runtime::bank::Bank, String>)> {
    let archive = Archive::new(&chain);
    archive.full(&mut chain);
    let stopped = Stopped::new(&mut chain);
    let mut all = vec![];
    for limit in [None, Some(1_000), Some(usize::MAX)] {
        all.push((format!("archive, limit {limit:?}"), archive.load_part(limit).map_err(|err| err.to_string())));
        all.push((format!("folders, limit {limit:?}"), stopped.load_part(limit).map_err(|err| err.to_string())));
    }
    all
}
/// "Missing data for an epoch known to have published is an error", and the text knows no exception for a switch.
#[test]
fn limit_changes_nothing() {
    let ok = |chain: Chain| {
        let want = chain.fork();
        for (way, bank) in every_way(chain) {
            let bank = bank.unwrap_or_else(|err| panic!("{way}: {err}"));
            same_bank(&want.bank, &bank);
        }
    };
    let bad = |chain: Chain, expected: String| {
        for (way, bank) in every_way(chain) {
            let error = bank.err().unwrap_or_else(|| panic!("{way}: loaded, although: {expected}"));
            assert!(error.contains(&expected), "{way}: {error}");
        }
    };
    ok(chain());
    for epoch in 3..=10 {
        let damaged = |damage: fn(&mut AccountSharedData)| {
            let chain = chain();
            let mut account = chain.account(&address(epoch)).unwrap();
            damage(&mut account);
            chain.store_and_count(&address(epoch), &account);
            chain
        };
        bad(damaged(|a| *a = AccountSharedData::default()), format!("the epoch stakes account of epoch {epoch} is missing, although"));
        bad(damaged(|a| a.set_owner(key("somebody", 0))), format!("the epoch stakes account of epoch {epoch} belongs to {}", key("somebody", 0)));
        bad(damaged(|a| a.data_as_mut_slice()[0] = 2), malformed(epoch, "the version is 2").unwrap());
    }

    // without the feature nothing is missing
    let mut chain = Chain::new(&Setup::usual(false));
    chain.walk_to(10);
    ok(chain);
    // neither for epochs without blocks or before the activation
    let mut chain = Chain::new(&Setup::usual(true));
    [1, 2, 5, 9, 10].map(|epoch| chain.start(epoch, 0));
    ok(chain);
    let mut chain = Chain::new(&Setup::usual(false));
    chain.walk_to(6);
    chain.order(&text::feature());
    chain.walk_to(9);
    ok(chain);
}
/// A limit that really leaves slots out, the newest ones. The engine never makes a bank then, with or without the feature, because the slot history
/// has to end with the slot of the snapshot. So whatever can be loaded with a limit is complete, and nothing that is damaged is loaded with any.
#[test]
fn limit_leaves_slots_out() {
    for (active, damaged) in [(false, false), (true, false), (true, true)] {
        for next in [false, true] {
            let mut chain = Chain::new(&Setup::usual(active));
            chain.walk_to(9);
            chain.go_to(chain.slot() + 3);
            if damaged {
                chain.store_and_count(&address(5), &AccountSharedData::default());
            }
            let archive = Archive::new(&chain);
            let full = archive.full(&mut chain);
            if next {
                chain.start(10, 0);
            }
            chain.go_to(chain.slot() + 3);
            archive.incremental(&mut chain, full);
            let mut loaded = vec![];
            for limit in 1..=20 {
                if let Ok(Ok(bank)) = catch_unwind(AssertUnwindSafe(|| archive.load_part(Some(limit)))) {
                    same_bank(&chain.bank, &bank);
                    (0..12).map(address).for_each(|address| assert!(bank.get_account(&address) == chain.account(&address)));
                    loaded.push(limit);
                }
            }
            if damaged {
                assert!(loaded.is_empty(), "loaded with {loaded:?}");
            } else {
                // from some number on, which is more than one, always
                assert!(loaded.len() < 20 && loaded.iter().copied().eq(21 - loaded.len()..=20), "loaded with {loaded:?}");
            }
        }
    }
}

/// `ledger-tool create-snapshot --minimized` throws away everything that a few slots don't need.
#[test]
fn minimized() {
    let mut chain = chain();
    chain.store_and_count(&key("rich", 0), &AccountSharedData::new(SOL, 0, &system_program::id()));
    chain.go_to(chain.slot() + 1);
    chain.end();
    chain.bank.squash();
    chain.bank.force_flush_accounts_cache();
    SnapshotMinimizer::minimize(&chain.bank, chain.slot(), Default::default(), true);
    assert_eq!(chain.account(&key("rich", 0)), None);
    assert_eq!(chain.published(), (3..=10).collect::<Vec<_>>());
    let loaded = reload(&mut chain).unwrap();
    assert_eq!(loaded.capitalization(), chain.bank.capitalization());
}
