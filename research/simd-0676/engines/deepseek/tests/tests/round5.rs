// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Round 5: a snapshot whose manifest lost an epoch stakes entry that a published account covers. "For a published snapshot epoch
//! `S`, clients MUST rebuild the corresponding cache fields from `epoch_stakes(S)` when loading a validator snapshot": the entry
//! for the consensus epoch `S + 1` has to be rebuilt from the published account of `S`, not dropped.

use {
    solana_account::ReadableAccount,
    solana_epoch_schedule::EpochSchedule,
    solana_genesis_config::GenesisConfig,
    solana_pubkey::Pubkey,
    solana_runtime::{
        bank::Bank,
        leader_schedule_utils::leader_schedule,
    },
    stakes_tests::*,
    std::sync::Arc,
};

/// Validators whose vote states differ in every field the published account holds, so that a rebuilt entry can be told apart.
fn validators() -> Vec<ValidatorSetup> {
    let mut first = ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL);
    first.inflation_rewards_commission_bps = 1_234;
    first.block_revenue_commission_bps = 4_321;
    first.pending_delegator_rewards = 77;
    first.epoch_credits = vec![(0, 50, 0), (1, 51, 50)];
    first.inflation_rewards_collector = Some(Pubkey::new_from_array([11; 32]));
    first.block_revenue_collector = Some(Pubkey::new_from_array([12; 32]));
    let mut second = ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL);
    second.inflation_rewards_commission_bps = 0;
    second.block_revenue_commission_bps = 10_000;
    second.pending_delegator_rewards = 0;
    second.epoch_credits = vec![(0, 9, 0)];
    second.inflation_rewards_collector = Some(Pubkey::new_from_array([13; 32]));
    second.block_revenue_collector = Some(Pubkey::new_from_array([14; 32]));
    vec![first, second]
}

fn genesis() -> TestGenesis {
    test_genesis(validators(), true, true, Switch::AtGenesis)
}

/// The chain of the report: blocks in every epoch up to 8, the bank in the middle of epoch 9.
fn chain_in_epoch_9() -> Chain {
    let genesis = genesis();
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(9);
    chain.advance_to(chain.bank.slot() + 3);
    assert_eq!(chain.bank.epoch(), 9);
    chain
}

/// A bank of the chain in epoch 9 whose manifest has lost the epoch stakes of `consensus_epoch`, and nothing else.
fn without_manifest_entry(consensus_epoch: u64) -> (Arc<Bank>, GenesisConfig) {
    let chain = chain_in_epoch_9();
    let genesis_config = chain.genesis_config.clone();
    let mut bank = chain.bank.clone();
    drop(chain);
    let bank_mut = Arc::get_mut(&mut bank).expect("the bank of the chain is ours alone");
    assert!(
        bank_mut.epoch_stakes(consensus_epoch).is_some(),
        "the snapshot carries the epoch stakes of epoch {consensus_epoch}"
    );
    bank_mut.remove_epoch_stakes_for_test(consensus_epoch);
    (bank, genesis_config)
}

/// The epoch stakes of `consensus_epoch` say exactly what the published account of the epoch before it says.
fn check_against_the_account(bank: &Bank, consensus_epoch: u64) {
    let snapshot_epoch = consensus_epoch - 1;
    let account = published(bank, snapshot_epoch).unwrap_or_else(|| panic!("no snapshot of epoch {snapshot_epoch}"));
    let header = parse_header(account.data());
    let entries = parse_entries(account.data());
    let stakes = bank
        .epoch_stakes(consensus_epoch)
        .unwrap_or_else(|| panic!("no epoch stakes of epoch {consensus_epoch}"));
    assert_eq!(stakes.total_stake(), header.total_stake);

    let vote_accounts = stakes.stakes().vote_accounts();
    let mut rebuilt: Vec<_> = vote_accounts
        .inner()
        .iter()
        .map(|(vote_pubkey, (stake, vote_account))| {
            let view = vote_account.vote_state_view();
            (
                *vote_pubkey,
                *stake,
                *vote_account.node_pubkey(),
                view.inflation_rewards_commission(),
                view.block_revenue_commission(),
                view.pending_delegator_rewards(),
                view.bls_pubkey_compressed(),
                view.credits(),
                *view.inflation_rewards_collector().expect("a collector"),
                *view.block_revenue_collector().expect("a collector"),
            )
        })
        .collect();
    rebuilt.sort_by_key(|entry| entry.0.to_bytes());
    let mut published_entries: Vec<_> = entries
        .iter()
        .map(|entry| {
            (
                entry.vote_pubkey,
                entry.delegated_stake,
                entry.node_pubkey,
                entry.inflation_rewards_commission_bps,
                entry.block_revenue_commission_bps,
                entry.pending_delegator_rewards,
                (entry.bls_pubkey_compressed != [0u8; 48]).then_some(entry.bls_pubkey_compressed),
                entry.accumulated_lamports,
                entry.inflation_rewards_collector,
                entry.block_revenue_collector,
            )
        })
        .collect();
    published_entries.sort_by_key(|entry| entry.0.to_bytes());
    assert_eq!(rebuilt, published_entries, "epoch {consensus_epoch}");

    // The canonical BLS signer index map of the rebuilt entry is the one the account publishes.
    let rank_map = stakes.bls_pubkey_to_rank_map();
    for entry in &entries {
        let index = rank_map
            .get_rank_for_vote_pubkey(&entry.vote_pubkey)
            .copied()
            .unwrap_or(u16::MAX);
        assert_eq!(index, entry.bls_signer_index, "signer index of {}", entry.vote_pubkey);
    }

    // And the identity mapping is the one the account publishes.
    let mut by_identity: Vec<_> = stakes
        .node_id_to_vote_accounts()
        .iter()
        .map(|(node_pubkey, accounts)| {
            let mut votes = accounts.vote_accounts.clone();
            votes.sort_unstable();
            (*node_pubkey, accounts.total_stake, votes)
        })
        .collect();
    by_identity.sort_by_key(|entry| entry.0.to_bytes());
    let mut expected: std::collections::HashMap<Pubkey, (u64, Vec<Pubkey>)> = Default::default();
    for entry in &entries {
        let node = expected.entry(entry.node_pubkey).or_default();
        node.0 += entry.delegated_stake;
        node.1.push(entry.vote_pubkey);
    }
    let mut expected: Vec<_> = expected
        .into_iter()
        .map(|(node_pubkey, (stake, mut votes))| {
            votes.sort_unstable();
            (node_pubkey, stake, votes)
        })
        .collect();
    expected.sort_by_key(|entry| entry.0.to_bytes());
    assert_eq!(by_identity, expected, "identity mapping of epoch {consensus_epoch}");
}

/// The point of round 5: the oldest entry of the manifest is gone, and the published account of the epoch before it puts it back.
#[test]
fn a_missing_manifest_entry_is_rebuilt_from_the_published_account() {
    // The intact chain first: its memory holds the epochs the manifest carries, 6 to 10.
    let chain = chain_in_epoch_9();
    let intact: Vec<u64> = {
        let mut keys: Vec<u64> = chain.bank.epoch_stakes_map().keys().copied().collect();
        keys.sort_unstable();
        keys
    };
    assert_eq!(intact, vec![6, 7, 8, 9, 10]);

    let (bank, genesis_config) = without_manifest_entry(6);
    let restored = snapshot_and_load(&bank, &genesis_config, |_| {})
        .expect("a snapshot whose manifest lost the entry of epoch 6 loads");

    // The cache is rebuilt from the account of epoch 5, and every epoch of the retained window has its entry now: the account
    // of each of the epochs 2 to 9 serves the consensus epoch after it, whether or not the manifest still had an entry.
    let mut keys: Vec<u64> = restored.epoch_stakes_map().keys().copied().collect();
    keys.sort_unstable();
    assert_eq!(keys, (3..=10).collect::<Vec<u64>>());
    for consensus_epoch in 3..=10u64 {
        check_against_the_account(&restored, consensus_epoch);
    }

    // The leader schedule of epoch 6, the one the entry serves, is what it was before the entry was lost.
    let original = leader_schedule(6, &chain.bank).expect("the schedule of epoch 6");
    let rebuilt = leader_schedule(6, &restored).expect("the schedule of epoch 6");
    assert_eq!(original, rebuilt);
}

/// The neighbours: the other entries of the manifest, and the epochs the snapshot must still serve.
#[test]
fn other_missing_manifest_entries_are_rebuilt_too() {
    for missing in [7u64, 8, 9, 10] {
        let (bank, genesis_config) = without_manifest_entry(missing);
        let restored = snapshot_and_load(&bank, &genesis_config, |_| {})
            .unwrap_or_else(|e| panic!("a snapshot without the entry of epoch {missing} must load: {e}"));
        check_against_the_account(&restored, missing);
        // The schedule of the epoch the entry serves, and of the epoch after it, are computable from what was rebuilt.
        for epoch in [missing, missing] {
            assert!(leader_schedule(epoch, &restored).is_some(), "schedule of epoch {epoch}");
        }
        let mut keys: Vec<u64> = restored.epoch_stakes_map().keys().copied().collect();
        keys.sort_unstable();
        assert_eq!(keys, (3..=10).collect::<Vec<u64>>(), "epoch {missing}");
    }

    // Removing the entry the leader schedule of the next epoch needs does not keep the snapshot from loading either: the account
    // of epoch 9 is the published snapshot for consensus in epoch 10.
    let (bank, genesis_config) = without_manifest_entry(10);
    let chain = chain_in_epoch_9();
    let original = leader_schedule(10, &chain.bank).expect("the schedule of epoch 10");
    let restored = snapshot_and_load(&bank, &genesis_config, |_| {}).unwrap();
    assert_eq!(leader_schedule(10, &restored).expect("the schedule of epoch 10"), original);
}

/// An entry that no published account can have: epoch 0 lies before the activation, so there is nothing to rebuild it from, and
/// the snapshot still loads because no consumer needs it.
#[test]
fn an_entry_no_published_account_can_have_may_be_absent() {
    // Pending at genesis: the feature turns on at the boundary into epoch 1, so A = 1 and epoch 0 has no published account.
    let genesis = test_genesis(validators(), true, true, Switch::Pending);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(2);
    chain.advance_to(chain.bank.slot() + 3);
    assert_eq!(chain.bank.epoch(), 2);
    assert!(published(&chain.bank, 0).is_none());
    let mut before: Vec<u64> = chain.bank.epoch_stakes_map().keys().copied().collect();
    before.sort_unstable();
    assert_eq!(before, vec![0, 1, 2, 3]);

    let genesis_config = chain.genesis_config.clone();
    let mut bank = chain.bank.clone();
    drop(chain);
    let bank_mut = Arc::get_mut(&mut bank).expect("the bank of the chain is ours alone");
    // The entry keyed 1 holds the stakes taken at the boundary into epoch 0, which is before the activation: no account can exist
    // for it. The entry keyed 0 is the genesis stakes for epoch zero, which no snapshot epoch serves either.
    bank_mut.remove_epoch_stakes_for_test(1);
    bank_mut.remove_epoch_stakes_for_test(0);

    let restored = snapshot_and_load(&bank, &genesis_config, |_| {})
        .expect("a snapshot without the entries no account can cover loads");
    assert!(restored.epoch_stakes(1).is_none());
    assert!(restored.epoch_stakes(0).is_none());
    // The epochs of the window are there, rebuilt from the accounts of epochs 1 and 2.
    assert!(restored.epoch_stakes(2).is_some());
    assert!(restored.epoch_stakes(3).is_some());
    check_against_the_account(&restored, 2);
    check_against_the_account(&restored, 3);
    assert!(leader_schedule(2, &restored).is_some());
    assert!(leader_schedule(3, &restored).is_some());
}

/// The same with epochs as long as on mainnet: the entry of epoch 6 is rebuilt from the published account of epoch 5 although the
/// slot history and the snapshot's own epoch stakes do not reach that far back.
#[test]
fn mainnet_epochs_a_missing_manifest_entry_is_rebuilt() {
    const SLOTS_PER_EPOCH: u64 = 432_000;
    let mut genesis = genesis();
    genesis.genesis_config.epoch_schedule =
        EpochSchedule::custom(SLOTS_PER_EPOCH, SLOTS_PER_EPOCH, false);
    genesis.genesis_config.ticks_per_slot = 1;
    let schedule = genesis.genesis_config.epoch_schedule.clone();
    let mut bank = Arc::new(Bank::new_for_tests(&genesis.genesis_config));
    let mut leaders: std::collections::HashMap<u64, solana_leader_schedule::LeaderSchedule> = Default::default();
    let mut block_at = |bank: &mut Arc<Bank>, slot: u64| {
        let (epoch, index) = schedule.get_epoch_and_slot_index(slot);
        let parent = bank.clone();
        let leader = leaders
            .entry(epoch)
            .or_insert_with(|| leader_schedule(epoch, &parent).expect("the epoch stakes of the epoch"))
            [index];
        *bank = Arc::new(Bank::new_from_parent(parent, leader, slot));
    };
    for epoch in 0..=8u64 {
        for i in 0..3u64 {
            block_at(&mut bank, schedule.get_first_slot_in_epoch(epoch) + 1 + i * 1_000);
        }
    }
    for i in 1..310u64 {
        block_at(&mut bank, schedule.get_first_slot_in_epoch(9) + i);
    }
    let last_slot = schedule.get_first_slot_in_epoch(9) + 310;
    let (epoch, index) = schedule.get_epoch_and_slot_index(last_slot);
    let leader = leaders[&epoch][index];
    let mut bank = Arc::new(Bank::new_from_parent(bank.clone(), leader, last_slot));
    assert_eq!(bank.epoch(), 9);
    assert!(published(&bank, 5).is_some(), "the account of epoch 5 is in the window");
    let bank_mut = Arc::get_mut(&mut bank).expect("the bank is ours alone");
    bank_mut.remove_epoch_stakes_for_test(6);

    let restored = snapshot_and_load(&bank, &genesis.genesis_config, |_| {})
        .expect("the snapshot loads with the entry of epoch 6 rebuilt from the account of epoch 5");
    check_against_the_account(&restored, 6);
    assert!(leader_schedule(6, &restored).is_some());
    let mut keys: Vec<u64> = restored.epoch_stakes_map().keys().copied().collect();
    keys.sort_unstable();
    assert_eq!(keys, (3..=10).collect::<Vec<u64>>());
}

/// A snapshot taken in the activation epoch itself. The entry for the epoch the bank is in is required and no account can supply
/// it (epoch 0 is before the activation), so a snapshot without it is refused; the entry of the genesis stakes for epoch zero,
/// which no snapshot epoch serves at all, may be gone and the snapshot loads.
#[test]
fn a_snapshot_in_the_activation_epoch() {
    let genesis = test_genesis(validators(), true, true, Switch::Pending);
    let chain_at_the_activation_epoch = || {
        let mut chain = Chain::new(&genesis);
        chain.advance_to_epoch(1);
        chain.advance_to(chain.bank.slot() + 2);
        assert_eq!(chain.bank.epoch(), 1);
        assert!(feature_active(&chain.bank));
        chain
    };
    let chain = chain_at_the_activation_epoch();
    assert!(published(&chain.bank, 0).is_none(), "epoch 0 is before the activation");
    assert!(published(&chain.bank, 1).is_some());
    let mut keys: Vec<u64> = chain.bank.epoch_stakes_map().keys().copied().collect();
    keys.sort_unstable();
    assert_eq!(keys, vec![0, 1, 2]);

    // The entry the bank needs (consensus in epoch 1) cannot be rebuilt from anything.
    let genesis_config = chain.genesis_config.clone();
    let mut bank = chain.bank.clone();
    drop(chain);
    Arc::get_mut(&mut bank)
        .expect("the bank is ours alone")
        .remove_epoch_stakes_for_test(1);
    let error = snapshot_and_load(&bank, &genesis_config, |_| {})
        .err()
        .unwrap_or_else(|| "a snapshot without the stakes of the epoch it is in must be refused".to_string());
    assert!(error.contains("epoch 1"), "{error}");

    // The entry of the genesis stakes for epoch zero serves no snapshot epoch and is not required: its absence is allowed.
    let chain = chain_at_the_activation_epoch();
    let genesis_config = chain.genesis_config.clone();
    let mut bank = chain.bank.clone();
    drop(chain);
    Arc::get_mut(&mut bank)
        .expect("the bank is ours alone")
        .remove_epoch_stakes_for_test(0);
    let restored = snapshot_and_load(&bank, &genesis_config, |_| {})
        .expect("a snapshot without the entry of epoch 0 loads");
    assert!(restored.epoch_stakes(0).is_none());
    assert!(restored.epoch_stakes(1).is_some());
    assert!(restored.epoch_stakes(2).is_some());
    check_against_the_account(&restored, 2);
    assert!(leader_schedule(1, &restored).is_some());
    assert!(leader_schedule(2, &restored).is_some());
}
