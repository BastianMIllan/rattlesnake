//! Programs and transactions at the addresses of the epoch stakes. Everybody may read them and send lamports to them, nobody can do anything else:
//! the accounts belong to an address without a program, and nobody can sign for them.

use {
    solana_account::{AccountSharedData, ReadableAccount, WritableAccount},
    solana_instruction::{AccountMeta, Instruction},
    solana_instruction_error::InstructionError,
    solana_keypair::Keypair,
    solana_loader_v3_interface::{get_program_data_address, state::UpgradeableLoaderState},
    solana_message::Message,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_sdk_ids::{bpf_loader_upgradeable, system_program},
    solana_signer::Signer,
    solana_system_interface::instruction as system,
    solana_transaction::Transaction,
    solana_transaction_error::TransactionError,
    solana_vote_interface::instruction as vote,
    stakes_tests::{
        chain::{Chain, SOL, Setup, is_plain, key, payer},
        text::{self, address},
    },
    std::collections::BTreeSet,
};

const MEDDLER: &[u8] = include_bytes!("../programs/meddler.so");

fn program() -> Pubkey {
    key("meddler", 0)
}
/// An account of the program with lamports
fn purse() -> Pubkey {
    key("purse", 0)
}
fn withdrawer() -> Keypair {
    Keypair::new_from_array([2; 32])
}
fn loader_account(state: &UpgradeableLoaderState, head: usize, elf: &[u8]) -> AccountSharedData {
    let mut data = bincode::serialize(state).unwrap();
    data.resize(head, 0);
    data.extend_from_slice(elf);
    let mut account = AccountSharedData::new(Rent::default().minimum_balance(data.len()), 0, &bpf_loader_upgradeable::id());
    account.set_data_from_slice(&data);
    account
}
fn chain() -> Chain {
    let mut setup = Setup::usual(true);
    for validator in &mut setup.validators {
        validator.state.authorized_withdrawer = withdrawer().pubkey();
    }
    let data = get_program_data_address(&program());
    let code = UpgradeableLoaderState::ProgramData { slot: 0, upgrade_authority_address: None };
    let code = loader_account(&code, UpgradeableLoaderState::size_of_programdata_metadata(), MEDDLER);
    let state = UpgradeableLoaderState::Program { programdata_address: data };
    let mut account = loader_account(&state, UpgradeableLoaderState::size_of_program(), &[]);
    account.set_executable(true);
    setup.accounts = vec![(program(), account), (data, code), (purse(), AccountSharedData::new(100 * SOL, 0, &program()))];
    let mut chain = Chain::new(&setup);
    chain.go_to(1);
    chain
}

const FLIP: u8 = 0;
const TAKE: u8 = 1;
const GIVE: u8 = 2;
const OWN: u8 = 3;
const RESIZE: u8 = 4;
const READ: u8 = 5;

fn meddle(what: u8, target: &Pubkey, writable: bool, n: u64) -> Instruction {
    let mut data = [0; 16];
    data[0] = what;
    data[8..].copy_from_slice(&n.to_le_bytes());
    let target = AccountMeta { pubkey: *target, is_signer: false, is_writable: writable };
    Instruction { program_id: program(), accounts: vec![target, AccountMeta::new(purse(), false)], data: data.to_vec() }
}
/// What the program reads there
fn read(chain: &Chain, target: &Pubkey, at: u64) -> Result<Vec<u8>, TransactionError> {
    let message = Message::new(&[meddle(READ, target, at % 2 == 0, at)], Some(&payer().pubkey()));
    let transaction = Transaction::new(&[payer()], message, chain.bank.last_blockhash());
    let done = chain.bank.process_transaction_with_metadata(transaction)?;
    done.status.map(|()| done.return_data.map_or(vec![], |data| data.data))
}
/// The instruction fails, and the account is the same afterwards.
fn fails(chain: &Chain, target: &Pubkey, instruction: Instruction, signers: &[&Keypair]) -> InstructionError {
    let before = chain.account(target);
    let what = format!("{} {:?}", instruction.program_id, instruction.data);
    let result = chain.run(&[instruction], signers);
    assert!(chain.account(target) == before, "{what} has changed {target}");
    match result {
        Err(TransactionError::InstructionError(0, error)) => error,
        other => panic!("{what}: {other:?}"),
    }
}
fn unsigned(mut instruction: Instruction) -> Instruction {
    instruction.accounts.iter_mut().for_each(|account| account.is_signer &= account.pubkey == payer().pubkey());
    instruction
}

/// Everything that changes more than the balance, and everything that makes the balance smaller
fn nobody_can_change(chain: &Chain, epoch: u64) {
    let target = address(epoch);
    let account = chain.account(&target);
    let len = account.as_ref().map_or(0, |account| account.data().len()) as u64;
    if len > 0 {
        for at in [0, 4, 8, 16, 24, 32, 32 + 64, 32 + 84, len - 1] {
            assert_eq!(fails(chain, &target, meddle(FLIP, &target, true, at), &[]), InstructionError::ExternalAccountDataModified);
            fails(chain, &target, meddle(FLIP, &target, false, at), &[]);
        }
        for length in [0, 1, 32, len - 248, len - 1, len + 1, len + 248, len + 10_240] {
            fails(chain, &target, meddle(RESIZE, &target, true, length), &[]);
        }
    }
    if account.is_some() {
        for lamports in [1, 890_879, chain.balance(&target)] {
            assert_eq!(fails(chain, &target, meddle(TAKE, &target, true, lamports), &[]), InstructionError::ExternalAccountLamportSpend);
            fails(chain, &target, meddle(TAKE, &target, false, lamports), &[]);
        }
    }
    assert_eq!(fails(chain, &target, meddle(OWN, &target, true, 7), &[]), InstructionError::ModifiedProgramId);
    // the system program, without the signature that nobody can give
    let to = payer().pubkey();
    for instruction in [
        system::transfer(&target, &to, 1),
        system::assign(&target, &program()),
        system::allocate(&target, 32),
        system::create_account(&to, &target, 10 * SOL, 280, &text::owner()),
        system::create_account_with_seed(&to, &target, &to, "epoch_stakes", 10 * SOL, 280, &text::owner()),
    ] {
        fails(chain, &target, unsigned(instruction), &[]);
    }
    // To the owner that it has already, "assign" does nothing, and needs no signature for that.
    let before = chain.account(&target);
    let assigned = chain.run(&[unsigned(system::assign(&target, &text::owner()))], &[]);
    assert_eq!(assigned.is_ok(), before.as_ref().is_some_and(|account| account.owner() == &text::owner()));
    assert!(chain.account(&target) == before);
    // nobody can run it either
    let run = Instruction { program_id: target, accounts: vec![], data: vec![] };
    let before = chain.account(&target);
    assert!(chain.run(&[run], &[]).is_err());
    assert!(chain.account(&target) == before);
}

#[test]
fn published_expired_and_future() {
    let mut chain = chain();
    for epoch in 1..=10 {
        chain.start(epoch, 0);
        let (first, last) = (epoch.saturating_sub(7), epoch);
        // in the very block that has published it
        for target in BTreeSet::from([first, last - 1, last]) {
            let data = chain.account(&address(target)).unwrap().data().to_vec();
            for entry in 0..5 {
                let at = 32 + entry * 248;
                assert_eq!(read(&chain, &address(target), at as u64).unwrap(), &data[at..at + 248]);
            }
            nobody_can_change(&chain, target);
        }
        nobody_can_change(&chain, last + 1);
        if epoch > 7 {
            assert!(chain.account(&address(first - 1)).is_none());
            nobody_can_change(&chain, first - 1);
        }
        chain.go_to(chain.slot() + 1);
        nobody_can_change(&chain, last);
    }
}

#[test]
fn everybody_can_give() {
    let mut chain = chain();
    chain.walk_to(3);
    let vote_account = key("vote", 1);
    let minimum = Rent::default().minimum_balance(32 + 5 * 248);
    // a program, the system program and the vote program
    let given = [(0, 1), (1, 20), (2, 300), (3, 4_000)];
    for (epoch, lamports) in given {
        let target = address(epoch);
        let before = chain.account(&target).unwrap();
        chain.run(&[meddle(GIVE, &target, true, lamports)], &[]).unwrap();
        chain.transfer(&target, lamports).unwrap();
        chain.run(&[vote::withdraw(&vote_account, &withdrawer().pubkey(), lamports, &target)], &[&withdrawer()]).unwrap();
        let after = chain.account(&target).unwrap();
        assert_eq!(after.lamports(), before.lamports() + 3 * lamports);
        assert!(after.data() == before.data() && after.owner() == before.owner() && after.executable() == before.executable());
        // a program can't if it says that it only reads
        assert_eq!(fails(&chain, &target, meddle(GIVE, &target, false, 1), &[]), InstructionError::ReadonlyLamportChange);
    }
    // The program can give to an address whose turn is in two epochs: as much as an empty account needs, and one lamport less.
    let empty = Rent::default().minimum_balance(0);
    chain.run(&[meddle(GIVE, &address(5), true, empty)], &[]).unwrap();
    assert!(is_plain(chain.account(&address(5)), empty));
    assert!(chain.run(&[meddle(GIVE, &address(6), true, empty - 1)], &[]).is_err());
    assert!(chain.account(&address(6)).is_none());
    // the gifts stay as long as the accounts do, and are burned with them; the one for the future is used
    for epoch in 4..=12 {
        let made = chain.made;
        chain.start(epoch, 0);
        assert_eq!(chain.made - made, if epoch == 5 { minimum - empty } else { minimum }, "epoch {epoch}");
        for (gone, lamports) in given {
            let balance = if epoch <= gone + 7 { minimum + 3 * lamports } else { 0 };
            assert_eq!(chain.balance(&address(gone)), balance, "epoch {epoch}, account of {gone}");
        }
    }
    assert_eq!(chain.burned, 5 * minimum + 3 * 4_321);
    // an address whose time is over is an ordinary one again
    chain.run(&[meddle(GIVE, &address(2), true, empty)], &[]).unwrap();
    assert!(is_plain(chain.account(&address(2)), empty));
    nobody_can_change(&chain, 2);
    chain.start(13, 0);
    assert!(is_plain(chain.account(&address(2)), empty));
}

/// The account that is closed at the next start of an epoch is used by transactions until the last block before it.
#[test]
fn up_to_the_last_block() {
    let mut chain = chain();
    chain.walk_to(7);
    let last = chain.bank.epoch_schedule().get_last_slot_in_epoch(7);
    chain.go_to(last);
    let (old, new) = (address(0), address(8));
    chain.transfer(&old, 5).unwrap();
    chain.transfer(&new, 3 * SOL).unwrap();
    assert!(read(&chain, &old, 32).is_ok());
    let burned = chain.burned;
    chain.go_to(last + 1);
    assert_eq!(chain.burned - burned, Rent::default().minimum_balance(32 + 5 * 248) + 5);
    // reading past the end of an account without data fails
    assert!(read(&chain, &old, 32).is_err());
    assert!(chain.account(&old).is_none());
    assert_eq!(chain.balance(&new), 3 * SOL);
    assert_eq!(&read(&chain, &new, 0).unwrap()[..16], [1, 0, 0, 0, 5, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0]);
    let owner = chain.account(&new).unwrap();
    assert_eq!(owner.owner(), &text::owner());
    assert_ne!(owner.owner(), &system_program::id());
}
