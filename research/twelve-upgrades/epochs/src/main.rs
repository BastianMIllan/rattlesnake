// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What happens around the change of an epoch, for the comparison of two engines. Built once with each of them; what it prints has to be the same.
//!
//! * `env`, SIMD-0688: programs are deployed and replaced in the last slots before a feature that changes what programs may do
//! * `move`, SIMD-0690: a program of the chain is replaced by a buffer
//! * `run`, SIMD-0268, 0582 and 0683 on a chain with and without the older SIMD-0449. This one has no change of an epoch
use {
    solana_account::{Account, AccountSharedData, ReadableAccount},
    solana_genesis_config::GenesisConfig,
    solana_hash::Hash,
    solana_instruction::{AccountMeta, Instruction},
    solana_keypair::Keypair,
    solana_leader_schedule::SlotLeader,
    solana_message::Message,
    solana_pubkey::Pubkey,
    solana_runtime::{bank::Bank, bank_forks::BankForks, genesis_utils},
    solana_sha256_hasher::hashv,
    solana_signer::Signer,
    solana_svm::transaction_processor::ExecutionRecordingConfig,
    solana_transaction::Transaction,
    std::{str::FromStr, sync::{Arc, RwLock}},
};
const SOL: u64 = 1_000_000_000;
const EPOCH: u64 = 32;
fn pair(name: &str) -> Keypair { Keypair::new_from_array(hashv(&[b"epochs", name.as_bytes()]).to_bytes()) }
fn key(name: &str) -> Pubkey { pair(name).pubkey() }
fn id(s: &str) -> Pubkey { Pubkey::from_str(s).unwrap() }
const TWELVE: [&str; 12] = include!("twelve.in");
const LOADER: &str = "BPFLoaderUpgradeab1e11111111111111111111111";
fn leader() -> SlotLeader { SlotLeader { id: key("validator"), vote_address: key("vote") } }
fn data_of(program: &Pubkey) -> Pubkey { Pubkey::find_program_address(&[program.as_ref()], &id(LOADER)).0 }
fn account(data: Vec<u8>, owner: &Pubkey) -> AccountSharedData { AccountSharedData::from(Account { lamports: 100 * SOL, data, owner: *owner, executable: false, rent_epoch: u64::MAX }) }
fn buffer(authority: Option<&Pubkey>, elf: &[u8]) -> AccountSharedData {
    let mut d = vec![1, 0, 0, 0];
    match authority { Some(a) => { d.push(1); d.extend(a.as_ref()) } None => d.extend([0; 33]) }
    d.extend(elf); account(d, &id(LOADER))
}
struct Chain { forks: Arc<RwLock<BankForks>>, bank: Arc<Bank>, n: u64 }
impl Chain {
    /// all features of this engine but `without`; `on` are active from the start
    fn start(without: &[Pubkey], on: &[Pubkey], accounts: Vec<(Pubkey, AccountSharedData)>) -> Self {
        let l = leader();
        let mut genesis = genesis_utils::create_genesis_config_with_leader_ex_no_features(SOL, &key("mint"), &l.id, &l.vote_address, &key("stake"), Some([7; 48]), 1_000_000 * SOL, 1000 * SOL,
            solana_fee_calculator::FeeRateGovernor::new(5000, 0), GenesisConfig::default().rent, solana_cluster_type::ClusterType::Development, vec![]);
        genesis.creation_time = 1_790_000_000; genesis.ticks_per_slot = 2; genesis.poh_config.hashes_per_tick = None;
        genesis.epoch_schedule = solana_epoch_schedule::EpochSchedule::custom(EPOCH, EPOCH, false);
        genesis_utils::activate_all_features_tower(&mut genesis);
        for k in TWELVE.iter().map(|k| id(k)).chain(without.iter().copied()) { genesis.accounts.remove(&k); }
        for k in on { genesis_utils::activate_feature(&mut genesis, *k); }
        for (k, a) in accounts { genesis.accounts.insert(k, a.into()); }
        genesis.accounts.insert(key("payer"), Account::new(100_000 * SOL, 0, &solana_sdk_ids::system_program::id()));
        let mut bank = Bank::new_for_tests(&genesis);
        // the features of the made-up plans are not in the list of all features: without this the chain would never look for them
        let mut set = (*bank.feature_set).clone(); for k in without { set.deactivate(k) } bank.feature_set = Arc::new(set);
        let (bank, forks) = bank.wrap_with_bank_forks_for_tests();
        Self { forks, bank, n: 0 }
    }
    fn to(&mut self, slot: u64) {
        let mut hash = self.bank.last_blockhash();
        while !self.bank.is_complete() { hash = hashv(&[hash.as_ref(), b"tick"]); self.bank.register_tick_for_test(&hash); }
        self.bank.freeze();
        println!("  slot {} hash {}", self.bank.slot(), self.bank.hash());
        self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), leader(), slot);
    }
    /// This block is final: from here on the engine prepares for the features that wait for the next epoch
    fn root(&self) { self.bank.root_program_cache(&self.forks.read().unwrap()); }
    fn ask(&self, feature: &Pubkey) {
        let f = solana_feature_gate_interface::Feature { activated_at: None };
        self.bank.store_account(feature, &solana_feature_gate_interface::state::create_account(&f, SOL));
    }
    fn run(&mut self, what: &str, instructions: &[Instruction], signers: &[&Keypair]) {
        self.n += 1;
        let payer = pair("payer"); let mut all = vec![&payer]; all.extend(signers);
        let note = solana_system_interface::instruction::transfer(&payer.pubkey(), &key("sink"), SOL + self.n);           // makes every transaction a different one
        let mut list = vec![note]; list.extend_from_slice(instructions);
        let tx = Transaction::new(&all, Message::new(&list, Some(&payer.pubkey())), self.bank.last_blockhash());
        let batch = match self.bank.prepare_entry_batch([tx.into()]) { Ok(b) => b, Err(e) => return println!("    {what}: refused, {e:?}") };
        let set = ExecutionRecordingConfig { enable_cpi_recording: true, enable_log_recording: true, enable_return_data_recording: true, enable_transaction_balance_recording: false };
        let (mut r, _) = self.bank.load_execute_and_commit_transactions(&batch, set, &mut Default::default(), Some(10_000));
        match r.pop().unwrap() {
            Ok(c) => { println!("    {what}: {:?}, {} units, {} bytes loaded", c.status, c.executed_units, c.loaded_account_stats.loaded_accounts_data_size); for l in c.log_messages.unwrap_or_default().iter().skip(2) { println!("      {l}") } }
            Err(e) => println!("    {what}: not in the block, {e:?}"),
        }
    }
    fn look(&self, what: &str, k: &Pubkey) {
        match self.bank.get_account(k) { None => println!("    {what}: nothing there"), Some(a) => println!("    {what}: {} lamports, owner {}, executable {}, {} bytes {}", a.lamports(), a.owner(), a.executable(), a.data().len(), hashv(&[a.data()])) }
    }
}
fn deploy(c: &mut Chain, name: &str, elf: &[u8]) {
    let (payer, program, authority, loader) = (key("payer"), pair(name), pair("authority"), id(LOADER));
    let b = key(&format!("{name}-buffer")); c.bank.store_account(&b, &buffer(Some(&authority.pubkey()), elf));
    let create = solana_system_interface::instruction::create_account(&payer, &program.pubkey(), SOL, 36, &loader);
    let mut data = vec![2, 0, 0, 0]; data.extend((elf.len() as u64).to_le_bytes());
    let w = |k| AccountMeta::new(k, false); let r = |k| AccountMeta::new_readonly(k, false);
    let metas = vec![AccountMeta::new(payer, true), w(data_of(&program.pubkey())), w(program.pubkey()), w(b), r(solana_sdk_ids::sysvar::rent::id()), r(solana_sdk_ids::sysvar::clock::id()), r(solana_sdk_ids::system_program::id()), AccountMeta::new_readonly(authority.pubkey(), true)];
    c.run(&format!("deploy {name}"), &[create, Instruction { program_id: loader, accounts: metas, data }], &[&program, &authority]);
}
fn upgrade(c: &mut Chain, program: &str, name: &str, elf: &[u8]) {
    let (payer, program, authority, loader) = (key("payer"), key(program), pair("authority"), id(LOADER));
    let b = key(&format!("{name}-buffer")); c.bank.store_account(&b, &buffer(Some(&authority.pubkey()), elf));
    let w = |k| AccountMeta::new(k, false); let r = |k| AccountMeta::new_readonly(k, false);
    let metas = vec![w(data_of(&program)), w(program), w(b), w(payer), r(solana_sdk_ids::sysvar::rent::id()), r(solana_sdk_ids::sysvar::clock::id()), AccountMeta::new_readonly(authority.pubkey(), true)];
    c.run(&format!("upgrade to {name}"), &[Instruction { program_id: loader, accounts: metas, data: vec![3, 0, 0, 0] }], &[&authority]);
}
fn invoke(c: &mut Chain, what: &str, program: &Pubkey) { c.run(&format!("call {what}"), &[Instruction { program_id: *program, accounts: vec![], data: if *program == solana_sdk_ids::compute_budget::id() { vec![2, 64, 13, 3, 0] } else { vec![0; 200] } }], &[]); }
/// how the feature that is tested gets active
#[derive(Clone, Copy, PartialEq)]
enum When { Never, Always, Together }
fn when(w: When) -> &'static str { match w { When::Never => "off", When::Always => "on", When::Together => "on from the same epoch" } }

const ENV: &str = "5wHPF2JdpG8rW9JLJmahXRDWs3sf1xu1ckotLMWnWEQ1";
const MODEXP: &str = "AYZjUfsbjAnFmSAypngzFpYkHr6DbNU5WrJC6RXr6uDx";
const HASHES: &str = "D7AQ88Bo1vGMrnWubZUe66MGHPdfH6irbSSrcCDrxA8C";
fn environment() {
    let old: &[u8] = include_bytes!("../elf/noop_v0.so"); let new: &[u8] = include_bytes!("../elf/noop_v3.so"); let math: &[u8] = include_bytes!("../elf/modexp_v3.so");
    use agave_feature_set as f;
    let (stop, again, no_deploy) = (f::disable_sbpf_v0_execution::id(), f::reenable_sbpf_v0_execution::id(), f::disable_sbpf_v0_v1_v2_deployment::id());
    let pending = [("no old programs", stop, vec![stop, again, no_deploy]), ("a new system call", id(MODEXP), vec![stop, again, no_deploy]), ("no deployment of old programs", no_deploy, vec![stop, again, no_deploy]), ("old programs again", again, vec![again, no_deploy]), ("nothing about programs", f::double_disinflation_rate::id(), vec![stop, again, no_deploy, f::double_disinflation_rate::id()])];
    for w in [When::Never, When::Always, When::Together] { for (what, feature, without) in &pending { for rooted in [true, false] { for gap in [false, true] {
        println!("env: SIMD-0688 {}, {what} from the next epoch on, prepared {rooted}, last slots empty {gap}", when(w));
        let on = if w == When::Always { vec![id(ENV)] } else { vec![] };
        let mut c = Chain::start(without, &on, vec![]);
        c.to(1); for (n, e) in [("first-old", old), ("first-new", new), ("first-math", math), ("kept-old", old), ("kept-new", new)] { deploy(&mut c, n, e) }
        c.to(2); for n in ["first-old", "first-new", "first-math", "kept-old"] { invoke(&mut c, n, &key(n)) }
        c.to(12); c.ask(feature); if w == When::Together { c.ask(&id(ENV)) }
        c.to(17); if rooted { c.root() }
        c.to(24); for n in ["first-old", "first-new", "kept-old"] { invoke(&mut c, n, &key(n)) }
        let slots: &[u64] = if gap { &[29] } else { &[30, 31] };
        for s in slots { c.to(*s);
            for (n, e) in [("old", old), ("new", new), ("math", math)] { deploy(&mut c, &format!("{n}-{s}"), e) }
            if *s == slots[0] { upgrade(&mut c, "first-old", &format!("new-in-{s}"), new); upgrade(&mut c, "first-new", &format!("math-in-{s}"), math); } else { upgrade(&mut c, "kept-new", &format!("old-in-{s}"), old) }
            for n in ["first-old", "first-new", "first-math", "kept-old", "kept-new"] { invoke(&mut c, n, &key(n)) } }
        for s in [32, 33, 40] { c.to(s);
            for n in ["first-old", "first-new", "first-math", "kept-old", "kept-new"] { invoke(&mut c, n, &key(n)) }
            for at in slots { for n in ["old", "new", "math"] { let n = format!("{n}-{at}"); invoke(&mut c, &n, &key(&n)) } }
            if s < 40 { deploy(&mut c, &format!("old-{s}"), old); deploy(&mut c, &format!("math-{s}"), math) } }
        c.to(41); for n in ["old-32", "math-32", "old-33", "math-33"] { invoke(&mut c, n, &key(n)) }
        c.to(64); for n in ["first-old", "first-new", "kept-old", "kept-new", "math-32"] { invoke(&mut c, n, &key(n)) }
        c.to(65);
    } } } }
}
fn moves() {
    let good: &[u8] = include_bytes!("../elf/noop_v0.so"); let v3: &[u8] = include_bytes!("../elf/noop_v3.so");
    let with = |tail: &[u8]| [good, tail].concat();
    let mut wrong = good.to_vec(); let mid = wrong.len() / 2; wrong[mid] ^= 1;
    let elfs: Vec<(&str, Vec<u8>)> = vec![("the right program", good.to_vec()), ("zeros behind it", with(&[0; 999])), ("one zero behind it", with(&[0])), ("a byte behind it", with(&[1])), ("zeros and a byte behind it", with(&[0, 0, 7])), ("one bit wrong", wrong), ("another program", v3.to_vec()),
        ("the last byte missing", good[..good.len() - 1].to_vec()), ("only zeros", vec![0; 500]), ("no bytes", vec![]), ("noise", (0..3000u32).map(|i| (i * i >> 3) as u8).collect())];
    let all: Vec<_> = solana_builtins::BUILTINS.iter().map(|b| (b.name, b.program_id, b.core_bpf_migration_config.as_ref())).chain(solana_builtins::STATELESS_BUILTINS.iter().map(|b| (b.name, b.program_id, b.core_bpf_migration_config.as_ref()))).filter_map(|(n, p, c)| Some((n, p, c?))).collect();
    println!("{} programs with a plan to move: {:?}", all.len(), all.iter().map(|x| x.0).collect::<Vec<_>>());
    use agave_feature_set::replace_ata_with_p_ata as ata;
    let (ata_feature, ata_program, ata_buffer) = (id("7rRBtF8bufLcKdLQ4ZvGhtkSpxMXGs9EHSMavkkXAAqF"), ata::SPL_ASSOCIATED_TOKEN_ACCOUNT_PROGRAM_ID, ata::PROGRAM_BUFFER);
    let wanted = |n: &str| ["compute_budget", "feature_gate", "slashing", "bpf_loader_deprecated", "zk_token"].iter().any(|x| n.contains(x));
    for w in [When::Never, When::Always, When::Together] { for (what, elf) in &elfs { for who in ["right", "other", "none"] {
        if who != "right" && !["the right program", "one bit wrong"].contains(what) { continue }
        for (name, program, feature, buf, authority) in all.iter().filter(|x| wanted(x.0)).map(|(n, p, c)| (*n, *p, c.feature_id, c.source_buffer_address, c.upgrade_authority_address)).chain([("associated token account", ata_program, ata_feature, ata_buffer, None)]) {
            println!("move: SIMD-0690 {}, {name} to {what}, authority {who}", when(w));
            let right = authority.unwrap_or(key("authority")); let other = key("somebody");
            let put = buffer(match who { "right" => Some(&right), "other" => Some(&other), _ => None }, elf);
            let mut accounts = vec![(buf, put)];
            if program == ata_program { let mut p = Account::from(account(good.to_vec(), &solana_sdk_ids::bpf_loader::id())); p.executable = true; accounts.push((program, p.into())) }
            let on = if w == When::Always { vec![id(HASHES)] } else { vec![] };
            let mut c = Chain::start(&[feature, agave_feature_set::disable_sbpf_v0_execution::id()], &on, accounts);
            c.to(20); c.ask(&feature); if w == When::Together { c.ask(&id(HASHES)) }
            c.to(31); invoke(&mut c, name, &program);
            for s in [32, 33, 64] { c.to(s); invoke(&mut c, name, &program); for (n, k) in [("program", program), ("its data", data_of(&program)), ("buffer", buf), ("feature", feature)] { c.look(n, &k) } }
            c.to(65);
        } } } }
}
/// What programs that call programs do with SIMD-0268, 0582 and 0683, also on a chain where the older SIMD-0449 is not active, and when the 65th instruction calls something that is no program
fn calls() {
    let nest: [&[u8]; 2] = [include_bytes!("../elf/nest_v0.so"), include_bytes!("../elf/nest_v3.so")]; let show: &[u8] = include_bytes!("../elf/show_v3.so");
    let level = |times: u8, which: u8, flags: u8| [times, which, flags, 0];
    let (deep, early, regs) = (id("5mT3JqdhEGvkwQWJo7ZhdDyBybq4tQ4paVuy88EQbXUG"), id("4nQLW3YLbGYpB4q5FHsG7q7HWin2JBJWkPcFdny8woc6"), id("3CUTmmop2yyFh4EEib8VPtefzjxmaytx1ZBgG8cNHyYw"));
    let pointers = agave_feature_set::direct_account_pointers_in_program_input::id();
    for old in [true, false] { for (what, on) in [("off", vec![]), ("0268", vec![deep]), ("0582", vec![early]), ("0683", vec![regs]), ("all three", vec![deep, early, regs])] { for (v, nest) in nest.iter().enumerate() {
        println!("run: SIMD-0449 {}, {what}, nest {v}", if old { "on" } else { "off" });
        let mut list = vec![(key("nobody"), account(vec![], &solana_sdk_ids::system_program::id())), (key("some data"), account(vec![1; 50], &key("nest"))), (key("no code"), account(vec![9; 50], &id(LOADER)))];
        for (n, e) in [("nest", *nest), ("show", show)] {
            let d = data_of(&key(n)); let mut p = Account::from(account([&[2u8, 0, 0, 0], d.as_ref()].concat(), &id(LOADER))); p.executable = true; list.push((key(n), p.into()));
            let mut body = vec![3, 0, 0, 0]; body.extend(0u64.to_le_bytes()); body.push(1); body.extend(key("authority").as_ref()); body.extend(e); list.push((d, account(body, &id(LOADER))));
        }
        let mut c = Chain::start(if old { &[] } else { std::slice::from_ref(&pointers) }, &on, list); c.to(1);
        let metas: Vec<AccountMeta> = ["nest", "show", "nobody", "some data", "no code", "not there"].iter().map(|n| AccountMeta::new_readonly(key(n), false)).collect();
        let call = |levels: &[[u8; 4]]| Instruction { program_id: key("nest"), accounts: metas.clone(), data: levels.concat() };
        for n in [0usize, 1, 9] { c.run(&format!("show, {n} accounts"), &[Instruction { program_id: key("show"), accounts: metas.iter().cycle().take(n).cloned().collect(), data: vec![5; n * 3] }], &[]) }
        c.run("show from inside", &[call(&[level(1, 1, 1)])], &[]);
        for depth in 3..=10usize { c.run(&format!("depth {depth}"), &[call(&vec![level(1, 0, 1); depth])], &[]) }
        // the transfer in front and two calls from outside are 3, so 61 from inside fill the 64
        for (name, which) in [("a program", 1u8), ("an empty account", 2), ("data", 3), ("a program without code", 4), ("nothing", 5)] { for inside in [60u8, 61, 62] {
            c.run(&format!("{inside} from inside, then {name}"), &[call(&[level(inside, 0, 1)]), call(&[level(1, which, 1)])], &[]);
            c.run(&format!("{inside} from inside, then {name} at the end of a chain"), &[call(&[level(inside, 0, 1)]), call(&[level(1, 0, 1), level(1, 0, 1), level(1, 0, 1), level(1, which, 1)])], &[]);
        } }
        c.to(2);
    } } }
}
fn main() { match std::env::args().nth(1).as_deref() { Some("env") => environment(), Some("move") => moves(), Some("run") => calls(), _ => panic!("env, move or run") } }
