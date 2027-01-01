// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Round 6: a chain that was itself loaded from a snapshot makes snapshots that have to load again, in the same engine and in the
//! engine of a validator that never restarted.

use {
    solana_account::ReadableAccount,
    solana_runtime::{bank::Bank, leader_schedule_utils::leader_schedule},
    solana_signer::Signer,
    stakes_tests::*,
    std::sync::Arc,
};

fn validators() -> Vec<ValidatorSetup> {
    vec![
        ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
        ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
    ]
}

fn genesis() -> TestGenesis {
    test_genesis(validators(), true, true, Switch::AtGenesis)
}

/// One block more on a bank: the child at the next slot, with the leader the epoch stakes name for it.
fn next_block(bank: &Arc<Bank>) -> Arc<Bank> {
    let slot = bank.slot() + 1;
    let (epoch, index) = bank.epoch_schedule().get_epoch_and_slot_index(slot);
    let leader = leader_schedule(epoch, bank)
        .unwrap_or_else(|| panic!("the bank has the epoch stakes of epoch {epoch}"))[index];
    Arc::new(Bank::new_from_parent(bank.clone(), leader, slot))
}

fn keys(bank: &Bank) -> Vec<u64> {
    let mut keys: Vec<u64> = bank.epoch_stakes_map().keys().copied().collect();
    keys.sort_unstable();
    keys
}

/// The point of round 6: the snapshot of a chain that was loaded from a snapshot has to load again.
#[test]
fn a_snapshot_of_a_restored_chain_loads_again() {
    let genesis = genesis();
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(10);
    chain.advance_to(chain.bank.slot() + 3);
    let genesis_config = chain.genesis_config.clone();
    assert_eq!(keys(&chain.bank), vec![7, 8, 9, 10, 11]);

    let restored = snapshot_and_load(&chain.bank, &genesis_config, |_| {})
        .expect("the snapshot of a chain that never restarted loads");
    assert_eq!(keys(&restored), (4..=11).collect::<Vec<u64>>());

    let next = next_block(&Arc::new(restored));
    let again = snapshot_and_load(&next, &genesis_config, |_| {})
        .expect("a snapshot of a chain that was loaded from a snapshot must load");
    assert_eq!(again.slot(), next.slot());
    assert_eq!(again.hash(), next.hash());
    assert_eq!(keys(&again), (4..=11).collect::<Vec<u64>>());
}

/// Everything an epoch stakes entry says, in a form two banks can be compared on: the stake, identity, commissions, pending
/// rewards, BLS key and credits of every vote account, the canonical signer indices, the identity mapping and the authorized voters.
fn stakes_summary(bank: &Bank, epoch: u64) -> Option<String> {
    let stakes = bank.epoch_stakes(epoch)?;
    let vote_accounts = stakes.stakes().vote_accounts();
    let mut entries: Vec<_> = vote_accounts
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
            )
        })
        .collect();
    entries.sort_by_key(|entry| entry.0.to_bytes());
    let rank_map = stakes.bls_pubkey_to_rank_map();
    let indices: Vec<u16> = entries
        .iter()
        .map(|entry| {
            rank_map
                .get_rank_for_vote_pubkey(&entry.0)
                .copied()
                .unwrap_or(u16::MAX)
        })
        .collect();
    let mut identities: Vec<_> = stakes
        .node_id_to_vote_accounts()
        .iter()
        .map(|(node, accounts)| {
            let mut votes = accounts.vote_accounts.clone();
            votes.sort_unstable();
            (*node, accounts.total_stake, votes)
        })
        .collect();
    identities.sort_by_key(|entry| entry.0.to_bytes());
    let mut voters: Vec<_> = stakes
        .epoch_authorized_voters()
        .iter()
        .map(|(vote, voter)| (*vote, *voter))
        .collect();
    voters.sort_by_key(|entry| entry.0.to_bytes());
    Some(format!(
        "total {} entries {:?} indices {:?} identities {:?} voters {:?}",
        stakes.total_stake(),
        entries,
        indices,
        identities,
        voters
    ))
}

/// The epoch stakes of `consensus_epoch` say what the published account of the epoch before it says.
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
}

/// A snapshot of a chain that never restarted, and a snapshot of one that did, load in either engine: the chain of the restarted
/// validator carries epoch stakes that were made from an account alone, and the other validator has to accept them.
#[test]
fn snapshots_are_interchangeable_between_a_restarted_and_a_fresh_validator() {
    let genesis = genesis();
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(10);
    chain.advance_to(chain.bank.slot() + 3);
    let genesis_config = chain.genesis_config.clone();
    let fresh = chain.bank.clone();
    assert_eq!(keys(&fresh), vec![7, 8, 9, 10, 11]);

    // The restarted validator: the state of `fresh`, loaded from its snapshot.
    let restarted = Arc::new(
        snapshot_and_load(&fresh, &genesis_config, |_| {}).expect("the first load"),
    );
    assert_eq!(restarted.hash(), fresh.hash());
    assert_eq!(keys(&restarted), (4..=11).collect::<Vec<u64>>());

    // Both make the same block, and both save a snapshot of it.
    let fresh_next = next_block(&fresh);
    let restarted_next = next_block(&restarted);
    assert_eq!(keys(&restarted_next), (4..=11).collect::<Vec<u64>>());
    assert_eq!(keys(&restarted_next), (4..=11).collect::<Vec<u64>>());

    // The restarted validator's snapshot loads in the engine of the validator that never restarted, and the other way round.
    let of_the_restarted = snapshot_and_load(&restarted_next, &genesis_config, |_| {})
        .expect("the snapshot of a restarted validator loads in a validator that never restarted");
    let of_the_fresh = snapshot_and_load(&fresh_next, &genesis_config, |_| {})
        .expect("the snapshot of a validator that never restarted loads in a restarted one");
    // Each snapshot loads into the very state it was taken from, and the two states are the one chain's.
    assert_eq!(of_the_restarted.hash(), restarted_next.hash());
    assert_eq!(of_the_fresh.hash(), fresh_next.hash());
    assert_eq!(restarted_next.hash(), fresh_next.hash());
    for (name, bank) in [("of the restarted", &of_the_restarted), ("of the fresh", &of_the_fresh)] {
        assert_eq!(bank.hash(), fresh_next.hash(), "{name}");
        assert_eq!(keys(bank), (4..=11).collect::<Vec<u64>>(), "{name}");
    }
    // What they hold afterwards is the same.
    for epoch in 4..=11u64 {
        assert_eq!(
            stakes_summary(&of_the_restarted, epoch),
            stakes_summary(&of_the_fresh, epoch),
            "epoch {epoch}"
        );
    }
    // And the epochs the account alone rebuilt say what the account says.
    for epoch in 4..=6u64 {
        check_against_the_account(&of_the_restarted, epoch);
        check_against_the_account(&of_the_fresh, epoch);
    }
    // The epochs the snapshot's own epoch stakes still carried are the ones the fresh chain had all along.
    for epoch in 7..=11u64 {
        assert_eq!(
            stakes_summary(&of_the_restarted, epoch),
            stakes_summary(&fresh, epoch),
            "epoch {epoch}"
        );
    }
}

/// Loaded again and again: every snapshot of a loaded chain loads in turn, and leaves the same memory.
#[test]
fn a_snapshot_loads_again_and_again() {
    let genesis = genesis();
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(10);
    chain.advance_to(chain.bank.slot() + 3);
    let genesis_config = chain.genesis_config.clone();

    let mut bank = chain.bank.clone();
    let mut seen: Option<Vec<Option<String>>> = None;
    for round in 1..=3 {
        let restored = Arc::new(
            snapshot_and_load(&bank, &genesis_config, |_| {})
                .unwrap_or_else(|e| panic!("round {round}: {e}")),
        );
        assert_eq!(restored.hash(), bank.hash(), "round {round}");
        assert_eq!(keys(&restored), (4..=11).collect::<Vec<u64>>(), "round {round}");
        let summary: Vec<_> = (4..=11u64).map(|epoch| stakes_summary(&restored, epoch)).collect();
        if let Some(seen) = &seen {
            assert_eq!(&summary, seen, "round {round} holds what the round before held");
        }
        seen = Some(summary);
        for epoch in 4..=6u64 {
            check_against_the_account(&restored, epoch);
        }
        // One more block, and around again.
        bank = next_block(&restored);
    }
}

/// The same with an incremental snapshot on top: a full snapshot of a loaded chain, then an incremental one over the boundary
/// that follows, and both loaded together.
#[test]
fn an_incremental_snapshot_of_a_restored_chain_loads() {
    let genesis = genesis();
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(9);
    chain.advance_to(chain.bank.slot() + 3);
    let genesis_config = chain.genesis_config.clone();
    let restored = Arc::new(snapshot_and_load(&chain.bank, &genesis_config, |_| {}).expect("the first load"));

    // The loaded chain goes on over the boundary into epoch 10.
    restored.fill_bank_with_ticks_for_tests();
    restored.freeze();
    let mut bank = restored.clone();
    while bank.epoch() < 10 {
        bank = next_block(&bank);
    }
    bank = next_block(&next_block(&bank));
    assert_eq!(bank.epoch(), 10);
    assert!(published(&bank, 10).is_some());

    let again = snapshot_and_load_incremental(&restored, &bank, &genesis_config)
        .expect("a full and an incremental snapshot of a restored chain load");
    assert_eq!(again.slot(), bank.slot());
    assert_eq!(again.hash(), bank.hash());
    assert_eq!(keys(&again), (4..=11).collect::<Vec<u64>>());
    for epoch in 4..=6u64 {
        check_against_the_account(&again, epoch);
    }
    for epoch in 2..=9u64 {
        assert_eq!(
            published(&again, epoch).map(|a| a.data().to_vec()),
            published(&bank, epoch).map(|a| a.data().to_vec()),
            "epoch {epoch}"
        );
    }
}
