//! SIMD-0706 through whole transactions on a bank: deployments, upgrades, extensions, and what the calls cost.

use {
    simd0706::*,
    solana_account::{AccountSharedData, ReadableAccount},
    solana_compute_budget_interface::ComputeBudgetInstruction,
    solana_feature_gate_interface::{self as gate, Feature},
    solana_genesis_config::create_genesis_config,
    solana_instruction::{AccountMeta, Instruction},
    solana_instruction_error::InstructionError,
    solana_keypair::Keypair,
    solana_leader_schedule::SlotLeader,
    solana_loader_v3_interface::{instruction as loader, state::UpgradeableLoaderState},
    solana_message::Message,
    solana_program_binaries::bpf_loader_program_account,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::{
        bank::{Bank, test_utils::goto_end_of_slot},
        bank_forks::BankForks,
        genesis_utils::{activate_all_features_tower, activate_feature, deactivate_features},
        loader_utils::{create_buffer_with_elf, create_program_with_elf},
    },
    solana_sdk_ids::{bpf_loader_deprecated, bpf_loader_upgradeable},
    solana_signer::Signer,
    solana_svm::transaction_commit_result::CommittedTransaction,
    solana_transaction::Transaction,
    solana_transaction_error::TransactionError,
    std::sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

const NOOP_V0: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/elf/noop_aligned.so"));
const MEMO_1: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/elf/spl_memo-1.0.0.so"));

struct World {
    bank: Arc<Bank>,
    forks: Arc<RwLock<BankForks>>,
    payer: Keypair,
}

impl World {
    /// Every feature that this version knows except Alpenglow and `without`; SIMD-0706 only if `on`.
    fn new(on: bool, without: &[Pubkey]) -> Self {
        let (mut genesis_config, mint_keypair) = create_genesis_config(1_000_000_000_000_000);
        activate_all_features_tower(&mut genesis_config);
        let mut off = without.to_vec();
        off.push(FEATURE);
        deactivate_features(&mut genesis_config, &off);
        if on {
            activate_feature(&mut genesis_config, FEATURE);
        }
        let (bank, forks) = Bank::new_with_bank_forks_for_tests(&genesis_config);
        let mut world = Self { bank, forks, payer: mint_keypair };
        world.next();
        assert_eq!(world.bank.feature_set.is_active(&FEATURE), on);
        world
    }
    fn go(&mut self, slot: u64) {
        goto_end_of_slot(self.bank.clone());
        self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), SlotLeader::default(), slot);
    }
    fn next(&mut self) {
        self.go(self.bank.slot() + 1);
    }
    fn send(&self, instructions: &[Instruction], signers: &[&Keypair]) -> CommittedTransaction {
        let mut all = vec![&self.payer];
        all.extend(signers);
        let message = Message::new(instructions, Some(&self.payer.pubkey()));
        self.bank.process_transaction_with_metadata(Transaction::new(&all, message, self.bank.last_blockhash())).unwrap()
    }
    fn existing(&self, elf: &[u8], authority: &Keypair) -> Pubkey {
        create_program_with_elf(&self.bank, &bpf_loader_upgradeable::id(), &authority.pubkey(), elf)
    }
    fn buffer(&self, elf: &[u8], authority: &Keypair) -> Pubkey {
        create_buffer_with_elf(&self.bank, &authority.pubkey(), elf)
    }
    fn rent(&self, len: usize) -> u64 {
        self.bank.get_minimum_balance_for_rent_exemption(len)
    }
    fn deployment(&self, program: &Keypair, elf: &[u8], authority: &Keypair) -> (Pubkey, Vec<Instruction>) {
        let buffer = self.buffer(elf, authority);
        let rent = self.rent(UpgradeableLoaderState::size_of_program());
        (buffer, deploy(&self.payer.pubkey(), &program.pubkey(), &buffer, &authority.pubkey(), rent, elf.len()))
    }
    fn account(&self, address: &Pubkey) -> Option<AccountSharedData> {
        self.bank.get_account(address)
    }
    /// `asked`: what `calls_if_asked` looks at. A number behind it makes every call another transaction.
    fn call(&self, program: &Pubkey, asked: u8) -> CommittedTransaction {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let mut data = vec![asked];
        data.extend(NUMBER.fetch_add(1, Relaxed).to_le_bytes());
        self.send(&[Instruction { program_id: *program, accounts: vec![], data }], &[])
    }
}

fn refused(at: u8) -> Result<(), TransactionError> {
    Err(TransactionError::InstructionError(at, InstructionError::InvalidAccountData))
}
fn logs(t: &CommittedTransaction) -> &[String] {
    t.log_messages.as_deref().unwrap()
}
fn has(t: &CommittedTransaction, line: &str) -> bool {
    logs(t).iter().any(|l| l == line)
}
fn verifier_says(syscall: u32) -> String {
    format!("Verifier error: Invalid syscall code {syscall}")
}

#[test]
fn the_number_in_the_text_is_the_name_in_the_text() {
    assert_eq!(hash("sol_alloc_free_"), ALLOC_FREE);
    assert_eq!(FEATURE.to_string(), "Ft1oWKGJUqiM7eXqqp5R2NEyqizjvxb5MwqdENpDe1gN");
    assert!(agave_feature_set::FEATURE_NAMES.contains_key(&FEATURE));
    // known to the feature set, and inactive until the chain turns it on
    assert!(agave_feature_set::FeatureSet::default().inactive().contains(&FEATURE));
    assert!(!agave_feature_set::FeatureSet::default().is_active(&FEATURE));
    assert!(!agave_feature_set::FeatureSet::default().runtime_features().reject_unknown_syscalls_and_alloc_free);
    let mut set = agave_feature_set::FeatureSet::default();
    set.activate(&FEATURE, 7);
    assert!(set.runtime_features().reject_unknown_syscalls_and_alloc_free);
}

#[test]
fn deployment() {
    for TestFile { name, elf, number, units, alloc_calls: [calls, _] } in files() {
        for on in [false, true] {
            let mut world = World::new(on, &[]);
            let (program, authority) = (Keypair::new(), Keypair::new());
            let (buffer, instructions) = world.deployment(&program, &elf, &authority);
            let before = world.account(&buffer);
            let t = world.send(&instructions, &[&program, &authority]);
            let what = format!("{name}, feature {on}: {:?} {:#?}", t.status, t.log_messages);
            match number.filter(|_| on) {
                Some(number) => {
                    assert_eq!(t.status, refused(1), "{what}");
                    assert!(has(&t, &verifier_says(number)), "{what}");
                    assert!(has(&t, "Program BPFLoaderUpgradeab1e11111111111111111111111 failed: invalid account data for instruction"), "{what}");
                    // nothing is left of it, and the buffer can still be used or closed
                    assert_eq!(world.account(&program.pubkey()), None);
                    assert_eq!(world.account(&program_data(&program.pubkey())), None);
                    assert_eq!(world.account(&buffer), before);
                    world.next();
                    let close = loader::close(&buffer, &world.payer.pubkey(), &authority.pubkey());
                    assert_eq!(world.send(&[close], &[&authority]).status, Ok(()));
                }
                None => {
                    assert_eq!(t.status, Ok(()), "{what}");
                    assert!(!logs(&t).iter().any(|l| l.contains("Invalid syscall")), "{what}");
                    let data = world.account(&program_data(&program.pubkey())).unwrap();
                    assert_eq!(&data.data()[UpgradeableLoaderState::size_of_programdata_metadata()..], elf);
                    world.next();
                    let t = world.call(&program.pubkey(), 0);
                    assert_eq!((t.status, t.executed_units), (Ok(()), units + if on { calls * BASE_COST } else { 0 }), "{what}");
                }
            }
        }
    }
}

#[test]
fn upgrades() {
    for TestFile { name, elf, number, units, .. } in files() {
        for on in [false, true] {
            let mut world = World::new(on, &[]);
            let authority = Keypair::new();
            // the old one gives the new one room
            let mut old = harmless(2);
            let first = world.existing(&{ old.resize(elf.len().max(old.len()), 0); old }, &authority);
            world.next();
            assert_eq!(world.call(&first, 0).executed_units, HARMLESS_UNITS);
            let buffer = world.buffer(&elf, &authority);
            let before = [world.account(&first), world.account(&program_data(&first)), world.account(&buffer)];
            let t = world.send(&[upgrade(&first, &buffer, &authority.pubkey(), &world.payer.pubkey())], &[&authority]);
            let what = format!("{name}, feature {on}: {:?} {:#?}", t.status, t.log_messages);
            let bad = number.filter(|_| on);
            match bad {
                Some(number) => {
                    assert_eq!(t.status, refused(0), "{what}");
                    assert!(has(&t, &verifier_says(number)), "{what}");
                    assert_eq!([world.account(&first), world.account(&program_data(&first)), world.account(&buffer)], before);
                    // the old program goes on, in this slot and later
                    let t = world.call(&first, 0);
                    assert_eq!((t.status, t.executed_units), (Ok(()), HARMLESS_UNITS));
                }
                None => {
                    assert_eq!(t.status, Ok(()), "{what}");
                    assert!(has(&t, &format!("Upgraded program {first}")), "{what}");
                }
            }
            world.next();
            let t = world.call(&first, 0);
            assert_eq!(t.status, Ok(()), "{what}");
            assert_eq!(t.executed_units, if bad.is_some() { HARMLESS_UNITS } else { units }, "{what}");
        }
    }
}

/// The engine keeps what it has loaded and checked once. A file that runs already, byte for byte the same, must not get past the check that way.
#[test]
fn the_same_file_runs_already() {
    for TestFile { name, elf, number, units, alloc_calls: [calls, _] } in files() {
        let mut world = World::new(true, &[]);
        let authority = Keypair::new();
        let old = world.existing(&elf, &authority);
        world.next();
        let price = units + calls * BASE_COST;
        for _ in 0..3 {
            let t = world.call(&old, 0);
            assert_eq!((t.status, t.executed_units), (Ok(()), price), "{name}");
            let program = Keypair::new();
            let (_, instructions) = world.deployment(&program, &elf, &authority);
            let t = world.send(&instructions, &[&program, &authority]);
            assert_eq!(t.status, if number.is_some() { refused(1) } else { Ok(()) }, "{name}: {:#?}", t.log_messages);
            // onto itself
            let buffer = world.buffer(&elf, &authority);
            let t = world.send(&[upgrade(&old, &buffer, &authority.pubkey(), &world.payer.pubkey())], &[&authority]);
            assert_eq!(t.status, if number.is_some() { refused(0) } else { Ok(()) }, "{name}: {:#?}", t.log_messages);
            world.next();
        }
    }
}

/// The loader checks a program again when its account grows. The proposal doesn't name this instruction; every other invalid program is refused there.
#[test]
fn extension() {
    for TestFile { name, elf, number, units, alloc_calls: [calls, _] } in files() {
        for on in [false, true] {
            // SIMD-0685 removes the instruction. As long as it's there, it has to agree with the others
            let mut world = World::new(on, &[agave_feature_set::loader_v3_remove_extend_program::id()]);
            let authority = Keypair::new();
            let program = world.existing(&elf, &authority);
            world.next();
            let before = world.account(&program_data(&program)).unwrap();
            let more = loader::extend_program(&program, Some(&world.payer.pubkey()), 10_240);
            let t = world.send(&[more], &[]);
            let what = format!("{name}, feature {on}: {:?} {:#?}", t.status, t.log_messages);
            let after = world.account(&program_data(&program)).unwrap();
            match number.filter(|_| on) {
                Some(number) => {
                    assert_eq!(t.status, refused(0), "{what}");
                    assert!(has(&t, &verifier_says(number)), "{what}");
                    assert_eq!(after, before);
                }
                None => {
                    assert_eq!(t.status, Ok(()), "{what}");
                    assert_eq!(after.data().len(), before.data().len() + 10_240);
                }
            }
            // it runs on in any case
            world.next();
            let t = world.call(&program, 0);
            assert_eq!((t.status, t.executed_units), (Ok(()), units + if on { calls * BASE_COST } else { 0 }), "{what}");
        }
    }
}

/// Upgrades that a program asks for. (The loader's other instructions that check a program can't be called by programs.)
#[test]
fn upgrade_through_another_program() {
    for TestFile { name, elf, number, units, .. } in files() {
        for on in [false, true] {
            let mut world = World::new(on, &[]);
            let authority = Keypair::new();
            let proxy = world.existing(&passes_on(), &authority);
            let old = world.existing(&{ let mut o = harmless(3); o.resize(elf.len().max(o.len()), 0); o }, &authority);
            world.next();
            let buffer = world.buffer(&elf, &authority);
            let before = [world.account(&old), world.account(&program_data(&old)), world.account(&buffer)];
            let t = world.send(&[through(&proxy, upgrade(&old, &buffer, &authority.pubkey(), &world.payer.pubkey()))], &[&authority]);
            let what = format!("{name}, feature {on}: {:?} {:#?}", t.status, t.log_messages);
            assert!(has(&t, "Program BPFLoaderUpgradeab1e11111111111111111111111 invoke [2]"), "{what}");
            match number.filter(|_| on) {
                Some(number) => {
                    assert_eq!(t.status, refused(0), "{what}");
                    assert!(has(&t, &verifier_says(number)), "{what}");
                    assert_eq!([world.account(&old), world.account(&program_data(&old)), world.account(&buffer)], before);
                }
                None => {
                    assert_eq!(t.status, Ok(()), "{what}");
                    let data = world.account(&program_data(&old)).unwrap();
                    assert_eq!(&data.data()[UpgradeableLoaderState::size_of_programdata_metadata()..][..elf.len()], elf);
                }
            }
            world.next();
            let t = world.call(&old, 0);
            assert_eq!((t.status, t.executed_units), (Ok(()), if on && number.is_some() { HARMLESS_UNITS } else { units }), "{what}");
        }
    }
}

/// "Any preexisting programs that invoke the `sol_alloc_free_` syscall now have to pay an additional `syscall_base_cost` CUs for each invocation"
#[test]
fn price_of_the_calls() {
    let authority = Keypair::new();
    let units = |on: bool| {
        let mut world = World::new(on, &[]);
        // allocations, allocations that don't fit (they return 0), and frees (they do nothing)
        let programs: Vec<(u64, Pubkey)> = [(0, 8, 0), (1, 8, 0), (2, 8, 0), (100, 8, 0), (3, 1 << 30, 0), (5, 8, 0x3000)]
            .iter()
            .map(|&(times, size, free)| (times as u64, world.existing(&allocates(times, size, free), &authority)))
            .collect();
        let proxy = world.existing(&passes_on(), &authority);
        world.next();
        programs
            .iter()
            .map(|(times, program)| {
                let direct = world.call(program, 0);
                assert_eq!(direct.status, Ok(()), "{:#?}", direct.log_messages);
                assert_eq!(direct.executed_units, allocates_units(*times) + if on { times * BASE_COST } else { 0 });
                assert!(logs(&direct)[1].starts_with(&format!("Program {program} consumed {} of ", direct.executed_units)), "{:#?}", direct.log_messages);
                let inner = world.send(&[through(&proxy, Instruction { program_id: *program, accounts: vec![], data: vec![] })], &[]);
                assert_eq!(inner.status, Ok(()), "{:#?}", inner.log_messages);
                (*times, direct.executed_units, inner.executed_units)
            })
            .collect::<Vec<_>>()
    };
    for ((times, direct, inner), (_, direct_on, inner_on)) in units(false).into_iter().zip(units(true)) {
        assert_eq!(direct_on - direct, times * BASE_COST);
        assert_eq!(inner_on - inner, times * BASE_COST);
    }
}

/// The proposal's own numbers: Memo v1 calls 4n+2 times for n accounts, and never without accounts.
#[test]
fn memo_program_of_the_proposal() {
    let units = |on: bool| {
        let mut world = World::new(on, &[]);
        let program = create_program_with_elf(&world.bank, &bpf_loader_deprecated::id(), &Pubkey::default(), MEMO_1);
        world.next();
        let signers: Vec<Keypair> = (0..9).map(|_| Keypair::new()).collect();
        (0..=signers.len())
            .map(|n| {
                let accounts = signers[..n].iter().map(|k| AccountMeta::new_readonly(k.pubkey(), true)).collect();
                let memo = Instruction { program_id: program, accounts, data: b"SIMD-0706".to_vec() };
                let t = world.send(&[memo], &signers[..n].iter().collect::<Vec<_>>());
                assert_eq!(t.status, Ok(()), "{n}: {:#?}", t.log_messages);
                t.executed_units
            })
            .collect::<Vec<_>>()
    };
    let more: Vec<u64> = units(true).iter().zip(units(false)).map(|(on, off)| on - off).collect();
    let expected: Vec<u64> = (0..10).map(|n| if n == 0 { 0 } else { (4 * n + 2) * BASE_COST }).collect();
    assert_eq!(more, expected);
    assert_eq!(more[1], 600);
}

/// Exactly enough units, and one too few.
#[test]
fn when_the_units_run_out() {
    for on in [false, true] {
        let mut world = World::new(on, &[]);
        let program = world.existing(&allocates(3, 8, 0), &Keypair::new());
        world.next();
        let with_limit = |limit: u64| {
            let i = Instruction { program_id: program, accounts: vec![], data: vec![] };
            world.send(&[ComputeBudgetInstruction::set_compute_unit_limit(limit as u32), i], &[])
        };
        let budget = 150;
        let needs = budget + allocates_units(3) + if on { 3 * BASE_COST } else { 0 };
        let t = with_limit(needs);
        assert_eq!((t.status.clone(), t.executed_units), (Ok(()), needs), "{on}: {:#?}", t.log_messages);
        let t = with_limit(needs - 1);
        assert_eq!(t.status, Err(TransactionError::InstructionError(1, InstructionError::ProgramFailedToComplete)), "{on}: {:#?}", t.log_messages);
        assert_eq!(t.executed_units, needs - 1);
        if on {
            // the first call can't be paid: 1 + 5 instructions with the call itself, and only 99 units are left
            let t = with_limit(budget + 5 + BASE_COST - 1);
            assert_eq!(t.status, Err(TransactionError::InstructionError(1, InstructionError::ComputationalBudgetExceeded)), "{:#?}", t.log_messages);
            assert_eq!(t.executed_units, budget + 5 + BASE_COST - 1);
        }
    }
}

/// A program that was there before keeps its unknown syscall: it runs, and fails where it calls it.
#[test]
fn unknown_syscall_in_an_old_program() {
    let run = |on: bool| {
        let mut world = World::new(on, &[]);
        let program = world.existing(&calls_if_asked(UNKNOWN), &Keypair::new());
        world.next();
        [0, 1].map(|asked| {
            let t = world.call(&program, asked);
            (t.status, t.executed_units, t.log_messages.unwrap().iter().map(|l| l.replace(&program.to_string(), "it")).collect::<Vec<_>>())
        })
    };
    let (off, on) = (run(false), run(true));
    assert_eq!(on, off);
    assert_eq!(on[0].0, Ok(()));
    assert!(on[1].0.is_err(), "{:#?}", on[1]);
}

/// Programs of older versions name their syscalls in the file. They are refused already, with another message, and that stays.
#[test]
fn older_versions() {
    let before = [agave_feature_set::disable_sbpf_v0_v1_v2_deployment::id()];
    let run = |on: bool, elf: &[u8]| {
        let mut world = World::new(on, &before);
        let (program, authority) = (Keypair::new(), Keypair::new());
        let (buffer, instructions) = world.deployment(&program, elf, &authority);
        let t = world.send(&instructions, &[&program, &authority]);
        world.next();
        let ran = t.status.is_ok().then(|| world.call(&program.pubkey(), 0).status);
        let names = [(buffer, "buffer"), (program.pubkey(), "program")];
        let log = t.log_messages.unwrap().iter().map(|l| names.iter().fold(l.clone(), |l, (k, n)| l.replace(&k.to_string(), n))).collect::<Vec<_>>();
        (t.status, t.executed_units, log, ran)
    };
    let noop = run(true, NOOP_V0);
    assert_eq!(noop, run(false, NOOP_V0));
    assert_eq!((&noop.0, &noop.3), (&Ok(()), &Some(Ok(()))), "{:#?}", noop.2);
    let memo = run(true, MEMO_1);
    assert_eq!(memo, run(false, MEMO_1));
    assert_eq!(memo.0, refused(1));
    assert!(memo.2.iter().any(|l| l.contains("Unresolved symbol (sol_alloc_free_)")), "{:#?}", memo.2);
}

/// The chain turns it on at the border of an epoch: what was allowed in the last slot is refused in the first one, and costs change there.
#[test]
fn activation_at_the_border_of_an_epoch() {
    for one_environment in [false, true] {
        let without = if one_environment { vec![] } else { vec![agave_feature_set::single_program_runtime_environment::id()] };
        let mut world = World::new(false, &without);
        let authority = Keypair::new();
        let old = world.existing(&allocates(2, 8, 0), &authority);
        let last = world.bank.epoch_schedule().get_last_slot_in_epoch(world.bank.epoch());
        let pending = gate::create_account(&Feature { activated_at: None }, world.rent(Feature::size_of()).max(1));
        world.bank.store_account(&FEATURE, &pending);
        let attempt = |world: &World| {
            let program = Keypair::new();
            let (_, instructions) = world.deployment(&program, &allocates(1, 8, 0), &authority);
            (program.pubkey(), world.send(&instructions, &[&program, &authority]))
        };
        world.next();
        let middle = world.bank.epoch_schedule().get_first_slot_in_epoch(world.bank.epoch()) + 16;
        world.go(middle.max(world.bank.slot() + 1));
        world.bank.root_program_cache(&world.forks.read().unwrap());
        world.go(last);
        assert!(!world.bank.feature_set.is_active(&FEATURE));
        // without SIMD-0688 the last slot of an epoch deploys against the syscalls of the next one
        assert_eq!(world.bank.get_transaction_processor().deployment_env_override().is_none(), one_environment);
        assert_eq!(world.call(&old, 0).executed_units, allocates_units(2));
        let (program, t) = attempt(&world);
        assert_eq!(t.status, Ok(()), "{:#?}", t.log_messages);
        world.next();
        assert!(world.bank.feature_set.is_active(&FEATURE));
        assert_eq!(world.bank.epoch_schedule().get_first_slot_in_epoch(world.bank.epoch()), world.bank.slot());
        // the one from the last slot is an old program now
        let t = world.call(&program, 0);
        assert_eq!((t.status, t.executed_units), (Ok(()), allocates_units(1) + BASE_COST));
        assert_eq!(world.call(&old, 0).executed_units, allocates_units(2) + 2 * BASE_COST);
        let (_, t) = attempt(&world);
        assert_eq!(t.status, refused(1), "{:#?}", t.log_messages);
        assert!(has(&t, &verifier_says(ALLOC_FREE)));
    }
}

/// Programs that the runtime itself replaces when a feature begins (here p-ATA) go through the same check. If the new file is refused, the old
/// program stays, as with every other file that is invalid.
#[test]
fn upgrade_by_the_runtime() {
    use agave_feature_set::replace_ata_with_p_ata::{self as p_ata, PROGRAM_BUFFER, SPL_ASSOCIATED_TOKEN_ACCOUNT_PROGRAM_ID as ATA};
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Begins {
        Never,
        Before,
        /// at the same border as p-ATA
        Together,
    }
    for TestFile { name, elf, number, .. } in files() {
        for begins in [Begins::Never, Begins::Before, Begins::Together] {
            // any file may stand in for p-ATA here, so its hash can't be asked for
            let mut world = World::new(begins == Begins::Before, &[p_ata::id(), agave_feature_set::core_bpf_hash_validation::id()]);
            let old = bpf_loader_program_account(&ATA, NOOP_V0, &Rent::default()).1;
            world.bank.store_account(&ATA, &old.into());
            let buffer = world.account(&world.buffer(&elf, &Keypair::new())).unwrap();
            world.bank.store_account(&PROGRAM_BUFFER, &buffer);
            let pending = gate::create_account(&Feature { activated_at: None }, world.rent(Feature::size_of()).max(1));
            world.bank.store_account(&p_ata::id(), &pending);
            if begins == Begins::Together {
                world.bank.store_account(&FEATURE, &pending);
            }
            let first = world.bank.epoch_schedule().get_last_slot_in_epoch(world.bank.epoch()) + 1;
            world.next();
            let before = world.account(&ATA).unwrap();
            world.go(first);
            assert!(world.bank.feature_set.is_active(&p_ata::id()));
            assert_eq!(world.bank.feature_set.is_active(&FEATURE), begins != Begins::Never);
            let after = world.account(&ATA).unwrap();
            if number.is_some() && begins != Begins::Never {
                assert_eq!(after, before, "{name} {begins:?}");
                assert_eq!(world.account(&PROGRAM_BUFFER), Some(buffer), "{name} {begins:?}");
                assert_eq!(world.account(&program_data(&ATA)), None);
            } else {
                assert_eq!(after.owner(), &bpf_loader_upgradeable::id(), "{name} {begins:?}");
                assert_eq!(world.account(&PROGRAM_BUFFER), None);
                let data = world.account(&program_data(&ATA)).unwrap();
                assert_eq!(&data.data()[UpgradeableLoaderState::size_of_programdata_metadata()..], elf);
            }
            world.next();
            assert_eq!(world.call(&ATA, 0).status, Ok(()), "{name} {begins:?}");
        }
    }
}
