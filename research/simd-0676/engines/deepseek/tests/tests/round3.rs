// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Round 3: epochs as long as on mainnet, 432,000 slots each. The slot history remembers a million slots, which is two and a
//! half of these epochs, and the snapshot's own epoch stakes reach back five epochs; an epoch of the retained window that is
//! older than both has to be known from the stake history.
//!
//! The chain of the test is the one of the report: a few blocks in every epoch, and 310 blocks in epoch 9, which is also what makes
//! the snapshot of such a chain loadable at all (the status cache keeps the newest 300 roots, and every one of them has to be inside
//! the slot history). Every case builds its own chain, because the accounts db of a chain cannot hold two versions of one slot.

use {
    solana_account::ReadableAccount,
    solana_epoch_schedule::EpochSchedule,
    solana_genesis_config::GenesisConfig,
    solana_runtime::{
        bank::{Bank, SlotLeader},
        leader_schedule_utils::leader_schedule,
    },
    solana_signer::Signer,
    stakes_tests::*,
    std::sync::Arc,
};

/// One epoch of mainnet.
const MAINNET_SLOTS_PER_EPOCH: u64 = 432_000;
/// The blocks of epoch 9 in the chain of the report; more than the 300 roots a snapshot keeps.
const BLOCKS_IN_THE_LAST_EPOCH: u64 = 310;

fn long_epoch_genesis() -> TestGenesis {
    let mut genesis = test_genesis(
        vec![
            ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
        ],
        true,
        true,
        Switch::AtGenesis,
    );
    genesis.genesis_config.epoch_schedule =
        EpochSchedule::custom(MAINNET_SLOTS_PER_EPOCH, MAINNET_SLOTS_PER_EPOCH, false);
    // One tick to a slot only makes the chain cheap to finish (a bank of epoch 9 has three and a half million ticks to fill
    // before it can be snapshotted); the length of an epoch and the slots of the blocks do not change.
    genesis.genesis_config.ticks_per_slot = 1;
    genesis
}

/// A chain of banks placed where a test wants them; the leader schedule of an epoch is made once and kept.
struct LongChain {
    bank: Arc<Bank>,
    schedule: EpochSchedule,
    leaders: std::collections::HashMap<u64, solana_leader_schedule::LeaderSchedule>,
}

impl LongChain {
    fn new(genesis: &GenesisConfig) -> Self {
        Self {
            bank: Arc::new(Bank::new_for_tests(genesis)),
            schedule: genesis.epoch_schedule.clone(),
            leaders: Default::default(),
        }
    }

    fn first_slot(&self, epoch: u64) -> u64 {
        self.schedule.get_first_slot_in_epoch(epoch)
    }

    fn leader_at(&mut self, slot: u64) -> solana_runtime::bank::SlotLeader {
        let (epoch, index) = self.schedule.get_epoch_and_slot_index(slot);
        let parent = self.bank.clone();
        let schedule = self.leaders.entry(epoch).or_insert_with(|| {
            leader_schedule(epoch, &parent)
                .unwrap_or_else(|| panic!("the bank has the epoch stakes of epoch {epoch}"))
        });
        schedule[index]
    }

    /// One block at `slot`: a bank whose parent is the last one, with the leader the epoch stakes name for that slot.
    fn block_at(&mut self, slot: u64) {
        let leader = self.leader_at(slot);
        self.bank = Arc::new(Bank::new_from_parent(self.bank.clone(), leader, slot));
    }
}

/// The chain of the report: a few blocks in every epoch from 0 to 8, 310 blocks in epoch 9, the feature on since genesis. The
/// bank returned is the last block; `spoil` runs on it before it is snapshotted.
fn chain_of_the_report(spoil: impl FnOnce(&Arc<Bank>)) -> (Arc<Bank>, GenesisConfig) {
    let genesis = long_epoch_genesis();
    let mut chain = LongChain::new(&genesis.genesis_config);
    for epoch in 0..=8u64 {
        for i in 0..3u64 {
            let slot = chain.first_slot(epoch) + 1 + i * 1_000;
            chain.block_at(slot);
        }
    }
    for i in 1..BLOCKS_IN_THE_LAST_EPOCH {
        let slot = chain.first_slot(9) + i;
        chain.block_at(slot);
    }
    let last_slot = chain.first_slot(9) + BLOCKS_IN_THE_LAST_EPOCH;
    let leader = chain.leader_at(last_slot);
    let bank = Arc::new(Bank::new_from_parent(chain.bank.clone(), leader, last_slot));
    assert_eq!(bank.epoch(), 9);
    spoil(&bank);
    (bank, genesis.genesis_config)
}

/// Every epoch from 0 to 9 published its snapshot; at epoch 9 the window is 2..=9 and epochs 0 and 1 are closed.
fn check_window_of_the_report(bank: &Bank) {
    for epoch in 0..=9u64 {
        assert_eq!(
            published(bank, epoch).is_some(),
            epoch >= 2,
            "epoch {epoch}"
        );
    }
}

fn refused(bank: &Arc<Bank>, genesis_config: &GenesisConfig) -> String {
    match snapshot_and_load(bank, genesis_config, |_| {}) {
        Ok(bank) => panic!("the snapshot loaded although it should be refused: slot {}", bank.slot()),
        Err(e) => e,
    }
}

#[test]
fn mainnet_epochs_the_snapshot_of_the_report_loads() {
    let (bank, genesis_config) = chain_of_the_report(|_| {});
    check_window_of_the_report(&bank);
    let restored = snapshot_and_load(&bank, &genesis_config, |_| {})
        .expect("the snapshot of a chain with mainnet-sized epochs loads");
    assert_eq!(restored.slot(), bank.slot());
    assert_eq!(restored.hash(), bank.hash());
    check_window_of_the_report(&restored);
    for epoch in 2..=9u64 {
        let account = published(&restored, epoch).unwrap();
        let header = parse_header(account.data());
        assert_eq!(header.epoch, epoch);
        assert!(padding_is_zero(account.data()));
        assert_eq!(header.num_entries, 2);
    }
}

/// The point of round 3: with mainnet-sized epochs the slot history reaches back about two and a half epochs and the snapshot's own
/// epoch stakes five, so an epoch of the window that is older than both used to be let pass when its account was gone.
#[test]
fn mainnet_epochs_a_missing_account_of_epoch_2_3_or_4_is_refused() {
    for missing in [2u64, 3, 4] {
        let (bank, genesis_config) = chain_of_the_report(|bank| remove_epoch_stakes_account(bank, missing));
        let error = refused(&bank, &genesis_config);
        assert!(
            error.contains(&format!("epoch {missing} published its snapshot")),
            "{error}"
        );
    }
}

#[test]
fn mainnet_epochs_a_missing_account_of_epoch_5_to_9_is_refused() {
    for missing in [5u64, 7, 9] {
        let (bank, genesis_config) = chain_of_the_report(|bank| remove_epoch_stakes_account(bank, missing));
        let error = refused(&bank, &genesis_config);
        assert!(
            error.contains(&format!("epoch {missing} published its snapshot")),
            "{error}"
        );
    }
}

/// Money in an account of the system program is not a published snapshot, with mainnet-sized epochs too.
#[test]
fn mainnet_epochs_a_placeholder_is_refused() {
    for replaced in [2u64, 4] {
        let (bank, genesis_config) = chain_of_the_report(|bank| {
            replace_epoch_stakes_account_with_placeholder(bank, replaced)
        });
        let error = refused(&bank, &genesis_config);
        assert!(error.contains(&format!("epoch {replaced} published its snapshot")), "{error}");
    }
}

/// With mainnet-sized epochs too, an epoch that really had no blocks has no snapshot and is not asked for.
///
/// The chain has blocks in epochs 0, 1 and 2, is set forward to the first slot of epoch 4 (epoch 3 has no blocks) and then has 310
/// blocks, so that the newest 300 roots of the snapshot are inside the slot history, as the engine's own check of the slot deltas
/// requires.
#[test]
fn mainnet_epochs_an_epoch_without_blocks_is_accepted() {
    let genesis = long_epoch_genesis();
    let mut chain = LongChain::new(&genesis.genesis_config);
    for epoch in 0..=2u64 {
        for i in 0..3u64 {
            let slot = chain.first_slot(epoch) + 1 + i * 1_000;
            chain.block_at(slot);
        }
    }
    let parent = chain.bank.clone();
    let first_slot_of_epoch_4 = chain.first_slot(4);
    chain.bank = Arc::new(Bank::warp_from_parent(
        parent,
        SlotLeader::default(),
        first_slot_of_epoch_4,
    ));
    for i in 1..BLOCKS_IN_THE_LAST_EPOCH {
        let slot = first_slot_of_epoch_4 + i;
        chain.block_at(slot);
    }
    assert_eq!(chain.bank.epoch(), 4);
    assert!(published(&chain.bank, 2).is_some());
    assert!(published(&chain.bank, 4).is_some());
    assert!(
        published(&chain.bank, 3).is_none(),
        "epoch 3 had no blocks and no snapshot"
    );
    let restored = snapshot_and_load(&chain.bank, &genesis.genesis_config, |_| {})
        .expect("a chain with mainnet epochs that has no blocks in an epoch must load");
    assert_eq!(restored.hash(), chain.bank.hash());
    assert!(published(&restored, 2).is_some());
    assert!(published(&restored, 4).is_some());
    assert!(published(&restored, 3).is_none());

    // Epoch 2 published and its account is there; taking it away is refused although the slot history of a chain this long no
    // longer reaches it (the snapshot's own epoch stakes reach epoch 4 only).
    let leader = chain.leader_at(first_slot_of_epoch_4 + BLOCKS_IN_THE_LAST_EPOCH);
    let bank = Arc::new(Bank::new_from_parent(
        chain.bank.clone(),
        leader,
        first_slot_of_epoch_4 + BLOCKS_IN_THE_LAST_EPOCH,
    ));
    remove_epoch_stakes_account(&bank, 2);
    let error = refused(&bank, &genesis.genesis_config);
    assert!(error.contains("epoch 2 published its snapshot"), "{error}");
}
