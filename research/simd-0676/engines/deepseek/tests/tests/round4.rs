// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Round 4: an account of the epoch stakes owner at the address of an epoch the runtime never published is expired all the same
//! once its epoch is below the retained range - whether the epoch comes after the activation and had no blocks, or lies before
//! the activation.

use {
    solana_account::{Account, AccountSharedData, ReadableAccount},
    solana_keypair::Keypair,
    solana_runtime::{bank::Bank, leader_schedule_utils::leader_schedule},
    solana_signer::Signer,
    stakes_tests::*,
    std::sync::Arc,
};

/// A genesis configuration with an account of the epoch stakes owner, with a balance and no data, at the address of `epoch`.
fn genesis_with_owner_account(switch: Switch, epoch: u64, lamports: u64) -> TestGenesis {
    let mut genesis = test_genesis(
        vec![
            ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
        ],
        true,
        true,
        switch,
    );
    genesis.genesis_config.accounts.insert(
        epoch_stakes_address(epoch),
        Account {
            lamports,
            data: Vec::new(),
            owner: EPOCH_STAKES_OWNER,
            executable: false,
            rent_epoch: 0,
        },
    );
    genesis
}

fn balance(bank: &Bank, epoch: u64) -> Option<u64> {
    bank.get_account(&epoch_stakes_address(epoch)).map(|a| a.lamports())
}

/// (a) The epoch comes after the activation and had no blocks: the account the genesis file holds there is expired once the epoch
/// falls below the retained range, and is cleared then.
#[test]
fn an_account_after_the_activation_in_an_epoch_without_blocks_is_closed() {
    // The feature is pending at genesis, so it turns on at the boundary into epoch 1: A = 1.
    let lamports = 7 * LAMPORTS_PER_SOL;
    let genesis = genesis_with_owner_account(Switch::Pending, 3, lamports);
    let mut chain = Chain::new(&genesis);
    assert_eq!(balance(&chain.bank, 3), Some(lamports), "the genesis file holds it");

    // The activation boundary: the retained range is 1..=1 and epoch 3 is above it, so nothing is closed.
    chain.advance_to_epoch(1);
    assert!(feature_active(&chain.bank));
    assert_eq!(balance(&chain.bank, 3), Some(lamports));

    // A jump to epoch 5: epochs 2, 3 and 4 have no blocks. The retained range is max(1, 5 - 7) = 1 ..= 5, still above epoch 3.
    let slot = chain.genesis_config.epoch_schedule.get_first_slot_in_epoch(5) + 1;
    chain.jump_to(slot);
    assert_eq!(chain.bank.epoch(), 5);
    assert!(published(&chain.bank, 5).is_some());
    assert_eq!(balance(&chain.bank, 3), Some(lamports), "epoch 3 is still in the window");

    // A jump to epoch 12: the retained range is 5..=12, so epoch 3 is expired.
    let slot = chain.genesis_config.epoch_schedule.get_first_slot_in_epoch(12) + 1;
    chain.jump_to(slot);
    assert_eq!(chain.bank.epoch(), 12);
    assert_eq!(balance(&chain.bank, 3), None, "the account of epoch 3 is cleared");
    assert!(
        published(&chain.bank, 5).is_some(),
        "epoch 5 is the lower bound of the range and is kept"
    );
    assert!(published(&chain.bank, 12).is_some());
    assert_eq!(
        chain.bank.capitalization(),
        chain.bank.calculate_capitalization_for_tests(),
        "the whole balance of the cleared account was burnt"
    );
}

/// (b) The epoch lies before the activation: the account the genesis file holds there is expired at the very first boundary,
/// although the runtime never published anything for that epoch.
#[test]
fn an_account_before_the_activation_is_closed() {
    let lamports = 7 * LAMPORTS_PER_SOL;
    // A = 1: the feature turns on at the boundary into epoch 1, so epoch 0 lies before the activation.
    let mut chain = Chain::new(&genesis_with_owner_account(Switch::Pending, 0, lamports));
    // The same chain without the account of the owner, for the accounting.
    let mut control = Chain::new(&test_genesis(
        vec![
            ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
        ],
        true,
        true,
        Switch::Pending,
    ));
    assert_eq!(balance(&chain.bank, 0), Some(lamports));
    assert_eq!(
        chain.bank.capitalization(),
        control.bank.capitalization() + lamports,
        "the genesis file holds the account with its balance"
    );
    assert_eq!(chain.bank.capitalization(), chain.bank.calculate_capitalization_for_tests());

    // The activation boundary: the retained range is 1..=1, so epoch 0 is below it.
    chain.advance_to_epoch(1);
    control.advance_to_epoch(1);
    assert!(feature_active(&chain.bank));
    assert_eq!(balance(&chain.bank, 0), None, "the account of epoch 0 before the activation is cleared");
    assert!(published(&chain.bank, 1).is_some());
    assert_eq!(
        chain.bank.capitalization(),
        control.bank.capitalization(),
        "the whole balance of the cleared account is burnt: nothing of it is left"
    );
    assert_eq!(chain.bank.capitalization(), chain.bank.calculate_capitalization_for_tests());

    // It stays cleared, and later boundaries do not bring it back.
    for epoch in 2..=4u64 {
        chain.advance_to_epoch(epoch);
        assert_eq!(balance(&chain.bank, 0), None);
        assert_eq!(chain.bank.capitalization(), chain.bank.calculate_capitalization_for_tests());
    }
}

/// Put an account of the epoch stakes owner at the address of `epoch` into the bank, the way a genesis file or another state
/// could hold it, and keep the capitalization in step.
fn add_owner_account(bank: &Arc<Bank>, epoch: u64, lamports: u64) {
    let address = epoch_stakes_address(epoch);
    let account = AccountSharedData::new(lamports, 0, &EPOCH_STAKES_OWNER);
    bank.store_account(&address, &account);
    bank.set_capitalization_for_tests(bank.capitalization() + lamports);
}

/// The same account after a snapshot: loading a state that holds it does not keep it for good, the next boundary clears it.
#[test]
fn an_account_before_the_activation_is_closed_after_a_snapshot_is_loaded() {
    let lamports = 3 * LAMPORTS_PER_SOL;
    // A = 1 again; no account before the activation in the genesis, the snapshot is the one that holds it.
    let genesis = test_genesis(
        vec![
            ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
        ],
        true,
        true,
        Switch::Pending,
    );
    // Two chains of the same blocks: the snapshot of one of them holds an account of the owner at epoch 0, the other does not.
    let chain_in_the_middle_of_epoch_3 = || {
        let mut chain = Chain::new(&genesis);
        chain.advance_to_epoch(3);
        chain.advance_to(chain.bank.slot() + 3);
        assert_eq!(chain.bank.epoch(), 3);
        assert!(feature_active(&chain.bank));
        chain
    };
    let chain = chain_in_the_middle_of_epoch_3();
    let restored = snapshot_and_load(&chain.bank, &chain.genesis_config, |bank| {
        add_owner_account(bank, 0, lamports);
    })
    .expect("a snapshot that holds an account of the owner before the activation loads");
    let chain_control = chain_in_the_middle_of_epoch_3();
    let control = snapshot_and_load(&chain_control.bank, &chain_control.genesis_config, |_| {})
        .expect("the same snapshot without the account loads");

    assert_eq!(balance(&restored, 0), Some(lamports), "the snapshot carried it in");
    assert_eq!(restored.capitalization(), restored.calculate_capitalization_for_tests());
    assert_eq!(control.capitalization() + lamports, restored.capitalization());
    assert_eq!(balance(&control, 0), None);

    // The next boundary, into epoch 4: the retained range is max(1, 4 - 7) = 1 ..= 4, so epoch 0 is expired.
    let child_at_the_boundary = |bank: Bank| -> Arc<Bank> {
        let bank = Arc::new(bank);
        let slot = bank.epoch_schedule().get_first_slot_in_epoch(4);
        let leader = leader_schedule(4, &bank).expect("the epoch stakes of epoch 4")[0];
        Arc::new(Bank::new_from_parent(bank.clone(), leader, slot))
    };
    let next = child_at_the_boundary(restored);
    let next_control = child_at_the_boundary(control);
    assert_eq!(next.epoch(), 4);
    assert_eq!(balance(&next, 0), None, "the account of epoch 0 is cleared at the next boundary");
    assert!(published(&next, 4).is_some());
    assert_eq!(next.capitalization(), next.calculate_capitalization_for_tests());
    assert_eq!(
        next.capitalization(),
        next_control.capitalization(),
        "the balance of the cleared account is burnt, and nothing else changed"
    );
    assert_eq!(next.hash(), next_control.hash(), "the two chains are one state again");
    let _ = Keypair::new();
}
