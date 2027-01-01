//! Who may not change the accounts, and where the feature may not be active.

use {
    solana_account::{AccountSharedData, ReadableAccount, WritableAccount},
    solana_epoch_schedule::EpochSchedule,
    solana_instruction::{AccountMeta, Instruction},
    solana_instruction_error::InstructionError as Wrong,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::bank::Bank,
    solana_sdk_ids::{system_program, sysvar},
    solana_signer::Signer,
    solana_system_interface::instruction as system,
    solana_transaction_error::TransactionError,
    stakes_tests::{model::address, *},
};

const MEDDLER: &[u8] = include_bytes!("../programs/meddler.so");

fn no_signature(mut instruction: Instruction) -> Instruction {
    instruction.accounts.iter_mut().for_each(|a| a.is_signer = false);
    instruction
}

/// A program and the instructions of the system program try everything they have, on a published account, an old one, one that has expired and one of
/// the next epoch where lamports are waiting. Nothing but the lamports that somebody gives changes.
#[test]
fn programs_and_transactions() {
    let meddler = key("meddler");
    let mut chain = Chain::new(&Start::default());
    chain.stride_to(9);
    chain.program(&meddler, MEDDLER);
    let mut mine = AccountSharedData::new(100 * SOL, 64, &meddler);
    chain.store(&key("mine"), &mine);
    chain.next();
    chain.send(1, SOL).unwrap();
    chain.send(10, SOL).unwrap();
    let payer = chain.payer.pubkey();
    for epoch in [9, 3, 1, 10] {
        let target = address(epoch);
        let before = chain.account(&target);
        let published = (2..10).contains(&epoch);
        let call = |what: u8, n: u64| {
            let mut data = vec![what, 0, 0, 0, 0, 0, 0, 0];
            data.extend(n.to_le_bytes());
            data.extend(b"epoch_stakes");
            data.extend(epoch.to_le_bytes());
            // the same seeds are an address for this program as well, but another one
            data.push(Pubkey::find_program_address(&[b"epoch_stakes", &epoch.to_le_bytes()], &meddler).1);
            let accounts = vec![
                AccountMeta::new(target, false),
                AccountMeta::new(key("mine"), false),
                AccountMeta::new_readonly(system_program::id(), false),
            ];
            Instruction { program_id: meddler, accounts, data }
        };
        // reading is for everybody
        chain.run(&[call(0, 0)], &[]).unwrap();
        // 1 writes one byte, in front, in the middle, behind the end; 2 takes lamports; 4 another length; 5 another owner; 6 to 8 through the system
        // program with the seeds of the address
        let len = before.data().len() as u64;
        for (what, n) in [(1, 0), (1, 700), (1, len), (2, 1), (2, before.lamports()), (4, 0), (4, 32), (4, len + 8), (5, 0), (6, 1), (7, 0), (8, 9)] {
            let (result, logs) = chain.run_with_logs(&[call(what, n)], &[]);
            // writing no other length is no change
            let allowed = what == 4 && n == len;
            let wanted = match what {
                1 if n < len => Wrong::ExternalAccountDataModified,
                1 => Wrong::AccountDataTooSmall,
                2 => Wrong::ExternalAccountLamportSpend,
                4 => Wrong::ExternalAccountDataModified,
                5 => Wrong::ModifiedProgramId,
                _ => Wrong::PrivilegeEscalation,
            };
            let wanted = if allowed { Ok(()) } else { Err(TransactionError::InstructionError(1, wanted)) };
            assert_eq!(result, wanted, "epoch {epoch}, {what} {n}: {logs:?}");
            assert_eq!(chain.account(&target), before, "epoch {epoch}, {what} {n}: {logs:?}");
        }
        // lamports for it are fine, from a program as well
        chain.run(&[call(3, 7)], &[]).unwrap();
        mine.set_lamports(mine.lamports() - 7);
        assert_eq!(chain.account(&key("mine")).lamports(), mine.lamports());
        match chain.there.get_mut(&epoch).unwrap() {
            There::Published { lamports, .. } | There::Placeholder(lamports) | There::Stray { lamports, .. } => *lamports += 7,
        }
        chain.check();

        let before = chain.account(&target);
        let in_instruction = |e| TransactionError::InstructionError(1, e);
        for (instruction, wanted) in [
            (no_signature(system::transfer(&target, &payer, 1)), in_instruction(Wrong::MissingRequiredSignature)),
            (no_signature(system::assign(&target, &meddler)), in_instruction(Wrong::MissingRequiredSignature)),
            (no_signature(system::allocate(&target, 10)), in_instruction(Wrong::MissingRequiredSignature)),
            // there is something already (0), and it isn't the address that belongs to this seed (5)
            (no_signature(system::create_account(&payer, &target, 50 * SOL, 1272, &model::owner())), in_instruction(Wrong::Custom(0))),
            (
                system::create_account_with_seed(&payer, &target, &payer, "epoch_stakes", 50 * SOL, 1272, &model::owner()),
                in_instruction(Wrong::Custom(5)),
            ),
            (no_signature(system::assign_with_seed(&target, &model::owner(), "epoch_stakes", &meddler)), in_instruction(Wrong::Custom(5))),
            // neither the owner nor the account is a program
            (
                Instruction { program_id: model::owner(), accounts: vec![AccountMeta::new(target, false)], data: vec![] },
                TransactionError::ProgramAccountNotFound,
            ),
            (
                Instruction { program_id: target, accounts: vec![AccountMeta::new(target, false)], data: vec![] },
                TransactionError::InvalidProgramForExecution,
            ),
        ] {
            assert_eq!(chain.run(&[instruction], &[]), Err(wanted));
            assert_eq!(chain.account(&target), before);
        }
        // an address of an epoch that is far away and still empty can't be taken either
        let empty = address(1_000 + epoch);
        let create = no_signature(system::create_account(&payer, &empty, 50 * SOL, 1272, &model::owner()));
        assert_eq!(chain.run(&[create], &[]), Err(in_instruction(Wrong::MissingRequiredSignature)));
        assert_eq!(*before.owner(), if published { model::owner() } else { system_program::id() });
    }
    // and the chain goes on as if nothing had been
    chain.stride_to(18);
}

/// Anybody can give accounts of his own to the owner of the snapshots, with any data, and nobody can change them any more. They are not at the address
/// of an epoch, so they are no snapshots: never closed, never counted.
#[test]
fn imitations() {
    let mut chain = Chain::new(&Start::default());
    chain.stride_to(5);
    let real = chain.account(&address(5)).data().to_vec();
    let lamports = Rent::default().minimum_balance(real.len());
    let fake = keypair("fake");
    chain.run(&[system::create_account(&chain.payer.pubkey(), &fake.pubkey(), lamports, real.len() as u64, &model::owner())], &[&fake]).unwrap();
    // lamports at the address of the owner itself
    chain.run(&[system::transfer(&chain.payer.pubkey(), &model::owner(), SOL)], &[]).unwrap();
    let copy = key("copy");
    chain.store(&copy, &AccountSharedData::new_with_data(lamports, real.clone(), &model::owner()));
    for epoch in 6..20 {
        chain.stride_to(epoch);
    }
    assert_eq!(chain.account(&fake.pubkey()).data(), vec![0; real.len()]);
    assert_eq!(chain.account(&copy).data(), real);
    let (config, full) = chain.full();
    chain.load(&config, &full, None).unwrap();
}

/// What only a genesis block can do: something of the owner is at the address of an epoch before its time. The snapshot replaces it, and its lamports
/// count like those of anybody else.
#[test]
fn in_the_way_from_genesis() {
    let junk = AccountSharedData::new_with_data(3 * SOL, vec![9; 77], &model::owner());
    let other = AccountSharedData::new_with_data(4 * SOL, vec![9; 78], &key("another program"));
    for published_from_genesis in [true, false] {
        let accounts = vec![(address(0), junk.clone()), (address(3), junk.clone()), (address(4), other.clone())];
        let mut chain = Chain::new_unchecked(&Start { accounts, published_from_genesis, ..Start::default() });
        if !published_from_genesis {
            chain.order(&simd_0676());
        }
        chain.stride_to(4);
        for (epoch, lamports) in [(3, 3 * SOL), (4, 4 * SOL)] {
            let account = chain.account(&address(epoch));
            assert_eq!((account.lamports(), *account.owner(), account.data().len()), (lamports, model::owner(), 1272));
            assert_eq!(account.data()[..16], [&1u32.to_le_bytes()[..], &5u32.to_le_bytes(), &epoch.to_le_bytes()].concat());
        }
        chain.check_capitalization();
        // it has the owner of the snapshots, so it goes as soon as its epoch isn't retained: in 8, or already when the feature comes
        assert_eq!(chain.account(&address(0)).lamports() > 0, published_from_genesis);
        chain.stride_to(8);
        assert_eq!(chain.account(&address(0)).lamports(), 0);
        chain.check_capitalization();
    }
}

fn panics(f: impl FnOnce()) -> String {
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).expect_err("this has to be rejected");
    panic.downcast_ref::<String>().cloned().or(panic.downcast_ref::<&str>().map(|s| s.to_string())).unwrap()
}

/// The genesis block or the boundary that would turn the feature on is rejected if the schedule has another offset, or if Alpenglow isn't active.
#[test]
fn rejected_activation() {
    for offset in [1, 31, 33, 64] {
        let schedule = EpochSchedule::custom(SLOTS, offset, false);
        let start = Start { schedule: schedule.clone(), ..Start::default() };
        assert!(panics(|| drop(Bank::new_for_tests(&start.genesis()))).contains("leader_schedule_slot_offset is"));
        let mut chain = Chain::new(&Start { schedule, ..Start::never() });
        chain.stride_to(2);
        chain.order(&simd_0676());
        // the rest of the epoch is as before
        chain.go_to(chain.first_slot(3) - 1);
        let next = chain.first_slot(3);
        assert!(panics(|| chain.go_to(next)).contains("leader_schedule_slot_offset is"));
    }
    let start = Start { alpenglow: false, ..Start::default() };
    assert!(panics(|| drop(Bank::new_for_tests(&start.genesis()))).contains("Alpenglow"));
    let mut chain = Chain::new(&Start { alpenglow: false, ..Start::never() });
    chain.order(&simd_0676());
    assert!(panics(|| chain.stride_to(1)).contains("Alpenglow"));
}

/// Somebody has put lamports there long before the feature comes: they stay, without an owner, in epochs that are never published.
#[test]
fn placeholders_before_the_activation() {
    let mut chain = Chain::new(&Start::never());
    chain.stride_to(2);
    for epoch in [0, 1, 2, 3, 4, 5, 6] {
        chain.send(epoch, SOL).unwrap();
    }
    chain.order(&simd_0676());
    chain.stride_to(2 + 1);
    for epoch in [4, 13] {
        chain.stride_to(epoch);
    }
    // 0, 1 and 2 were never published, the others were and are closed
    let waiting: Vec<_> = chain.there.iter().filter(|(_, t)| matches!(t, There::Placeholder(_))).map(|x| *x.0).collect();
    assert_eq!(waiting, [0, 1, 2]);
    assert_eq!(chain.there.len(), 3 + 8);
}

/// A rate that isn't the one of mainnet, and one of zero, where the engine still gives every account one lamport, as it does for all others.
#[test]
fn other_rents() {
    for per_byte in [1, 500, 20_000] {
        let rent = Rent::with_lamports_per_byte(per_byte);
        let mut chain = Chain::new(&Start { rent, ..Start::default() });
        chain.stride_to(1);
        chain.stride_to(10);
    }
    let mut chain = Chain::new_unchecked(&Start { rent: Rent::free(), ..Start::default() });
    chain.stride_to(2);
    assert_eq!(chain.account(&address(2)).lamports(), 1);
    chain.check_capitalization();
    chain.stride_to(10);
    assert_eq!(chain.account(&address(2)).lamports(), 0);
    chain.check_capitalization();
}

/// The accounts are nothing special for the sysvars or the epoch rewards: the sysvar of the schedule is the one that was checked.
#[test]
fn schedule_is_the_one_on_the_chain() {
    let chain = Chain::new(&Start::default());
    let schedule: EpochSchedule = bincode::deserialize(chain.account(&sysvar::epoch_schedule::id()).data()).unwrap();
    assert_eq!(schedule.leader_schedule_slot_offset, schedule.slots_per_epoch);
}
