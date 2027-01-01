// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! SIMD-0676: only the runtime creates and closes the epoch stakes accounts. Transactions cannot modify their data or owner, or debit their
//! lamports; they can fund them, and a funded address does not prove publication.

use {
    solana_account::ReadableAccount,
    solana_message::Message,
    solana_runtime::bank::Bank,
    solana_sdk_ids::{system_program, vote as vote_program},
    solana_signer::Signer,
    solana_system_interface::instruction as system_instruction,
    solana_transaction::Transaction,
    stakes_tests::*,
};

/// A chain in the middle of epoch 1 with a snapshot of epoch 1 and of epoch 0 published.
fn chain_with_a_published_snapshot() -> Chain {
    let genesis = test_genesis(
        vec![
            ValidatorSetup::seeded(0, 300 * LAMPORTS_PER_SOL),
            ValidatorSetup::seeded(1, 100 * LAMPORTS_PER_SOL),
        ],
        true,
        true,
        Switch::AtGenesis,
    );
    let mut chain = Chain::new(&genesis);
    chain.advance_to_epoch(1);
    chain.advance_to(chain.bank.slot() + 4);
    chain
}

/// Try a transaction built from `instructions`, with `signers` signing. Returns what the bank says.
fn try_transaction(
    bank: &Bank,
    instructions: &[solana_instruction::Instruction],
    payer: &solana_keypair::Keypair,
    signers: &[&solana_keypair::Keypair],
) -> Result<(), solana_transaction_error::TransactionError> {
    let message = Message::new(instructions, Some(&payer.pubkey()));
    let mut transaction = Transaction::new_unsigned(message);
    transaction
        .try_partial_sign(signers, bank.last_blockhash())
        .expect("the signers we have can sign");
    bank.process_transaction(&transaction)
}

fn assert_unchanged(bank: &Bank, epoch: u64, before: &(u64, Vec<u8>, solana_pubkey::Pubkey)) {
    let after = published(bank, epoch).expect("the snapshot is still there");
    assert_eq!(after.lamports(), before.0, "balance of the snapshot of epoch {epoch}");
    assert_eq!(after.data(), before.1.as_slice(), "data of the snapshot of epoch {epoch}");
    assert_eq!(*after.owner(), before.2, "owner of the snapshot of epoch {epoch}");
}

#[test]
fn transactions_cannot_change_a_published_account() {
    let chain = chain_with_a_published_snapshot();
    let bank = chain.bank.clone();
    let payer = chain.mint.insecure_clone();
    let other = solana_keypair::Keypair::new();
    let epoch = 1u64;
    let address = epoch_stakes_address(epoch);
    let before = {
        let account = published(&bank, epoch).unwrap();
        (account.lamports(), account.data().to_vec(), *account.owner())
    };

    // A transfer out of the address: the address would have to sign, and a program derived address cannot.
    let result = try_transaction(
        &bank,
        &[system_instruction::transfer(&address, &payer.pubkey(), 1)],
        &payer,
        &[&payer],
    );
    assert!(result.is_err(), "a transfer out of a snapshot must fail: {result:?}");
    assert_unchanged(&bank, epoch, &before);

    // Changing the owner: the address would have to sign.
    let result = try_transaction(
        &bank,
        &[system_instruction::assign(&address, &system_program::id())],
        &payer,
        &[&payer],
    );
    assert!(result.is_err(), "an assign of a snapshot must fail: {result:?}");
    assert_unchanged(&bank, epoch, &before);

    // Growing the data: the address would have to sign.
    let result = try_transaction(
        &bank,
        &[system_instruction::allocate(&address, 1_000)],
        &payer,
        &[&payer],
    );
    assert!(result.is_err(), "an allocate of a snapshot must fail: {result:?}");
    assert_unchanged(&bank, epoch, &before);

    // Creating an account at the address: the new account would have to sign.
    let result = try_transaction(
        &bank,
        &[system_instruction::create_account(
            &payer.pubkey(),
            &address,
            10 * LAMPORTS_PER_SOL,
            64,
            &system_program::id(),
        )],
        &payer,
        &[&payer],
    );
    assert!(result.is_err(), "creating an account at a snapshot address must fail: {result:?}");
    assert_unchanged(&bank, epoch, &before);

    // A program that is handed the account as a writable account of its own: the vote program will not write an account it
    // does not own.
    let vote_instruction = solana_vote_interface::instruction::update_validator_identity(
        &address,
        &payer.pubkey(),
        &other.pubkey(),
    );
    let result = try_transaction(&bank, &[vote_instruction], &payer, &[&payer]);
    assert!(result.is_err(), "a program must not write a snapshot: {result:?}");
    assert_unchanged(&bank, epoch, &before);

    // Nor may a transaction take the lamports of the address by way of a program: the vote program cannot move them.
    let deposit = solana_vote_interface::instruction::deposit_delegator_rewards(&address, &payer.pubkey(), 1);
    let result = try_transaction(&bank, &[deposit], &payer, &[&payer]);
    assert!(result.is_err(), "a program must not debit a snapshot: {result:?}");
    assert_unchanged(&bank, epoch, &before);
}

#[test]
fn transactions_can_fund_a_snapshot_but_do_not_publish_one() {
    let chain = chain_with_a_published_snapshot();
    let bank = chain.bank.clone();
    let payer = chain.mint.insecure_clone();
    let epoch = 1u64;
    let address = epoch_stakes_address(epoch);
    let before = {
        let account = published(&bank, epoch).unwrap();
        (account.lamports(), account.data().to_vec(), *account.owner())
    };

    // A transfer into a published account succeeds: the balance grows, the data and the owner stay.
    let result = try_transaction(
        &bank,
        &[system_instruction::transfer(&payer.pubkey(), &address, 3 * LAMPORTS_PER_SOL)],
        &payer,
        &[&payer],
    );
    assert_eq!(result, Ok(()));
    let after = published(&bank, epoch).unwrap();
    assert_eq!(after.lamports(), before.0 + 3 * LAMPORTS_PER_SOL);
    assert_eq!(after.data(), before.1.as_slice());
    assert_eq!(*after.owner(), before.2);

    // The funded address still authenticates as a snapshot: address, owner, version, header epoch and length.
    let header = parse_header(after.data());
    assert_eq!(header.version, 1);
    assert_eq!(header.epoch, epoch);
    assert_eq!(after.data().len(), data_len(header.num_entries as usize));

    // A transfer into a future address makes a system-owned placeholder: funded, but not a snapshot.
    let future = epoch_stakes_address(6);
    let result = try_transaction(
        &bank,
        &[system_instruction::transfer(&payer.pubkey(), &future, 2 * LAMPORTS_PER_SOL)],
        &payer,
        &[&payer],
    );
    assert_eq!(result, Ok(()));
    let placeholder = bank.get_account(&future).unwrap();
    assert_eq!(placeholder.lamports(), 2 * LAMPORTS_PER_SOL);
    assert!(published(&bank, 6).is_none(), "a funded address alone does not prove publication");
    assert!(placeholder.data().is_empty());

    // A transfer into an address of a past epoch that was never published is fine as well, and stays a placeholder.
    let past = epoch_stakes_address(0);
    assert!(published(&bank, 0).is_some());
    let result = try_transaction(
        &bank,
        &[system_instruction::transfer(&payer.pubkey(), &past, 1 * LAMPORTS_PER_SOL)],
        &payer,
        &[&payer],
    );
    assert_eq!(result, Ok(()));
    assert!(published(&bank, 0).is_some());

    // The vote program will not write a placeholder either.
    let vote_instruction = solana_vote_interface::instruction::update_validator_identity(
        &future,
        &payer.pubkey(),
        &payer.pubkey(),
    );
    let result = try_transaction(&bank, &[vote_instruction], &payer, &[&payer]);
    assert!(result.is_err());
    assert!(published(&bank, 6).is_none());

    // And the capitalization still is the sum of all balances.
    assert_eq!(bank.capitalization(), bank.calculate_capitalization_for_tests());
}

/// The owner address is nobody's program: nothing is deployed there and the runtime never writes an account there.
#[test]
fn the_owner_address_is_never_touched() {
    let chain = chain_with_a_published_snapshot();
    let bank = chain.bank.clone();
    assert!(bank.get_account(&EPOCH_STAKES_OWNER).is_none());
    // The address is not a reserved account key: transactions can name it.
    assert!(!bank.get_reserved_account_keys().contains(&EPOCH_STAKES_OWNER));
    for epoch in 0..3 {
        assert!(!bank.get_reserved_account_keys().contains(&epoch_stakes_address(epoch)));
    }
    // Nor does the runtime create an account at the owner address when the feature turns on at a later epoch.
    let genesis = test_genesis(
        vec![ValidatorSetup::seeded(0, 100 * LAMPORTS_PER_SOL)],
        true,
        true,
        Switch::Pending,
    );
    let mut late = Chain::new(&genesis);
    late.advance_to_epoch(2);
    assert!(feature_active(&late.bank));
    assert!(late.bank.get_account(&EPOCH_STAKES_OWNER).is_none());
    assert!(late.bank.get_account(&vote_program::id()).is_some());
}
