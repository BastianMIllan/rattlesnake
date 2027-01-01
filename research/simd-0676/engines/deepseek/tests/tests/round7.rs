// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Round 7: an account at the address of an epoch in which the chain had no blocks is not a published snapshot, and no cache
//! entry for the epoch after it may come of it - "no snapshot is taken for that epoch", and "a funded PDA alone does not prove
//! publication".

use {
    solana_account::{AccountSharedData, ReadableAccount},
    solana_epoch_schedule::EpochSchedule,
    solana_genesis_config::GenesisConfig,
    solana_runtime::{
        bank::{Bank, SlotLeader},
        leader_schedule_utils::leader_schedule,
    },
    stakes_tests::*,
    std::sync::Arc,
};

const SLOTS_PER_EPOCH: u64 = 32;

fn validators() -> Vec<ValidatorSetup> {
    vec![
        ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
        ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
    ]
}

fn genesis() -> TestGenesis {
    test_genesis(validators(), true, true, Switch::AtGenesis)
}

fn keys(bank: &Bank) -> Vec<u64> {
    let mut keys: Vec<u64> = bank.epoch_stakes_map().keys().copied().collect();
    keys.sort_unstable();
    keys
}

/// A chain of the test: blocks in every epoch of 0..9 except the ones in `skipped` (set forward over those by a warp), three
/// blocks to an epoch, stopped in the middle of epoch 9.
fn chain_with_skipped_epochs(genesis: &TestGenesis, skipped: &[u64]) -> Chain {
    let schedule: EpochSchedule = genesis.genesis_config.epoch_schedule.clone();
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
    let mut epoch = 0u64;
    while epoch < 9 {
        if skipped.contains(&epoch) {
            // Set forward over the whole run of epochs without blocks, into the first one after it.
            let mut next = epoch;
            while next < 9 && skipped.contains(&next) {
                next += 1;
            }
            let parent = bank.clone();
            bank = Arc::new(Bank::warp_from_parent(
                parent,
                SlotLeader::default(),
                schedule.get_first_slot_in_epoch(next),
            ));
            epoch = next;
            assert_eq!(bank.epoch(), epoch);
            if epoch < 9 {
                for i in 1..4u64 {
                    block_at(&mut bank, schedule.get_first_slot_in_epoch(epoch) + i);
                }
            }
            epoch += 1;
            continue;
        }
        let first_slot = schedule.get_first_slot_in_epoch(epoch);
        for i in 1..4u64 {
            block_at(&mut bank, first_slot + i);
        }
        epoch += 1;
    }
    assert_eq!(bank.epoch(), 8);
    let slot = schedule.get_first_slot_in_epoch(9) + 3;
    block_at(&mut bank, slot);
    assert_eq!(bank.epoch(), 9);
    Chain {
        bank,
        genesis_config: genesis.genesis_config.clone(),
        mint: genesis.mint.insecure_clone(),
    }
}

/// Put a well-formed account of the epoch stakes owner, with enough lamports, at the address of `epoch`.
fn put_a_well_formed_account(bank: &Arc<Bank>, epoch: u64, template_epoch: u64) {
    let template = published(bank, template_epoch)
        .unwrap_or_else(|| panic!("a published account of epoch {template_epoch} to copy the shape of"));
    let mut data = template.data().to_vec();
    data[8..16].copy_from_slice(&epoch.to_le_bytes());
    let lamports = bank.get_minimum_balance_for_rent_exemption(data.len()) + 5 * LAMPORTS_PER_SOL;
    let mut account = AccountSharedData::new(lamports, data.len(), &EPOCH_STAKES_OWNER);
    account.set_data_from_slice(&data);
    bank.store_account(&epoch_stakes_address(epoch), &account);
    bank.set_capitalization_for_tests(bank.capitalization() + lamports);
}

/// The point of round 7: the chain had no blocks in epoch 4, so it never published a snapshot for it; an account at that address
/// with the owner and the shape of one is not a published snapshot, and no stakes for consensus epoch 5 may come of it.
#[test]
fn an_account_at_an_epoch_without_blocks_gives_no_stakes() {
    let genesis = genesis();
    let mut chain = chain_with_skipped_epochs(&genesis, &[4]);
    assert!(published(&chain.bank, 4).is_none(), "epoch 4 has no blocks and no snapshot");
    assert!(published(&chain.bank, 5).is_some());
    assert!(
        !keys(&chain.bank).contains(&5),
        "the chain's own stakes have no entry for consensus epoch 5: {:?}",
        keys(&chain.bank)
    );

    // Somebody puts an account with the right owner and a well-formed body at the address of epoch 4.
    let bank = chain.bank.clone();
    put_a_well_formed_account(&bank, 4, 5);

    let restored = snapshot_and_load(&bank, &chain.genesis_config, |_| {})
        .expect("the snapshot loads");
    assert_eq!(restored.hash(), bank.hash());
    assert!(
        restored.epoch_stakes(5).is_none(),
        "no stakes for consensus epoch 5: the chain never selected any, and the account of epoch 4 is not a published snapshot"
    );
    // And the account itself is left where it is, owned by the owner, for closure to burn when it falls below the window.
    let account = restored.get_account(&epoch_stakes_address(4)).expect("the account is still there");
    assert_eq!(*account.owner(), EPOCH_STAKES_OWNER);
}

/// One block more on a bank.
fn next_block(bank: &Arc<Bank>) -> Arc<Bank> {
    let slot = bank.slot() + 1;
    let (epoch, index) = bank.epoch_schedule().get_epoch_and_slot_index(slot);
    let leader = leader_schedule(epoch, bank)
        .unwrap_or_else(|| panic!("the bank has the epoch stakes of epoch {epoch}"))[index];
    Arc::new(Bank::new_from_parent(bank.clone(), leader, slot))
}

/// Two epochs without blocks, an account of the owner at the address of each of them: no stakes for the epochs after them, and
/// nothing of them in the manifest of the next snapshot either.
#[test]
fn accounts_at_two_epochs_without_blocks_give_no_stakes() {
    let genesis = genesis();
    let chain = chain_with_skipped_epochs(&genesis, &[3, 4]);
    assert!(published(&chain.bank, 3).is_none());
    assert!(published(&chain.bank, 4).is_none());
    assert!(published(&chain.bank, 5).is_some());
    let genesis_config = chain.genesis_config.clone();
    assert_eq!(keys(&chain.bank), vec![6, 7, 8, 9, 10]);

    let bank = chain.bank.clone();
    put_a_well_formed_account(&bank, 3, 5);
    put_a_well_formed_account(&bank, 4, 6);
    let restored = Arc::new(
        snapshot_and_load(&bank, &genesis_config, |_| {}).expect("the snapshot loads"),
    );
    assert!(restored.epoch_stakes(4).is_none());
    assert!(restored.epoch_stakes(5).is_none());
    // Epoch 2 had blocks and its account is there, so its consensus epoch 3 is rebuilt; epochs 6 to 10 are the chain's own.
    assert_eq!(keys(&restored), vec![3, 6, 7, 8, 9, 10]);

    // The next snapshot of the loaded chain carries nothing of them either, and loads in turn.
    let next = next_block(&restored);
    let again = snapshot_and_load(&next, &genesis_config, |_| {})
        .expect("the snapshot of the loaded chain loads");
    assert!(again.epoch_stakes(4).is_none());
    assert!(again.epoch_stakes(5).is_none());
    assert_eq!(keys(&again), vec![3, 6, 7, 8, 9, 10]);
    let manifest = again.epoch_stakes_map();
    assert!(!manifest.contains_key(&4) && !manifest.contains_key(&5));

    // The accounts of the two epochs are still there, owned by the owner.
    for epoch in [3u64, 4] {
        let account = again
            .get_account(&epoch_stakes_address(epoch))
            .unwrap_or_else(|| panic!("the account of epoch {epoch} is still there"));
        assert_eq!(*account.owner(), EPOCH_STAKES_OWNER);
    }
}

/// Round 5 stands: an entry the manifest lost, for an epoch in which the chain did have blocks, is still rebuilt from the account.
#[test]
fn an_entry_lost_for_an_epoch_that_published_is_still_rebuilt() {
    let genesis = genesis();
    let chain = chain_with_skipped_epochs(&genesis, &[4]);
    let genesis_config = chain.genesis_config.clone();
    let mut bank = chain.bank.clone();
    drop(chain);
    let bank_mut = Arc::get_mut(&mut bank).expect("the bank is ours alone");
    assert!(bank_mut.epoch_stakes(6).is_some());
    bank_mut.remove_epoch_stakes_for_test(6);
    let restored = snapshot_and_load(&bank, &genesis_config, |_| {})
        .expect("the entry of epoch 6 is rebuilt from the account of epoch 5");
    assert!(restored.epoch_stakes(6).is_some());
    let stakes = restored.epoch_stakes(6).unwrap();
    let account = published(&restored, 5).unwrap();
    assert_eq!(stakes.total_stake(), parse_header(account.data()).total_stake);
    assert!(restored.epoch_stakes(5).is_none(), "epoch 4 had no blocks");
}

/// The same with epochs as long as on mainnet.
#[test]
fn mainnet_epochs_an_account_without_blocks_gives_no_stakes() {
    const LONG: u64 = 432_000;
    let mut genesis = genesis();
    genesis.genesis_config.epoch_schedule = EpochSchedule::custom(LONG, LONG, false);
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
    // Epochs 0 to 2 with a few blocks, epoch 3 without any (the chain is set forward over it), epochs 4 to 8 with a few blocks,
    // and 310 blocks in epoch 9 so that the newest roots of the snapshot are inside the slot history.
    for epoch in 0..=2u64 {
        for i in 1..4u64 {
            block_at(&mut bank, schedule.get_first_slot_in_epoch(epoch) + i * 1_000);
        }
    }
    let parent = bank.clone();
    bank = Arc::new(Bank::warp_from_parent(
        parent,
        SlotLeader::default(),
        schedule.get_first_slot_in_epoch(4),
    ));
    assert_eq!(bank.epoch(), 4);
    for epoch in 4..=8u64 {
        for i in 1..4u64 {
            block_at(&mut bank, schedule.get_first_slot_in_epoch(epoch) + i * 1_000);
        }
    }
    for i in 1..310u64 {
        block_at(&mut bank, schedule.get_first_slot_in_epoch(9) + i);
    }
    let last = schedule.get_first_slot_in_epoch(9) + 310;
    let (epoch, index) = schedule.get_epoch_and_slot_index(last);
    let leader = leaders[&epoch][index];
    let bank = Arc::new(Bank::new_from_parent(bank.clone(), leader, last));
    assert_eq!(bank.epoch(), 9);
    assert!(published(&bank, 3).is_none(), "epoch 3 had no blocks");
    assert!(published(&bank, 4).is_some());
    assert!(!keys(&bank).contains(&4), "no stakes for consensus epoch 4");

    put_a_well_formed_account(&bank, 3, 4);
    let restored = snapshot_and_load(&bank, &genesis.genesis_config, |_| {})
        .expect("the snapshot loads");
    assert!(
        restored.epoch_stakes(4).is_none(),
        "no stakes for consensus epoch 4: epoch 3 had no blocks"
    );
    // The epochs that did publish still have their stakes, rebuilt from their accounts where the manifest lost them.
    assert!(restored.epoch_stakes(5).is_some());
    assert!(restored.epoch_stakes(6).is_some());
    assert!(restored.epoch_stakes(7).is_some());
}
