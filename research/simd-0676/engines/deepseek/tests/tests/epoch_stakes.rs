// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! SIMD-0676 on whole chains: publication, funding, retention, closure, and that nothing at all happens while the feature is off.

use {
    solana_account::ReadableAccount,
    solana_runtime::bank::Bank,
    stakes_tests::*,
};

/// The vote accounts of the bank that the leader schedule of `epoch + 1` is built from, as (vote, node, stake).
fn selected_snapshot_set(bank: &Bank, epoch: u64) -> Vec<(solana_pubkey::Pubkey, solana_pubkey::Pubkey, u64)> {
    let mut set: Vec<_> = bank
        .epoch_stakes(epoch + 1)
        .expect("the bank has the epoch stakes of the next consensus epoch")
        .stakes()
        .vote_accounts()
        .inner()
        .iter()
        .map(|(vote_pubkey, (stake, vote_account))| {
            (*vote_pubkey, *vote_account.node_pubkey(), *stake)
        })
        .collect();
    set.sort_by_key(|(vote, _, _)| vote.to_bytes());
    set
}

/// Every entry of the published account of `epoch`, and the checks that do not depend on the particular chain.
fn checked_snapshot(bank: &Bank, epoch: u64) -> Vec<Entry> {
    let account = published(bank, epoch).unwrap_or_else(|| panic!("no snapshot published for epoch {epoch}"));
    let data = account.data();
    let header = parse_header(data);
    assert_eq!(header.version, 1);
    assert_eq!(header.epoch, epoch);
    assert_eq!(data.len(), 32 + 248 * header.num_entries as usize);
    assert!(padding_is_zero(data), "padding of the snapshot of epoch {epoch} is not zero");
    let entries = parse_entries(data);
    assert!(entries.windows(2).all(|w| w[0].vote_pubkey.to_bytes() < w[1].vote_pubkey.to_bytes()));
    assert_eq!(
        entries.iter().map(|e| e.delegated_stake).sum::<u64>(),
        header.total_stake
    );
    for entry in &entries {
        assert_eq!(entry.location, [0, 0, 0], "this engine has no location field");
    }
    // The entries are exactly the vote accounts selected for the leader schedule of `epoch + 1`, with the same stake.
    let selected = selected_snapshot_set(bank, epoch);
    assert_eq!(
        entries
            .iter()
            .map(|entry| (entry.vote_pubkey, entry.node_pubkey, entry.delegated_stake))
            .collect::<Vec<_>>(),
        selected,
        "the published entries are not the inputs of the leader schedule of epoch {}",
        epoch + 1
    );
    entries
}

/// The snapshots of all epochs `max(A, E - 7) ..= E` exist and no other, and the capitalization is the sum of all accounts.
fn check_window(bank: &Bank, activation: u64, epoch: u64, published_epochs: &[u64]) {
    let from = activation.max(epoch.saturating_sub(7));
    for snapshot_epoch in 0..=epoch + 1 {
        let expected = (from..=epoch).contains(&snapshot_epoch) && published_epochs.contains(&snapshot_epoch);
        let address = epoch_stakes_address(snapshot_epoch);
        let account = bank.get_account(&address);
        match account {
            Some(account) if account.lamports() != 0 => {
                assert!(
                    expected,
                    "epoch {snapshot_epoch} should not be there at epoch {epoch}: {} lamports, owner {}",
                    account.lamports(),
                    account.owner()
                );
                assert_eq!(*account.owner(), EPOCH_STAKES_OWNER);
            }
            _ => assert!(
                !expected,
                "epoch {snapshot_epoch} should be published at epoch {epoch}"
            ),
        }
    }
    assert_eq!(
        bank.capitalization(),
        bank.calculate_capitalization_for_tests(),
        "the capitalization is not the sum of the balances after the boundary into epoch {epoch}"
    );
}

#[test]
fn genesis_publishes_epoch_zero_and_the_window_fills() {
    let validators = vec![
        ValidatorSetup::new(300 * LAMPORTS_PER_SOL),
        ValidatorSetup::new(100 * LAMPORTS_PER_SOL),
        ValidatorSetup::new(200 * LAMPORTS_PER_SOL),
    ];
    let vote_keys: Vec<_> = validators.iter().map(|v| v.vote_pubkey()).collect();
    let mut genesis = test_genesis(validators, true, true, Switch::AtGenesis);
    genesis.genesis_config.epoch_schedule = solana_epoch_schedule::EpochSchedule::new(SLOTS_PER_EPOCH);
    let mut chain = Chain::new(&genesis);

    // Slot zero is the first block of epoch zero: the snapshot of epoch zero is there before any transaction.
    let entries = checked_snapshot(&chain.bank, 0);
    assert_eq!(entries.len(), 3);
    // The signer index follows the stake: index zero has the highest eligible stake.
    let by_stake: Vec<_> = {
        let mut v: Vec<_> = entries.iter().map(|e| (e.delegated_stake, e.vote_pubkey)).collect();
        v.sort_by(|a, b| b.0.cmp(&a.0));
        v
    };
    for (rank, (_, vote)) in by_stake.iter().enumerate() {
        let entry = entries.iter().find(|e| e.vote_pubkey == *vote).unwrap();
        assert_eq!(entry.bls_signer_index, rank as u16);
    }
    for vote in &vote_keys {
        assert!(entries.iter().any(|e| e.vote_pubkey == *vote));
    }
    // The balance is the rent-exempt minimum of the data, minted by the runtime.
    let account = published(&chain.bank, 0).unwrap();
    assert_eq!(
        account.lamports(),
        chain.bank.get_minimum_balance_for_rent_exemption(account.data().len())
    );
    assert_eq!(account.data().len(), data_len(3));

    // Ten epochs: the window holds the current and the seven before it.
    for epoch in 1..=10u64 {
        chain.advance_to_epoch(epoch);
        let entries = checked_snapshot(&chain.bank, epoch);
        assert_eq!(entries.len(), 3);
        let published_epochs: Vec<u64> = (0..=epoch).collect();
        check_window(&chain.bank, 0, epoch, &published_epochs);
        // The snapshot of the epoch is immutable: compare with what the boundary published.
        let account = published(&chain.bank, epoch).unwrap();
        assert_eq!(
            account.lamports(),
            chain.bank.get_minimum_balance_for_rent_exemption(account.data().len()),
            "a publication the runtime paid for itself is funded to the rent-exempt minimum"
        );
    }
}

/// While the feature is inactive nothing changes: the same slots write exactly the same accounts, with or without the pending feature account,
/// and no epoch stakes account appears anywhere. At the boundary that turns the feature on, only that boundary differs.
#[test]
fn nothing_changes_while_the_feature_is_inactive() {
    let build = |switch: Switch| {
        let validators = vec![
            ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
        ];
        let genesis = test_genesis(validators, true, true, switch);
        Chain::new(&genesis)
    };
    let mut off = build(Switch::Off);
    let mut pending = build(Switch::Pending);

    // The two chains differ in nothing but the pending feature account of the genesis configuration.
    let feature_account = agave_feature_set::on_chain_epoch_stakes::id();
    assert!(off.bank.get_account(&feature_account).is_none());
    let pending_feature_account = pending.bank.get_account(&feature_account).unwrap();
    assert!(solana_feature_gate_interface::state::from_account(&pending_feature_account).is_some());

    // A helper: the accounts a bank wrote, as the difference to its parent.
    let written = |bank: &std::sync::Arc<Bank>| -> Vec<(solana_pubkey::Pubkey, u64, solana_pubkey::Pubkey)> {
        let mut accounts: Vec<_> = bank
            .get_all_accounts_modified_since_parent()
            .into_iter()
            .map(|keyed| (keyed.0, keyed.1.lamports(), *keyed.1.owner()))
            .collect();
        accounts.sort_by_key(|(pubkey, _, _)| pubkey.to_bytes());
        accounts
    };

    // Epoch zero: neither chain has any epoch stakes account, and every slot writes the same accounts.
    for _ in 0..SLOTS_PER_EPOCH - 1 {
        assert!(!feature_active(&off.bank));
        assert!(!feature_active(&pending.bank));
        assert_eq!(off.bank.capitalization(), off.bank.calculate_capitalization_for_tests());
        assert_eq!(pending.bank.capitalization(), pending.bank.calculate_capitalization_for_tests());
        for epoch in 0..3 {
            assert!(off.bank.get_account(&epoch_stakes_address(epoch)).is_none());
            assert!(pending.bank.get_account(&epoch_stakes_address(epoch)).is_none());
        }
        off.next();
        pending.next();
        assert_eq!(off.bank.slot(), pending.bank.slot());
        assert_eq!(written(&off.bank), written(&pending.bank), "slot {}", off.bank.slot());
    }

    // The boundary into epoch one: the pending feature turns on there, writes its activation slot, and publishes epoch one only.
    off.next();
    pending.next();
    assert_eq!(off.bank.epoch(), 1);
    assert!(!feature_active(&off.bank));
    assert!(feature_active(&pending.bank));
    assert!(published(&pending.bank, 1).is_some());
    assert!(
        published(&pending.bank, 0).is_none(),
        "no earlier snapshot is backfilled"
    );
    assert!(off.bank.get_account(&epoch_stakes_address(1)).is_none());
    off.bank.freeze();
    pending.bank.freeze();
    assert_ne!(off.bank.hash(), pending.bank.hash());
    // Everything the boundary wrote in the chain without the feature is there in the other one too, unchanged; the other one
    // wrote the epoch stakes account of epoch one and the feature account, and nothing else.
    let off_addresses: Vec<_> = written(&off.bank).into_iter().map(|entry| entry.0).collect();
    let pending_addresses: Vec<_> = written(&pending.bank).into_iter().map(|entry| entry.0).collect();
    for address in &off_addresses {
        assert!(
            pending_addresses.contains(address),
            "the boundary into epoch one wrote {address} in the chain with the feature as well; off: {off_addresses:?} pending: {pending_addresses:?}"
        );
    }
    let extra: Vec<_> = pending_addresses
        .iter()
        .filter(|address| !off_addresses.contains(address))
        .copied()
        .collect();
    let mut expected_extra = vec![epoch_stakes_address(1), feature_account];
    expected_extra.sort_by_key(|pubkey| pubkey.to_bytes());
    assert_eq!(extra, expected_extra);
    // The balances of everything both chains wrote are the same as well.
    let off_written = written(&off.bank);
    let pending_written = written(&pending.bank);
    for entry in &off_written {
        assert!(pending_written.contains(entry), "balances written at the boundary: {entry:?}");
    }

    // The chain without the feature keeps going without any epoch stakes account at all.
    for epoch in 2..=9u64 {
        off.advance_to_epoch(epoch);
        assert!(!feature_active(&off.bank));
        for snapshot_epoch in 0..=epoch {
            assert!(off.bank.get_account(&epoch_stakes_address(snapshot_epoch)).is_none());
        }
        assert_eq!(off.bank.capitalization(), off.bank.calculate_capitalization_for_tests());
    }

    // The pending chain: the first published snapshot is A = 1, and the window starts there.
    for epoch in 2..=9u64 {
        pending.advance_to_epoch(epoch);
        check_window(&pending.bank, 1, epoch, &(1..=epoch).collect::<Vec<_>>());
    }
}

/// Funding before publication: too little, exactly enough, and too much.
#[test]
fn prefunded_addresses_are_preserved_and_only_the_shortfall_is_minted() {
    let validators = vec![ValidatorSetup::new(100 * LAMPORTS_PER_SOL)];
    let genesis = test_genesis(validators, true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    let entries = 1;
    let rent = chain
        .bank
        .get_minimum_balance_for_rent_exemption(data_len(entries));

    // Three future addresses: epoch 1 with too little, epoch 2 with exactly enough, epoch 3 with too much.
    let cases = [(1u64, rent / 3, rent), (2, rent, rent), (3, rent * 4 + 7, rent * 4 + 7)];
    let payer = chain.mint.insecure_clone();
    for (epoch, funding, _) in cases {
        let address = epoch_stakes_address(epoch);
        let blockhash = chain.bank.last_blockhash();
        let tx = solana_system_transaction::transfer(&payer, &address, funding, blockhash);
        chain.bank.process_transaction(&tx).unwrap();
        // The address is a system-owned placeholder funded by a user.
        let account = chain.bank.get_account(&address).unwrap();
        assert_eq!(account.lamports(), funding);
        assert_eq!(*account.owner(), solana_sdk_ids::system_program::id());
    }
    let capitalization_before = chain.bank.capitalization();
    assert_eq!(capitalization_before, chain.bank.calculate_capitalization_for_tests());

    for (epoch, funding, expected) in cases {
        chain.advance_to_epoch(epoch);
        let account = published(&chain.bank, epoch).unwrap();
        assert_eq!(account.lamports(), expected, "epoch {epoch}");
        let header = parse_header(account.data());
        assert_eq!(header.num_entries, entries as u32);
        // Only the shortfall was minted: the runtime never burns the excess of an over-funded address.
        assert!(account.lamports() >= funding);
        assert_eq!(chain.bank.capitalization(), chain.bank.calculate_capitalization_for_tests());
    }
    // The balance of a retained, over-funded account is not reduced by later boundaries.
    chain.advance_to_epoch(5);
    let account = published(&chain.bank, 3).unwrap();
    assert_eq!(account.lamports(), rent * 4 + 7);
}

/// Transfers to a published account, to an expired one, and to a future one.
#[test]
fn transfers_to_published_expired_and_future_addresses() {
    let validators = vec![ValidatorSetup::new(100 * LAMPORTS_PER_SOL)];
    let genesis = test_genesis(validators, true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    let payer = chain.mint.insecure_clone();

    // Fund epoch 0 after publication: a retained account keeps its data and gains the lamports.
    let address0 = epoch_stakes_address(0);
    let before = published(&chain.bank, 0).unwrap();
    let data_before = before.data().to_vec();
    let blockhash = chain.bank.last_blockhash();
    let tx = solana_system_transaction::transfer(&payer, &address0, 5 * LAMPORTS_PER_SOL, blockhash);
    chain.bank.process_transaction(&tx).unwrap();
    let after = published(&chain.bank, 0).unwrap();
    assert_eq!(after.lamports(), before.lamports() + 5 * LAMPORTS_PER_SOL);
    assert_eq!(after.data(), data_before.as_slice());
    assert_eq!(*after.owner(), EPOCH_STAKES_OWNER);

    // A future address funded now becomes the snapshot when its epoch comes, keeping its balance.
    let address4 = epoch_stakes_address(4);
    let blockhash = chain.bank.last_blockhash();
    let tx = solana_system_transaction::transfer(&payer, &address4, 3 * LAMPORTS_PER_SOL, blockhash);
    chain.bank.process_transaction(&tx).unwrap();

    // Walk to epoch 12, so that epoch 0 and 4 have long been closed.
    for epoch in 1..=12u64 {
        chain.advance_to_epoch(epoch);
    }
    assert!(published(&chain.bank, 0).is_none(), "epoch 0 is closed at epoch 12");
    assert!(published(&chain.bank, 4).is_none(), "epoch 4 is closed at epoch 12");

    // A closed address funded again is a system-owned placeholder and stays untouched by the next boundary.
    let blockhash = chain.bank.last_blockhash();
    let tx = solana_system_transaction::transfer(&payer, &address0, 2 * LAMPORTS_PER_SOL, blockhash);
    chain.bank.process_transaction(&tx).unwrap();
    let placeholder = chain.bank.get_account(&address0).unwrap();
    assert_eq!(placeholder.lamports(), 2 * LAMPORTS_PER_SOL);
    assert_eq!(*placeholder.owner(), solana_sdk_ids::system_program::id());
    assert!(placeholder.data().is_empty());

    chain.advance_to_epoch(13);
    let placeholder = chain.bank.get_account(&address0).unwrap();
    assert_eq!(
        placeholder.lamports(),
        2 * LAMPORTS_PER_SOL,
        "a placeholder is never burnt"
    );
    assert_eq!(*placeholder.owner(), solana_sdk_ids::system_program::id());
    assert!(
        published(&chain.bank, 0).is_none(),
        "a placeholder is never backfilled"
    );
    assert_eq!(chain.bank.capitalization(), chain.bank.calculate_capitalization_for_tests());

    // A future address with a placeholder is claimed by the runtime when its epoch is published.
    let address15 = epoch_stakes_address(15);
    let blockhash = chain.bank.last_blockhash();
    let tx = solana_system_transaction::transfer(&payer, &address15, 2_000_000, blockhash);
    chain.bank.process_transaction(&tx).unwrap();
    chain.advance_to_epoch(15);
    let account = published(&chain.bank, 15).unwrap();
    assert!(account.lamports() >= 2_000_000);
    assert_eq!(*account.owner(), EPOCH_STAKES_OWNER);
    assert_eq!(parse_header(account.data()).epoch, 15);
    assert_eq!(chain.bank.capitalization(), chain.bank.calculate_capitalization_for_tests());
}

/// Epochs without blocks: no snapshot for them, and a jump still closes everything below the window.
#[test]
fn epochs_without_blocks_and_jumps_over_many_epochs() {
    let validators = vec![ValidatorSetup::new(100 * LAMPORTS_PER_SOL)];
    let genesis = test_genesis(validators, true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(2);
    assert!(published(&chain.bank, 2).is_some());

    // Jump from epoch 2 into epoch 9: epochs 3 to 8 have no blocks at all.
    let slot = chain.genesis_config.epoch_schedule.get_first_slot_in_epoch(9) + 3;
    chain.jump_to(slot);
    assert_eq!(chain.bank.epoch(), 9);
    assert!(published(&chain.bank, 9).is_some());
    for skipped in 3..9u64 {
        assert!(
            published(&chain.bank, skipped).is_none(),
            "epoch {skipped} had no blocks and must have no snapshot"
        );
    }
    // At epoch 9 the window is max(0, 9 - 7) = 2 ..= 9: epochs 0 and 1 are closed, 2 is kept.
    check_window(&chain.bank, 0, 9, &[0, 1, 2, 9]);
    assert!(published(&chain.bank, 2).is_some());
    assert!(published(&chain.bank, 0).is_none());
    assert!(published(&chain.bank, 1).is_none());

    // A second jump, to epoch 30 of a chain with an eight-epoch window.
    let slot = chain.genesis_config.epoch_schedule.get_first_slot_in_epoch(30) + 1;
    chain.jump_to(slot);
    assert_eq!(chain.bank.epoch(), 30);
    check_window(&chain.bank, 0, 30, &[0, 1, 2, 9, 30]);
    assert!(published(&chain.bank, 2).is_none(), "the jump closed epoch 2");
    assert!(published(&chain.bank, 9).is_none(), "the jump closed epoch 9");
    assert!(published(&chain.bank, 30).is_some());
}

/// Validators that share an identity or a BLS key, and validators without a BLS key.
#[test]
fn shared_identity_shared_bls_key_and_no_bls_key() {
    let mut validators: Vec<ValidatorSetup> = (0..7)
        .map(|i| ValidatorSetup::new((i + 1) * 50 * LAMPORTS_PER_SOL))
        .collect();
    // 0 is ordinary: unique identity, unique BLS key, so it is the only one with a signer index.
    // 1 and 2 share a validator identity.
    let shared_node = validators[1].node_pubkey();
    validators[2].node_pubkey = Some(shared_node);
    // 3 and 4 share a BLS key.
    let shared_bls = validators[3].bls_pubkey_compressed.unwrap();
    validators[4].bls_pubkey_compressed = Some(shared_bls);
    // 5 has no BLS key at all, 6 has one that is not a point of the group.
    validators[5].bls_pubkey_compressed = None;
    validators[6].bls_pubkey_compressed = Some([0u8; 48]);

    let genesis = test_genesis(validators, true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(1);
    let entries = checked_snapshot(&chain.bank, 1);

    // The validator without a BLS key is not admitted under SIMD-0357, so it is not in the snapshot at all.
    let no_bls = genesis.validators[5].vote_pubkey();
    assert!(entries.iter().all(|e| e.vote_pubkey != no_bls));
    // Every other validator is there, with its stake and identity, whether or not it gets a signer index.
    assert_eq!(entries.len(), 6);
    for entry in &entries {
        let setup = genesis
            .validators
            .iter()
            .find(|v| v.vote_pubkey() == entry.vote_pubkey)
            .unwrap();
        assert_eq!(entry.node_pubkey, setup.node_pubkey());
        assert!(entry.delegated_stake > 0);
        let expected_bls = setup.bls_pubkey_compressed.unwrap_or([0u8; 48]);
        assert_eq!(entry.bls_pubkey_compressed, expected_bls);
        let expected_index = if entry.vote_pubkey == genesis.validators[0].vote_pubkey() {
            0
        } else {
            u16::MAX
        };
        assert_eq!(entry.bls_signer_index, expected_index, "{}", entry.vote_pubkey);
    }
    // The entry with an unusable BLS key keeps its stake and commission and has no signer index.
    let invalid = genesis.validators[6].vote_pubkey();
    let entry = entries.iter().find(|e| e.vote_pubkey == invalid).unwrap();
    assert_eq!(entry.bls_signer_index, u16::MAX);
    assert_eq!(entry.bls_pubkey_compressed, [0u8; 48]);
}

/// Equal stakes order the signer indices by the compressed BLS key.
#[test]
fn equal_stakes_order_signer_indices_by_bls_key() {
    let validators: Vec<ValidatorSetup> = (0..4).map(|_| ValidatorSetup::new(100 * LAMPORTS_PER_SOL)).collect();
    let mut expected: Vec<_> = validators
        .iter()
        .map(|v| (v.bls_pubkey_compressed.unwrap(), v.vote_pubkey()))
        .collect();
    expected.sort();
    let genesis = test_genesis(validators, true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(1);
    let entries = checked_snapshot(&chain.bank, 1);
    assert_eq!(entries.len(), 4);
    let stakes: Vec<_> = entries.iter().map(|e| e.delegated_stake).collect();
    assert!(stakes.windows(2).all(|w| w[0] == w[1]), "all stakes are equal");
    for (rank, (bls, vote)) in expected.iter().enumerate() {
        let entry = entries.iter().find(|e| e.vote_pubkey == *vote).unwrap();
        assert_eq!(&entry.bls_pubkey_compressed, bls);
        assert_eq!(entry.bls_signer_index, rank as u16);
    }
}

/// The same boundary made twice on two forks gives the same account.
#[test]
fn the_same_epoch_start_on_two_forks() {
    let validators = vec![
        ValidatorSetup::new(100 * LAMPORTS_PER_SOL),
        ValidatorSetup::new(50 * LAMPORTS_PER_SOL),
    ];
    let genesis = test_genesis(validators, true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to(SLOTS_PER_EPOCH - 1);
    let parent = chain.bank.clone();
    assert_eq!(parent.epoch(), 0);
    assert!(published(&parent, 1).is_none());

    let slot = SLOTS_PER_EPOCH;
    let first = std::sync::Arc::new(Bank::new_from_parent(parent.clone(), Default::default(), slot));
    let second = std::sync::Arc::new(Bank::new_from_parent(parent.clone(), Default::default(), slot));
    assert_eq!(first.epoch(), 1);
    assert_eq!(second.epoch(), 1);
    let a = published(&first, 1).unwrap();
    let b = published(&second, 1).unwrap();
    assert_eq!(a.data(), b.data());
    assert_eq!(a.lamports(), b.lamports());
    assert_eq!(a.owner(), b.owner());
    assert_eq!(first.hash(), second.hash());
    // A bank whose parent is already in epoch one is not a boundary: it publishes nothing and changes nothing.
    let child = Bank::new_from_parent(first.clone(), Default::default(), slot + 1);
    let c = published(&child, 1).unwrap();
    assert_eq!(c.data(), a.data());
    assert_eq!(c.lamports(), a.lamports());
    assert!(published(&child, 0).is_some());
    assert!(published(&child, 2).is_none());
    // Another fork from the same parent that jumps straight to a later slot of epoch one is a boundary of its own and
    // publishes the same snapshot.
    let later = Bank::new_from_parent(parent.clone(), Default::default(), slot + 1);
    let l = published(&later, 1).unwrap();
    assert_eq!(l.data(), a.data());
    assert_eq!(l.lamports(), a.lamports());
}

/// Vote-state fields of the snapshot: credits, commissions, collectors, pending rewards, and no clamping.
#[test]
fn snapshot_fields_come_from_the_boundary_vote_state() {
    let mut setup = ValidatorSetup::new(100 * LAMPORTS_PER_SOL);
    setup.inflation_rewards_commission_bps = 12_345; // above 10,000: published as it is
    setup.block_revenue_commission_bps = 7;
    setup.pending_delegator_rewards = 42;
    setup.epoch_credits = vec![(0, 100, 0), (1, 250, 100), (2, 400, 250)];
    setup.inflation_rewards_collector = Some(solana_pubkey::Pubkey::new_unique());
    setup.block_revenue_collector = Some(solana_pubkey::Pubkey::new_unique());
    let expected_collector_inflation = setup.inflation_rewards_collector.unwrap();
    let expected_collector_block = setup.block_revenue_collector.unwrap();
    let genesis = test_genesis(vec![setup], true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    let entries = checked_snapshot(&chain.bank, 0);
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.accumulated_lamports, 400);
    assert_eq!(entry.last_reward_epoch, 2);
    assert_eq!(entry.previous_accumulated_lamports, 250);
    assert_eq!(entry.inflation_rewards_commission_bps, 12_345);
    assert_eq!(entry.block_revenue_commission_bps, 7);
    assert_eq!(entry.pending_delegator_rewards, 42);
    assert_eq!(entry.inflation_rewards_collector, expected_collector_inflation);
    assert_eq!(entry.block_revenue_collector, expected_collector_block);

    // The snapshot of epoch 1 is taken before the rewards of epoch 0 are paid out: what the vote state says at
    // the boundary is what is published.
    chain.advance_to_epoch(1);
    let entries = checked_snapshot(&chain.bank, 1);
    let vote_account = chain
        .bank
        .get_account(&entries[0].vote_pubkey)
        .expect("the vote account of epoch one");
    let vote_state = solana_vote_interface::state::VoteStateV4::deserialize(
        vote_account.data(),
        &entries[0].vote_pubkey,
    )
    .unwrap();
    let last = vote_state.epoch_credits.last().cloned();
    assert_eq!(
        (entries[0].last_reward_epoch, entries[0].accumulated_lamports, entries[0].previous_accumulated_lamports),
        last.unwrap_or((u64::MAX, 0, 0)),
        "the published reward tuple is the last one of the boundary vote state"
    );
}

/// A vote state without epoch credits publishes the absent reward tuple.
#[test]
fn empty_reward_history() {
    let setup = ValidatorSetup::new(100 * LAMPORTS_PER_SOL);
    let genesis = test_genesis(vec![setup], true, true, Switch::AtGenesis);
    let chain = Chain::new(&genesis);
    let entries = checked_snapshot(&chain.bank, 0);
    assert_eq!(entries[0].accumulated_lamports, 0);
    assert_eq!(entries[0].last_reward_epoch, u64::MAX);
    assert_eq!(entries[0].previous_accumulated_lamports, 0);
    assert_eq!(entries[0].pending_delegator_rewards, 0);
}

/// The prerequisites of an active feature are refused, explicitly.
#[test]
#[should_panic(expected = "on_chain_epoch_stakes")]
fn genesis_with_an_incompatible_schedule_offset_is_refused() {
    let genesis = test_genesis(vec![ValidatorSetup::new(100 * LAMPORTS_PER_SOL)], true, true, Switch::AtGenesis);
    let mut genesis = genesis;
    genesis.genesis_config.epoch_schedule =
        solana_epoch_schedule::EpochSchedule::custom(SLOTS_PER_EPOCH, SLOTS_PER_EPOCH / 2, false);
    let _ = Chain::new(&genesis);
}

#[test]
#[should_panic(expected = "on_chain_epoch_stakes")]
fn genesis_without_alpenglow_is_refused() {
    let genesis = test_genesis(vec![ValidatorSetup::new(100 * LAMPORTS_PER_SOL)], false, true, Switch::AtGenesis);
    let _ = Chain::new(&genesis);
}

#[test]
#[should_panic(expected = "on_chain_epoch_stakes")]
fn genesis_without_the_admission_ticket_is_refused() {
    let genesis = test_genesis(vec![ValidatorSetup::new(100 * LAMPORTS_PER_SOL)], true, false, Switch::AtGenesis);
    let _ = Chain::new(&genesis);
}

/// With the feature inactive, an incompatible schedule offset is fine, as SIMD-0676 requires.
#[test]
fn an_incompatible_schedule_offset_with_the_feature_off_is_fine() {
    let mut genesis = test_genesis(vec![ValidatorSetup::new(100 * LAMPORTS_PER_SOL)], true, true, Switch::Off);
    genesis.genesis_config.epoch_schedule =
        solana_epoch_schedule::EpochSchedule::custom(SLOTS_PER_EPOCH, SLOTS_PER_EPOCH / 2, false);
    let mut chain = Chain::new(&genesis);
    chain.advance_to(SLOTS_PER_EPOCH * 3);
    for epoch in 0..4 {
        assert!(chain.bank.get_account(&epoch_stakes_address(epoch)).is_none());
    }
    assert_eq!(chain.bank.capitalization(), chain.bank.calculate_capitalization_for_tests());
}

/// A chain without any validator publishes an empty snapshot.
#[test]
fn an_empty_validator_set_publishes_an_empty_snapshot() {
    let genesis = test_genesis(vec![], true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    let account = published(&chain.bank, 0).unwrap();
    let header = parse_header(account.data());
    assert_eq!(header.version, 1);
    assert_eq!(header.num_entries, 0);
    assert_eq!(header.epoch, 0);
    assert_eq!(header.total_stake, 0);
    assert_eq!(account.data().len(), 32);
    assert!(padding_is_zero(account.data()));
    assert_eq!(
        account.lamports(),
        chain.bank.get_minimum_balance_for_rent_exemption(32)
    );
    // A boundary with nobody staked still publishes an empty snapshot for the new epoch.
    let bank = std::sync::Arc::new(Bank::new_from_parent(
        chain.bank.clone(),
        Default::default(),
        SLOTS_PER_EPOCH,
    ));
    assert_eq!(bank.epoch(), 1);
    let account = published(&bank, 1).unwrap();
    assert_eq!(parse_header(account.data()).num_entries, 0);
    assert_eq!(parse_header(account.data()).epoch, 1);
    assert_eq!(bank.capitalization(), bank.calculate_capitalization_for_tests());
}

/// Only the vote accounts admitted under SIMD-0357 are in the snapshot: a vote account without a BLS key or without the
/// balance for its admission ticket is left out, and its delegated stake is not in the header's total.
#[test]
fn only_the_admitted_vote_accounts_are_in_the_snapshot() {
    let admitted = ValidatorSetup::seeded(0, 200 * LAMPORTS_PER_SOL);
    let mut too_poor = ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL);
    too_poor.vote_lamports = 30_000_000;
    let mut no_bls = ValidatorSetup::seeded(2, 100 * LAMPORTS_PER_SOL);
    no_bls.bls_pubkey_compressed = None;
    let mut zero_stake = ValidatorSetup::seeded(3, 100 * LAMPORTS_PER_SOL);
    // Only the rent-exempt reserve is in the stake account: nothing is delegated.
    zero_stake.stake_lamports = 2_282_880;
    let admitted_vote = admitted.vote_pubkey();
    let excluded = [too_poor.vote_pubkey(), no_bls.vote_pubkey(), zero_stake.vote_pubkey()];
    let genesis = test_genesis(vec![admitted, too_poor, no_bls, zero_stake], true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(2);
    let entries = checked_snapshot(&chain.bank, 2);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].vote_pubkey, admitted_vote);
    for excluded in excluded {
        assert!(entries.iter().all(|entry| entry.vote_pubkey != excluded));
    }
    let account = published(&chain.bank, 2).unwrap();
    assert_eq!(parse_header(account.data()).total_stake, entries[0].delegated_stake);
}

/// A stake that only activates later counts from the epoch it is effective in, and until then its vote account is not selected.
#[test]
fn a_stake_that_activates_later_appears_when_it_counts() {
    let early = ValidatorSetup::seeded(0, 200 * LAMPORTS_PER_SOL);
    let mut late = ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL);
    late.activation_epoch = 3;
    let late_vote = late.vote_pubkey();
    let nominal_stake = 100 * LAMPORTS_PER_SOL;
    let genesis = test_genesis(vec![early, late], true, true, Switch::AtGenesis);
    let mut chain = Chain::new(&genesis);
    let mut seen_partial = false;
    for epoch in 0..=7u64 {
        if epoch > 0 {
            chain.advance_to_epoch(epoch);
        }
        let entries = checked_snapshot(&chain.bank, epoch);
        match entries.iter().find(|entry| entry.vote_pubkey == late_vote) {
            None => assert!(
                epoch <= 3,
                "the late validator is selected from the epoch its stake is effective in"
            ),
            Some(entry) => {
                assert!(epoch >= 4);
                assert!(entry.delegated_stake > 0);
                // The published stake is the effective stake of this epoch, not the nominal one, while it warms up.
                assert!(entry.delegated_stake <= nominal_stake);
                if entry.delegated_stake < nominal_stake {
                    seen_partial = true;
                }
            }
        }
    }
    assert!(
        seen_partial,
        "a warming up stake is published with what is effective, not with its nominal amount"
    );
}

/// Two runs of the same chain agree in every hash and every snapshot byte: nothing depends on the order of a hash map.
#[test]
fn two_runs_of_the_same_chain_agree() {
    let build = || {
        let validators = vec![
            ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(1, 300 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(2, 100 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(3, 100 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(4, 50 * LAMPORTS_PER_SOL),
        ];
        let genesis = test_genesis(validators, true, true, Switch::AtGenesis);
        Chain::new(&genesis)
    };
    let mut a = build();
    let mut b = build();
    for epoch in 0..=9u64 {
        if epoch > 0 {
            a.advance_to_epoch(epoch);
            b.advance_to_epoch(epoch);
        }
        a.bank.freeze();
        b.bank.freeze();
        assert_eq!(a.bank.hash(), b.bank.hash(), "epoch {epoch}");
        assert_eq!(a.bank.capitalization(), b.bank.capitalization());
        for snapshot_epoch in 0..=epoch {
            let (x, y) = (
                published(&a.bank, snapshot_epoch),
                published(&b.bank, snapshot_epoch),
            );
            assert_eq!(
                x.as_ref().map(|account| (account.lamports(), account.data().to_vec())),
                y.as_ref().map(|account| (account.lamports(), account.data().to_vec())),
                "snapshot of epoch {snapshot_epoch} at epoch {epoch}"
            );
        }
    }
}
