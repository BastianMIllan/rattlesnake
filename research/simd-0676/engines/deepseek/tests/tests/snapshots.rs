// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! SIMD-0676, Snapshot Loading and Migration: a snapshot of a bank with the feature carries its epoch stakes accounts, the restored bank
//! rebuilds its epoch stakes caches from them, and a damaged account or a disagreement with the snapshot's own epoch stakes refuses the
//! snapshot.

use {
    solana_account::ReadableAccount,
    solana_runtime::bank::Bank,
    stakes_tests::*,
    std::sync::Arc,
};

fn two_validators() -> Vec<ValidatorSetup> {
    vec![
        ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
        ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
    ]
}

/// A chain that has crossed a few boundaries and is in the middle of epoch 3.
fn chain_in_the_middle_of_epoch_3() -> Chain {
    let genesis = test_genesis(two_validators(), true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(3);
    chain.advance_to(chain.bank.slot() + 5);
    chain
}

/// Everything about the epoch stakes of the bank that a consumer can see: who is in it, the stake, the identities, the authorized voters and
/// the BLS signer indices.
fn epoch_stakes_summary(bank: &Bank, epoch: u64) -> Option<String> {
    let stakes = bank.epoch_stakes(epoch)?;
    let vote_accounts = stakes.stakes().vote_accounts();
    let mut entries: Vec<_> = vote_accounts
        .inner()
        .iter()
        .map(|(vote_pubkey, (stake, vote_account))| {
            (
                *vote_pubkey,
                *stake,
                *vote_account.node_pubkey(),
                vote_account.vote_state_view().credits(),
                vote_account.vote_state_view().inflation_rewards_commission(),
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
    let mut node_stakes: Vec<_> = stakes
        .node_id_to_vote_accounts()
        .iter()
        .map(|(node, accounts)| {
            // The order of the vote accounts of one identity is the order of a hash map iteration and means nothing.
            let mut vote_accounts = accounts.vote_accounts.clone();
            vote_accounts.sort_unstable();
            (*node, accounts.total_stake, vote_accounts)
        })
        .collect();
    node_stakes.sort_by_key(|entry| entry.0.to_bytes());
    let mut voters: Vec<_> = stakes
        .epoch_authorized_voters()
        .iter()
        .map(|(vote, voter)| (*vote, *voter))
        .collect();
    voters.sort_by_key(|entry| entry.0.to_bytes());
    Some(format!(
        "total {} entries {:?} indices {:?} nodes {:?} voters {:?}",
        stakes.total_stake(),
        entries,
        indices,
        node_stakes,
        voters
    ))
}

#[test]
fn a_snapshot_in_the_middle_of_an_epoch_loads_and_rebuilds_the_caches() {
    let chain = chain_in_the_middle_of_epoch_3();
    let before: Vec<_> = (0..=3)
        .map(|epoch| {
            published(&chain.bank, epoch)
                .map(|a| (a.lamports(), a.data().to_vec(), *a.owner()))
        })
        .collect();
    let restored = snapshot_and_load(&chain.bank, &chain.genesis_config, |_| {}).unwrap();
    assert_eq!(restored.slot(), chain.bank.slot());
    assert_eq!(restored.epoch(), 3);
    assert_eq!(restored.hash(), chain.bank.hash());
    for (epoch, expected) in before.iter().enumerate() {
        let actual = published(&restored, epoch as u64)
            .map(|a| (a.lamports(), a.data().to_vec(), *a.owner()));
        assert_eq!(actual, *expected, "epoch {epoch}");
    }
    assert_eq!(restored.capitalization(), chain.bank.capitalization());
    // The cache of every consensus epoch the snapshot carries is the one the chain had, rebuilt from the accounts.
    for epoch in 1..=4u64 {
        assert_eq!(
            epoch_stakes_summary(&restored, epoch),
            epoch_stakes_summary(&chain.bank, epoch),
            "epoch stakes of epoch {epoch}"
        );
    }
    // The restored bank goes on as the chain it came from: the next boundary publishes the same snapshot with the same hash.
    let mut original = chain.bank.clone();
    let mut copy = Arc::new(restored);
    for slot in 1..=SLOTS_PER_EPOCH {
        let next = original.slot() + 1;
        let leader = solana_runtime::leader_schedule_utils::leader_schedule(
            original.get_epoch_and_slot_index(next).0,
            &original,
        )
        .map(|schedule| schedule[original.get_epoch_and_slot_index(next).1]);
        let a = Arc::new(Bank::new_from_parent(
            original.clone(),
            leader.unwrap_or_default(),
            next,
        ));
        let b = Arc::new(Bank::new_from_parent(
            copy.clone(),
            leader.unwrap_or_default(),
            next,
        ));
        a.freeze();
        b.freeze();
        assert_eq!(a.hash(), b.hash(), "slot {next}");
        assert_eq!(
            published(&a, a.epoch()).map(|acc| acc.data().to_vec()),
            published(&b, b.epoch()).map(|acc| acc.data().to_vec()),
            "the snapshot of epoch {}",
            a.epoch()
        );
        original = a;
        copy = b;
        let _ = slot;
    }
}

#[test]
fn a_snapshot_without_the_feature_loads_without_any_epoch_stakes_account() {
    let genesis = test_genesis(two_validators(), true, true, Switch::Off);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(2);
    let restored = snapshot_and_load(&chain.bank, &chain.genesis_config, |_| {}).unwrap();
    assert!(!feature_active(&restored));
    for epoch in 0..5 {
        assert!(restored.get_account(&epoch_stakes_address(epoch)).is_none());
    }
    assert_eq!(restored.hash(), chain.bank.hash());
}

/// One damage of a published snapshot; the snapshot must be refused.
fn refused(damage: impl FnOnce(&Arc<Bank>)) -> String {
    let chain = chain_in_the_middle_of_epoch_3();
    match snapshot_and_load(&chain.bank, &chain.genesis_config, damage) {
        Ok(bank) => panic!("the snapshot loaded although it is damaged: slot {}", bank.slot()),
        Err(e) => e,
    }
}

#[test]
fn damaged_snapshots_are_refused() {
    // The control: the same chain, undamaged, loads.
    let chain = chain_in_the_middle_of_epoch_3();
    assert!(snapshot_and_load(&chain.bank, &chain.genesis_config, |_| {}).is_ok());

    // The version.
    let e = refused(|bank| damage_epoch_stakes_account(bank, 2, |d| d[0..4].copy_from_slice(&2u32.to_le_bytes())));
    assert!(e.contains("version"), "{e}");
    // The header epoch.
    let e = refused(|bank| damage_epoch_stakes_account(bank, 2, |d| d[8..16].copy_from_slice(&7u64.to_le_bytes())));
    assert!(e.contains("header epoch"), "{e}");
    // The padding of the header.
    let e = refused(|bank| damage_epoch_stakes_account(bank, 2, |d| d[24] = 1));
    assert!(e.contains("padding"), "{e}");
    // The padding of an entry.
    let e = refused(|bank| damage_epoch_stakes_account(bank, 2, |d| d[32 + 86] = 1));
    assert!(e.contains("padding"), "{e}");
    // The padding at the tail of an entry.
    let e = refused(|bank| damage_epoch_stakes_account(bank, 2, |d| d[32 + 244] = 1));
    assert!(e.contains("padding"), "{e}");
    // The length: one byte more and one byte less.
    let e = refused(|bank| damage_epoch_stakes_account(bank, 2, |d| d.push(0)));
    assert!(e.contains("length"), "{e}");
    let e = refused(|bank| damage_epoch_stakes_account(bank, 2, |d| {
        d.pop();
    }));
    assert!(e.contains("length"), "{e}");
    // More entries than SIMD-0357 admits.
    let e = refused(|bank| damage_epoch_stakes_account(bank, 2, |d| d[4..8].copy_from_slice(&2001u32.to_le_bytes())));
    assert!(e.contains("2000"), "{e}");
    // The sum of the delegated stake.
    let e = refused(|bank| {
        damage_epoch_stakes_account(bank, 2, |d| {
            let total = u64::from_le_bytes(d[16..24].try_into().unwrap());
            d[16..24].copy_from_slice(&(total + 1).to_le_bytes());
        })
    });
    assert!(e.contains("total stake"), "{e}");
    // The order of the entries: swap the two of them.
    let e = refused(|bank| {
        damage_epoch_stakes_account(bank, 2, |d| {
            let a: Vec<u8> = d[32..32 + 248].to_vec();
            let b: Vec<u8> = d[32 + 248..32 + 496].to_vec();
            d[32..32 + 248].copy_from_slice(&b);
            d[32 + 248..32 + 496].copy_from_slice(&a);
        })
    });
    assert!(e.contains("vote key"), "{e}");
    // The stored signer index of an entry.
    let e = refused(|bank| damage_epoch_stakes_account(bank, 2, |d| d[32 + 84] = 5));
    assert!(e.contains("signer index"), "{e}");
    // A snapshot that is well formed but says something else than the snapshot's own epoch stakes.
    let e = refused(|bank| {
        damage_epoch_stakes_account(bank, 2, |d| {
            let stake = u64::from_le_bytes(d[32 + 64..32 + 72].try_into().unwrap());
            d[32 + 64..32 + 72].copy_from_slice(&(stake - 1).to_le_bytes());
            let total = u64::from_le_bytes(d[16..24].try_into().unwrap());
            d[16..24].copy_from_slice(&(total - 1).to_le_bytes());
        })
    });
    assert!(
        e.contains("is refused"),
        "a well formed snapshot that disagrees with the snapshot's own epoch stakes must be refused: {e}"
    );
    // The compromise of a whole entry's commission, in both the entry and nothing else.
    let e = refused(|bank| {
        damage_epoch_stakes_account(bank, 2, |d| d[32 + 80..32 + 82].copy_from_slice(&4242u16.to_le_bytes()))
    });
    assert!(e.contains("is refused"), "{e}");
    // The account was replaced by a system-owned placeholder with the same balance: the epoch published, so it must be there.
    let e = refused(|bank| replace_epoch_stakes_account_with_placeholder(bank, 2));
    assert!(e.contains("no epoch stakes account"), "{e}");
    // The account was removed altogether.
    let e = refused(|bank| remove_epoch_stakes_account(bank, 2));
    assert!(e.contains("no epoch stakes account"), "{e}");
    // An account at an epoch that never published is not what is wrong; an extra account at an address that is not a snapshot is ignored.
    let extra = refused_but_loads_with_an_extra_account();
    assert!(extra);
}

/// An account at the address of a future epoch, funded before the snapshot, does not stop the snapshot from loading.
fn refused_but_loads_with_an_extra_account() -> bool {
    let chain = chain_in_the_middle_of_epoch_3();
    let restored = snapshot_and_load(&chain.bank, &chain.genesis_config, |bank| {
        // A placeholder at the address of an epoch that has not come yet.
        let placeholder = solana_account::AccountSharedData::new(
            1_000_000,
            0,
            &solana_sdk_ids::system_program::id(),
        );
        bank.store_account(&epoch_stakes_address(4), &placeholder);
        bank.set_capitalization_for_tests(bank.capitalization() + 1_000_000);
    });
    match restored {
        Ok(bank) => {
            assert!(published(&bank, 4).is_none());
            let placeholder = bank.get_account(&epoch_stakes_address(4)).unwrap();
            assert_eq!(placeholder.lamports(), 1_000_000);
        }
        Err(e) => panic!("a placeholder at a future address must not refuse a snapshot: {e}"),
    }
    true
}

/// A snapshot taken before the boundary that publishes an epoch has no account for it and loads.
#[test]
fn a_snapshot_before_the_boundary_loads() {
    let genesis = test_genesis(two_validators(), true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to(SLOTS_PER_EPOCH - 1);
    assert_eq!(chain.bank.epoch(), 0);
    let restored = snapshot_and_load(&chain.bank, &chain.genesis_config, |_| {}).unwrap();
    assert_eq!(restored.epoch(), 0);
    assert!(published(&restored, 0).is_some());
    assert!(published(&restored, 1).is_none());
}

/// The feature turns on at a boundary of a chain whose schedule offset is not the epoch length: refused, explicitly.
#[test]
#[should_panic(expected = "on_chain_epoch_stakes")]
fn a_pending_feature_on_an_incompatible_schedule_is_refused_at_the_boundary() {
    let mut genesis = test_genesis(two_validators(), true, true, Switch::Pending);
    genesis.genesis_config.epoch_schedule =
        solana_epoch_schedule::EpochSchedule::custom(SLOTS_PER_EPOCH, SLOTS_PER_EPOCH / 2, false);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(1);
}

/// An incremental snapshot carries the boundary that published and closed epoch stakes accounts after the full snapshot.
#[test]
fn an_incremental_snapshot_carries_the_boundaries_after_the_full_one() {
    let genesis = test_genesis(two_validators(), true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(2);
    chain.advance_to(chain.bank.slot() + 2);
    chain.bank.fill_bank_with_ticks_for_tests();
    let full_bank = chain.bank.clone();
    // Two more epochs: epoch 2 and 3 are published, and at epoch 9 epoch 1 falls out of the window.
    chain.advance_to_epoch(9);
    chain.advance_to(chain.bank.slot() + 3);
    chain.bank.fill_bank_with_ticks_for_tests();
    let incremental_bank = chain.bank.clone();
    assert_eq!(incremental_bank.epoch(), 9);
    let restored = snapshot_and_load_incremental(&full_bank, &incremental_bank, &chain.genesis_config).unwrap();
    assert_eq!(restored.slot(), incremental_bank.slot());
    assert_eq!(restored.hash(), incremental_bank.hash());
    // The window at epoch 9 is 2..=9: epoch 2 is the oldest kept snapshot and epoch 1 is closed.
    for epoch in 0..12u64 {
        assert_eq!(
            published(&restored, epoch).map(|a| (a.lamports(), a.data().to_vec())),
            published(&incremental_bank, epoch).map(|a| (a.lamports(), a.data().to_vec())),
            "epoch {epoch}"
        );
    }
    assert!(published(&restored, 1).is_none());
    assert!(published(&restored, 9).is_some());
    for epoch in 8..=10u64 {
        assert_eq!(epoch_stakes_summary(&restored, epoch), epoch_stakes_summary(&incremental_bank, epoch));
    }
}

/// A snapshot of a chain whose window is full loads and keeps every retained account and the epoch stakes the snapshot still carries.
#[test]
fn a_snapshot_of_a_long_chain_loads() {
    // Twelve consecutive epochs with the feature on from genesis: the window 5..=12 is full and the snapshot's own epoch stakes
    // only reach back to epoch 9.
    let genesis = test_genesis(two_validators(), true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(12);
    chain.advance_to(chain.bank.slot() + 3);
    assert_eq!(chain.bank.epoch(), 12);
    assert!(published(&chain.bank, 5).is_some());
    assert!(published(&chain.bank, 4).is_none());
    let restored = snapshot_and_load(&chain.bank, &chain.genesis_config, |_| {}).unwrap();
    assert_eq!(restored.hash(), chain.bank.hash());
    for epoch in 0..15u64 {
        assert_eq!(
            published(&restored, epoch).map(|a| (a.lamports(), a.data().to_vec())),
            published(&chain.bank, epoch).map(|a| (a.lamports(), a.data().to_vec())),
            "epoch {epoch}"
        );
    }
    for epoch in 9..=13u64 {
        assert_eq!(epoch_stakes_summary(&restored, epoch), epoch_stakes_summary(&chain.bank, epoch));
    }
    // The accounts of epochs 5 to 8 were checked on the way in although the snapshot carries no epoch stakes for them.
    for epoch in 5..=8u64 {
        let account = published(&restored, epoch).unwrap();
        let header = parse_header(account.data());
        assert_eq!(header.epoch, epoch);
        assert!(padding_is_zero(account.data()));
    }
}
