// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The four cases of the second round, one test each: what a snapshot must be refused for, and the one case where a missing
//! account is right.

use {
    solana_runtime::{
        bank::{Bank, SlotLeader},
        epoch_stakes::VersionedEpochStakes,
    },
    stakes_tests::*,
    std::sync::Arc,
};

fn two_validators() -> Vec<ValidatorSetup> {
    vec![
        ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
        ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
    ]
}

/// A chain with a block in every epoch, the feature on since genesis, in the middle of epoch 9.
fn chain_in_the_middle_of_epoch_9() -> Chain {
    let genesis = test_genesis(two_validators(), true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(9);
    chain.advance_to(chain.bank.slot() + 4);
    assert_eq!(chain.bank.epoch(), 9);
    // Every epoch published its snapshot; at epoch 9 the window is 2..=9 and epochs 0 and 1 are closed.
    for epoch in 0..=9u64 {
        assert_eq!(
            published(&chain.bank, epoch).is_some(),
            epoch >= 2,
            "epoch {epoch}"
        );
    }
    chain
}

/// 1. An epoch that is still within retention and published its snapshot, whose account is missing from the snapshot, is refused.
#[test]
fn a_missing_account_of_an_epoch_that_published_is_refused() {
    // The control: the chain as it is loads.
    let chain = chain_in_the_middle_of_epoch_9();
    assert!(snapshot_and_load(&chain.bank, &chain.genesis_config, |_| {}).is_ok());

    for missing in [2u64, 4] {
        let chain = chain_in_the_middle_of_epoch_9();
        let error = snapshot_and_load(&chain.bank, &chain.genesis_config, |bank| {
            remove_epoch_stakes_account(bank, missing)
        })
        .err()
        .unwrap_or_else(|| panic!("a snapshot without the account of epoch {missing} must be refused"));
        assert!(
            error.contains(&format!("epoch {missing} published its snapshot")) && error.contains("no epoch stakes account"),
            "{error}"
        );
    }
    // The same for the last epoch of the window and for one that has no epoch stakes in the snapshot any more.
    for missing in [9u64, 5] {
        let chain = chain_in_the_middle_of_epoch_9();
        assert!(
            snapshot_and_load(&chain.bank, &chain.genesis_config, |bank| {
                remove_epoch_stakes_account(bank, missing)
            })
            .is_err(),
            "a snapshot without the account of epoch {missing} must be refused"
        );
    }
}

/// 2. Money in an account of the system program at the address of an epoch that published is not a published snapshot.
#[test]
fn a_placeholder_where_an_epoch_published_is_refused() {
    let chain = chain_in_the_middle_of_epoch_9();
    let error = snapshot_and_load(&chain.bank, &chain.genesis_config, |bank| {
        replace_epoch_stakes_account_with_placeholder(bank, 3)
    })
    .err()
    .unwrap_or_else(|| "the snapshot loaded".to_string());
    assert!(error.contains("epoch 3 published its snapshot"), "{error}");

    // The same at an address of an epoch that is retained and published, with money on it that no one published over.
    let chain = chain_in_the_middle_of_epoch_9();
    assert!(
        snapshot_and_load(&chain.bank, &chain.genesis_config, |bank| {
            replace_epoch_stakes_account_with_placeholder(bank, 9)
        })
        .is_err()
    );
}

/// The snapshot's own epoch stakes for the consensus epoch `consensus_epoch`, with the total stake of one identity moved by one
/// lamport, as a snapshot whose manifest has been changed would carry.
fn with_a_corrupt_identity_stake(mut chain: Chain, consensus_epoch: u64) -> (Arc<Bank>, solana_genesis_config::GenesisConfig) {
    let genesis_config = chain.genesis_config.clone();
    let mut bank = chain.bank.clone();
    drop(chain);
    let bank_mut = Arc::get_mut(&mut bank).expect("the bank of the chain is ours alone");
    let stakes = bank_mut
        .epoch_stakes(consensus_epoch)
        .unwrap_or_else(|| panic!("the snapshot carries the epoch stakes of epoch {consensus_epoch}"))
        .clone();
    let VersionedEpochStakes::Current {
        stakes,
        total_stake,
        node_id_to_vote_accounts,
        epoch_authorized_voters,
        bls_pubkey_to_rank_map,
    } = stakes;
    let mut node_id_to_vote_accounts = (*node_id_to_vote_accounts).clone();
    let accounts = node_id_to_vote_accounts
        .values_mut()
        .next()
        .expect("at least one validator identity");
    accounts.total_stake += 1;
    bank_mut.set_epoch_stakes_for_test(
        consensus_epoch,
        VersionedEpochStakes::Current {
            stakes,
            total_stake,
            node_id_to_vote_accounts: Arc::new(node_id_to_vote_accounts),
            epoch_authorized_voters,
            bls_pubkey_to_rank_map,
        },
    );
    (bank, genesis_config)
}

/// 3. The manifest's own identity stakes say something else than the published account of the same epoch: refused, not corrected.
#[test]
fn a_manifest_that_disagrees_about_an_identity_is_refused() {
    for snapshot_epoch in [9u64, 10] {
        let genesis = test_genesis(two_validators(), true, true, Switch::AtGenesis);
        let mut chain = Chain::new(&genesis);
        chain.advance_to_epoch(snapshot_epoch);
        chain.advance_to(chain.bank.slot() + 4);
        // The epoch stakes of the snapshot epoch serve the consensus epoch after it, and the snapshot carries the ones of the
        // epochs before too.
        for consensus_epoch in [snapshot_epoch + 1, snapshot_epoch - 3] {
            let chain = Chain::new(&genesis);
            let mut chain = chain;
            chain.advance_to_epoch(snapshot_epoch);
            chain.advance_to(chain.bank.slot() + 4);
            let (bank, genesis_config) = with_a_corrupt_identity_stake(chain, consensus_epoch);
            let error = snapshot_and_load(&bank, &genesis_config, |_| {})
                .err()
                .unwrap_or_else(|| {
                    panic!(
                        "a snapshot of epoch {snapshot_epoch} whose manifest of epoch {consensus_epoch} names another stake of an \
                         identity must be refused"
                    )
                });
            assert!(
                error.contains("identity stakes") || error.contains("refused"),
                "{error}"
            );
        }
    }
}

/// 4. A chain set forward by a warp over epochs without blocks has no snapshots for them, and the snapshot of such a chain loads.
#[test]
fn a_warp_over_epochs_without_blocks_loads() {
    let genesis = test_genesis(two_validators(), true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(2);
    let parent = chain.bank.clone();
    let slot = chain.genesis_config.epoch_schedule.get_first_slot_in_epoch(6);
    let warp = Bank::warp_from_parent(parent, SlotLeader::default(), slot);
    let mut chain = Chain {
        bank: Arc::new(warp),
        genesis_config: chain.genesis_config.clone(),
        mint: chain.mint.insecure_clone(),
    };
    chain.advance_to(slot + 6);
    assert_eq!(chain.bank.epoch(), 6);
    // The accounts of epoch 2 and of epoch 6 are there, epochs 3 to 5 had no blocks at all.
    assert!(published(&chain.bank, 2).is_some());
    assert!(published(&chain.bank, 6).is_some());
    for skipped in 3..6u64 {
        assert!(published(&chain.bank, skipped).is_none(), "epoch {skipped}");
    }

    let restored = snapshot_and_load(&chain.bank, &chain.genesis_config, |_| {})
        .expect("the snapshot of a chain that jumped over epochs must load");
    assert_eq!(restored.slot(), chain.bank.slot());
    assert_eq!(restored.hash(), chain.bank.hash());
    assert!(published(&restored, 2).is_some());
    assert!(published(&restored, 6).is_some());
    for skipped in 3..6u64 {
        assert!(published(&restored, skipped).is_none(), "epoch {skipped}");
    }

    // The same chain without the feature loads as it always did.
    let genesis = test_genesis(two_validators(), true, true, Switch::Off);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(2);
    let parent = chain.bank.clone();
    let slot = chain.genesis_config.epoch_schedule.get_first_slot_in_epoch(6);
    let warp = Bank::warp_from_parent(parent, SlotLeader::default(), slot);
    let mut chain = Chain {
        bank: Arc::new(warp),
        genesis_config: chain.genesis_config.clone(),
        mint: chain.mint.insecure_clone(),
    };
    chain.advance_to(slot + 6);
    assert!(!feature_active(&chain.bank));
    let restored = snapshot_and_load(&chain.bank, &chain.genesis_config, |_| {}).unwrap();
    assert_eq!(restored.hash(), chain.bank.hash());
    for epoch in 0..7u64 {
        assert!(published(&restored, epoch).is_none());
    }
}
