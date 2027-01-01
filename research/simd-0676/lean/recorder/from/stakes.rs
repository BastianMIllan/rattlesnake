// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Whole chains for SIMD-0676 (On-Chain Epoch Stakes), for the comparison of two engines. Built once with each of them; what it prints has to be the same.
//! Written from the text, before anybody saw the code of one of the two: for each account it also works out itself what the text asks for (`want`) and says whether the engine has it.
use {
    solana_account::{Account, AccountSharedData, ReadableAccount, WritableAccount},
    solana_hash::Hash, solana_instruction::{AccountMeta, Instruction}, solana_keypair::Keypair, solana_leader_schedule::SlotLeader, solana_message::Message, solana_pubkey::Pubkey,
    solana_runtime::{bank::Bank, bank_forks::BankForks, genesis_utils::{self, ValidatorVoteKeypairs}, runtime_config::RuntimeConfig, snapshot_bank_utils},
    solana_sha256_hasher::hashv, solana_signer::Signer, solana_svm::transaction_processor::ExecutionRecordingConfig, solana_transaction::Transaction,
    solana_vote_interface::state::{VoteStateV4, VoteStateVersions},
    std::{collections::HashMap, panic::{catch_unwind, AssertUnwindSafe}, str::FromStr, sync::{Arc, RwLock}},
};
const SOL: u64 = 1_000_000_000;
const KEY: &str = include_str!("key.in");
const OWNER: &str = "EpochStakes11111111111111111111111111111111";
fn id(s: &str) -> Pubkey { Pubkey::from_str(s.trim()).unwrap() }
fn pair(name: &str) -> Keypair { Keypair::new_from_array(hashv(&[b"stakes", name.as_bytes()]).to_bytes()) }
fn key(name: &str) -> Pubkey { pair(name).pubkey() }
fn pda(epoch: u64) -> Pubkey { Pubkey::find_program_address(&[b"epoch_stakes", &epoch.to_le_bytes()], &id(OWNER)).0 }
fn short(b: &[u8]) -> String { b.iter().take(6).map(|x| format!("{x:02x}")).collect() }

/// A validator: its own name, whose identity and whose BLS key it uses, its stake in lamports, and what its vote account says.
#[derive(Clone)]
struct Val { name: String, node: String, bls: String, stake: u64, state: fn(&mut VoteStateV4), poor: bool }
fn val(name: &str, stake: u64) -> Val { Val { name: name.into(), node: name.into(), bls: name.into(), stake, state: |_| (), poor: false } }
/// one of each kind
fn mixed() -> Vec<Val> {
    let v = |n: &str, s: u64| val(n, s * SOL);
    vec![
        v("a", 5000), v("b", 7000), v("c", 7000), Val { state: |s| { s.inflation_rewards_commission_bps = 65_535; s.block_revenue_commission_bps = 10_001 }, ..v("big commission", 3000) },
        Val { state: |s| { s.epoch_credits = vec![(0, 11, 0)]; s.pending_delegator_rewards = 12_345 }, ..v("one credit", 900) },
        Val { state: |s| { s.epoch_credits = (0..70).map(|e| (e, 1000 * e + 77, 1000 * e)).collect() }, ..v("old credits", 901) },
        Val { state: |s| { s.epoch_credits = vec![(3, u64::MAX, 5), (1_000_000, 9, 40)] }, ..v("odd credits", 902) },
        Val { state: |s| { s.inflation_rewards_collector = Pubkey::new_from_array([1; 32]); s.block_revenue_collector = Pubkey::new_from_array([2; 32]) }, ..v("collectors", 903) },
        Val { node: "shared".into(), ..v("same identity 1", 4000) }, Val { node: "shared".into(), ..v("same identity 2", 4001) },
        Val { bls: "shared".into(), ..v("same bls 1", 4100) }, Val { bls: "shared".into(), ..v("same bls 2", 4101) },
        Val { state: |s| s.bls_pubkey_compressed = None, ..v("no bls", 6000) }, Val { state: |s| s.bls_pubkey_compressed = Some([0xff; 48]), ..v("bad bls", 6001) },
        Val { state: |s| { let mut k = [0u8; 48]; k[0] = 0xc0; s.bls_pubkey_compressed = Some(k) }, ..v("bls of nothing", 6002) },
        Val { poor: true, ..v("poor", 8000) }, v("tiny", 1), val("no stake", 0),
    ]
}
#[derive(Clone)]
struct Setup { vals: Vec<Val>, epoch: u64, offset: u64, warmup: bool, on: bool, alpenglow: bool, free_rent: bool, start: Vec<(Pubkey, u64)> }
fn setup(vals: Vec<Val>) -> Setup { Setup { vals, epoch: 32, offset: 32, warmup: false, on: true, alpenglow: true, free_rent: false, start: vec![] } }
fn vote_of(a: &impl ReadableAccount, k: &Pubkey) -> Option<VoteStateV4> { VoteStateV4::deserialize(a.data(), k).ok() }
fn genesis(s: &Setup) -> solana_genesis_config::GenesisConfig {
    let pairs: Vec<ValidatorVoteKeypairs> = s.vals.iter().map(|v| {
        let mut p = ValidatorVoteKeypairs::new(pair(&format!("node {}", v.node)), pair(&format!("vote {}", v.name)), pair(&format!("stake {}", v.name)));
        if v.bls != v.name { p.bls_keypair = ValidatorVoteKeypairs::new(pair("x"), pair(&format!("vote {}", v.bls)), pair("y")).bls_keypair } p
    }).collect();
    let mut g = genesis_utils::create_genesis_config_with_vote_accounts_and_cluster_type(1_000_000 * SOL, &pairs, s.vals.iter().map(|v| v.stake).collect(), solana_cluster_type::ClusterType::Development, Default::default()).genesis_config;
    g.creation_time = 1_790_000_000; g.ticks_per_slot = 2; g.poh_config.hashes_per_tick = None;
    g.epoch_schedule = solana_epoch_schedule::EpochSchedule::custom(s.epoch, s.offset, s.warmup);
    if !s.free_rent { g.rent = Default::default() }
    if s.alpenglow { genesis_utils::activate_all_features(&mut g) } else { genesis_utils::activate_all_features_tower(&mut g) }
    if s.on { genesis_utils::activate_feature(&mut g, id(KEY)) } else { g.accounts.remove(&id(KEY)); }
    for v in &s.vals {
        let k = key(&format!("vote {}", v.name)); let a = g.accounts.get_mut(&k).unwrap(); let mut state = vote_of(a, &k).unwrap(); (v.state)(&mut state);
        a.data.fill(0); VoteStateV4::serialize(&VoteStateVersions::new_v4(state), &mut a.data).unwrap();
        a.lamports = if v.poor { 30_000_000 } else { a.lamports.max(1000 * SOL) };
    }
    for (k, l) in [(key("payer"), 1_000_000 * SOL), (key("reserve"), 1_000_000 * SOL)].iter().chain(&s.start) { g.accounts.insert(*k, Account::new(*l, 0, &solana_sdk_ids::system_program::id())); }
    g
}
/// What the text asks for in the account of `epoch`, from the stakes that the engine will use for consensus in the epoch after it
fn want(bank: &Bank, epoch: u64) -> Option<Vec<u8>> {
    let set = bank.epoch_stakes(epoch + 1)?; let mut all: Vec<(Pubkey, u64, VoteStateV4)> = set.stakes().vote_accounts().as_ref().iter().map(|(k, (stake, a))| (*k, *stake, vote_of(a.account(), k).unwrap())).collect();
    all.sort_by_key(|x| x.0);
    let good = |s: &VoteStateV4| s.bls_pubkey_compressed.filter(|k| solana_bls_signatures::pubkey::PubkeyAffine::try_from(solana_bls_signatures::PubkeyCompressed(*k)).is_ok());
    let (mut keys, mut nodes) = (HashMap::new(), HashMap::new());
    for (_, stake, s) in &all { if let (true, Some(k)) = (*stake > 0, good(s)) { *keys.entry(k).or_insert(0) += 1; *nodes.entry(s.node_pubkey).or_insert(0) += 1 } }
    let mut signers: Vec<(u64, [u8; 48], Pubkey)> = all.iter().filter_map(|(k, stake, s)| { let b = good(s)?; (*stake > 0 && keys[&b] == 1 && nodes[&s.node_pubkey] == 1).then_some((*stake, b, *k)) }).collect();
    signers.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let index: HashMap<Pubkey, u16> = signers.iter().enumerate().map(|(i, x)| (x.2, i as u16)).collect();
    let mut d = Vec::new();
    d.extend(1u32.to_le_bytes()); d.extend((all.len() as u32).to_le_bytes()); d.extend(epoch.to_le_bytes()); d.extend(all.iter().map(|x| x.1).sum::<u64>().to_le_bytes()); d.extend([0; 8]);
    for (k, stake, s) in &all {
        let (e, now, before) = s.epoch_credits.last().copied().unwrap_or((u64::MAX, 0, 0));
        d.extend(k.as_ref()); d.extend(s.node_pubkey.as_ref()); d.extend(stake.to_le_bytes()); d.extend(now.to_le_bytes()); d.extend(s.inflation_rewards_commission_bps.to_le_bytes()); d.extend(s.block_revenue_commission_bps.to_le_bytes());
        d.extend(index.get(k).copied().unwrap_or(u16::MAX).to_le_bytes()); d.extend([0; 10]); d.extend(s.bls_pubkey_compressed.unwrap_or([0; 48])); d.extend(s.pending_delegator_rewards.to_le_bytes());
        d.extend(e.to_le_bytes()); d.extend(before.to_le_bytes()); d.extend(s.inflation_rewards_collector.as_ref()); d.extend(s.block_revenue_collector.as_ref()); d.extend([0; 16]);
    }
    Some(d)
}
/// Puts an account there; what it costs comes from a reserve, so that the sum of all money stays what the chain believes
fn store(bank: &Bank, k: &Pubkey, a: &AccountSharedData) {
    let mut r = bank.get_account(&key("reserve")).unwrap(); let before = bank.get_account(k).map_or(0, |a| a.lamports()); r.set_lamports(r.lamports() + before - a.lamports());
    bank.store_account(&key("reserve"), &r); bank.store_account(k, a);
}
struct Chain { forks: Arc<RwLock<BankForks>>, bank: Arc<Bank>, leader: SlotLeader, n: u64, epoch: u64, names: HashMap<Pubkey, String>, detail: bool, kept: Vec<tempfile::TempDir> }
impl Chain {
    fn start(s: &Setup) -> Self {
        let g = genesis(s); let v = &s.vals[0].name;
        let (bank, forks) = Bank::new_for_tests(&g).wrap_with_bank_forks_for_tests();
        let names = s.vals.iter().map(|v| (key(&format!("vote {}", v.name)), v.name.clone())).collect();
        let c = Self { forks, bank, leader: SlotLeader { id: key(&format!("node {v}")), vote_address: key(&format!("vote {v}")) }, n: 0, epoch: s.epoch, names, detail: s.vals.len() < 50, kept: vec![] }; c.look(); c
    }
    fn fill(&self) { let mut hash = self.bank.last_blockhash(); while !self.bank.is_complete() { hash = hashv(&[hash.as_ref(), b"tick"]); self.bank.register_tick_for_test(&hash); } }
    fn done(&self) { self.fill(); self.bank.freeze(); println!("  slot {} epoch {} hash {} capitalization {} (counted {})", self.bank.slot(), self.bank.epoch(), self.bank.hash(), self.bank.capitalization(), self.bank.calculate_capitalization_for_tests()); }
    fn to(&mut self, slot: u64) { self.done(); self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), self.leader, slot); }
    /// the first block of an epoch
    fn epoch(&mut self, e: u64) { let s = self.bank.epoch_schedule().get_first_slot_in_epoch(e); self.to(s); self.look(); }
    fn look(&self) {
        let now = self.bank.epoch(); println!("  at the start of slot {}, epoch {now}:", self.bank.slot());
        for e in 0..=now + 2 { let Some(a) = self.bank.get_account(&pda(e)) else { continue };
            let d = a.data(); let ours = *a.owner() == id(OWNER);
            println!("    stakes of {e}: {} lamports, owner {}, executable {}, rent epoch {}, {} bytes {}", a.lamports(), if ours { "right" } else { "another" }, a.executable(), a.rent_epoch(), d.len(), hashv(&[d]));
            if ours && e == now { match want(&self.bank, e) { None => println!("      no stakes known to compare with"), Some(w) => println!("      as the text says: {}, least for rent {}", w == d, self.bank.get_minimum_balance_for_rent_exemption(d.len())) }
                if self.detail && d.len() >= 32 { for x in d[32..].chunks(248).filter(|x| x.len() == 248) { let n = |r: std::ops::Range<usize>| x[r].iter().rev().fold(0u64, |a, b| a << 8 | *b as u64); let k = Pubkey::try_from(&x[..32]).unwrap();
                    println!("      {:16} node {} stake {} lamports {} bps {} {} index {} bls {} pending {} last {} {} to {} {} tail {}", self.names.get(&k).cloned().unwrap_or_default(), short(&x[32..64]), n(64..72), n(72..80), n(80..82), n(82..84), n(84..86), short(&x[96..144]), n(144..152), n(152..160), n(160..168), short(&x[168..200]), short(&x[200..232]), short(&x[232..248])) } } }
        }
        if let Some(a) = self.bank.get_account(&id(OWNER)) { println!("    the owner's address: {} lamports, owner {}, {} bytes", a.lamports(), a.owner(), a.data().len()) }
    }
    fn run(&mut self, what: &str, instructions: &[Instruction]) {
        self.n += 1; let payer = pair("payer"); let note = solana_system_interface::instruction::transfer(&payer.pubkey(), &key("sink"), SOL + self.n);
        let mut list = vec![note]; list.extend_from_slice(instructions);
        let tx = Transaction::new(&[&payer], Message::new(&list, Some(&payer.pubkey())), self.bank.last_blockhash());
        let batch = match self.bank.prepare_entry_batch([tx.into()]) { Ok(b) => b, Err(e) => return println!("    {what}: refused, {e:?}") };
        let set = ExecutionRecordingConfig { enable_cpi_recording: true, enable_log_recording: true, enable_return_data_recording: true, enable_transaction_balance_recording: false };
        let (mut r, _) = self.bank.load_execute_and_commit_transactions(&batch, set, &mut Default::default(), Some(10_000));
        match r.pop().unwrap() { Ok(c) => println!("    {what}: {:?}, {} units, {} bytes, {}", c.status, c.executed_units, c.loaded_account_stats.loaded_accounts_data_size, c.log_messages.unwrap_or_default().join(" / ")), Err(e) => println!("    {what}: not in the block, {e:?}") }
    }
    fn pay(&mut self, what: &str, to: Pubkey, lamports: u64) { let i = solana_system_interface::instruction::transfer(&key("payer"), &to, lamports); self.run(&format!("pay {lamports} to {what}"), &[i]) }
    /// a vote account gets another state or another balance, as its owner could have made it by then
    fn change(&self, name: &str, f: impl FnOnce(&mut VoteStateV4, &mut u64)) {
        let k = key(&format!("vote {name}")); let mut a: AccountSharedData = self.bank.get_account(&k).unwrap(); let mut s = vote_of(&a, &k).unwrap(); let mut l = a.lamports(); f(&mut s, &mut l);
        let mut d = vec![0; a.data().len()]; VoteStateV4::serialize(&VoteStateVersions::new_v4(s), &mut d).unwrap(); a.set_data_from_slice(&d); a.set_lamports(l); store(&self.bank, &k, &a);
    }
    /// Saves the chain at this block, perhaps with something broken in it, and loads it again
    fn save_and_load(&mut self, s: &Setup, what: &str, harm: impl FnOnce(&Bank)) -> bool {
        let next = self.bank.slot() + 1; self.to(next); harm(&self.bank); self.done();
        let (dir, work, accounts) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()); let g = genesis(s);
        let config = agave_snapshots::snapshot_config::SnapshotConfig { full_snapshot_archives_dir: dir.path().into(), incremental_snapshot_archives_dir: dir.path().into(), bank_snapshots_dir: work.path().into(), ..Default::default() };
        let (hash, leader) = (self.bank.hash(), self.leader);
        let r = catch_unwind(AssertUnwindSafe(|| {
            Bank::calculate_and_set_block_id_for_dcou(&self.bank); let info = snapshot_bank_utils::bank_to_full_snapshot_archive(&config, &self.bank).map_err(|e| format!("saving: {e:?}"))?;
            snapshot_bank_utils::bank_from_snapshot_archives(&[accounts.path().into()], &info, None, &config, &g, &RuntimeConfig::default(), None, Some(leader), None, false, solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING, None, Arc::default()).map_err(|e| format!("loading: {e:?}"))
        }));
        match r {
            Ok(Ok(b)) => { let same = b.hash() == hash; println!("    saved and loaded, {what}: taken, the same hash {same}"); let (bank, forks) = b.wrap_with_bank_forks_for_tests(); self.bank = bank; self.forks = forks; self.kept.push(accounts); true }
            Ok(Err(e)) => { println!("    saved and loaded, {what}: refused"); eprintln!("{what}: {e}"); false }
            Err(e) => { println!("    saved and loaded, {what}: refused"); eprintln!("{what}: stopped: {:?}", e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string()))); false }
        }
    }
}
/// A chain that an engine may also refuse; then the reason goes to stderr
fn chain(name: &str, only: &Option<String>, f: impl FnOnce()) {
    if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) { return } println!("chain: {name}");
    if let Err(e) = catch_unwind(AssertUnwindSafe(f)) { println!("  refused"); eprintln!("{name}: {:?}", e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string()))) }
}
fn main() {
    let only = std::env::args().nth(1); let rent = |c: &Chain, n: usize| c.bank.get_minimum_balance_for_rent_exemption(32 + 248 * n); let _ = Hash::default();
    let ask = |c: &Chain| store(&c.bank, &id(KEY), &solana_feature_gate_interface::state::create_account(&solana_feature_gate_interface::Feature { activated_at: None }, SOL));
    for on in [true, false] { chain(&format!("plain, feature {on}"), &only, || { let mut c = Chain::start(&Setup { on, ..setup(mixed()) }); for e in 1..=11 { c.epoch(e); let s = c.bank.slot() + 3; c.to(s); } c.done() }) }
    for at in [0u64, 1, 4] { chain(&format!("turned on in epoch {at}"), &only, || { let mut c = Chain::start(&Setup { on: false, ..setup(mixed()) });
        for e in 1..=at + 10 { let s = c.bank.slot() + 5; c.to(s); if e == at + 1 { ask(&c) } c.epoch(e) } c.done() }) }
    chain("epochs without blocks", &only, || { let mut c = Chain::start(&setup(mixed())); for e in [1, 2, 5, 6, 12, 13, 14, 15, 30, 31] { c.epoch(e); let s = c.bank.slot() + 2; c.to(s) } c.done() });
    chain("a first block late in the epoch", &only, || { let mut c = Chain::start(&setup(mixed())); for s in [20, 50, 95, 100, 200, 400, 410, 440] { c.to(s); c.look() } c.done() });
    for free_rent in [false, true] { chain(&format!("money in front, rent free {free_rent}"), &only, || {
        let n = mixed().len(); let first = Chain::start(&Setup { free_rent, ..setup(mixed()) }); let least = rent(&first, n).max(5); drop(first);
        let start = vec![(pda(0), 777), (pda(1), 1), (pda(2), least - 1), (pda(3), 500 * SOL), (pda(5), 9), (pda(20), 9), (id(OWNER), 2 * SOL)];
        let mut c = Chain::start(&Setup { free_rent, start, ..setup(mixed()) });
        for e in [1, 2, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 20] { c.epoch(e);
            c.pay("this epoch", pda(e), 1_000_000); c.pay("the next but one", pda(e + 2), SOL); if e > 1 { c.pay("the one before", pda(e - 1), 2_000_000) } if e > 8 { c.pay("one that is closed", pda(e - 8), 3 * SOL) }
            c.pay("the owner", id(OWNER), SOL); let s = c.bank.slot() + 1; c.to(s); c.look(); } c.done() }) }
    chain("what transactions may do", &only, || { let mut c = Chain::start(&setup(mixed())); c.epoch(1); c.epoch(2); let (o, p) = (id(OWNER), pda(2));
        let sys = solana_sdk_ids::system_program::id();
        c.run("take from the account", &[solana_system_interface::instruction::transfer(&key("payer"), &p, 5)]);
        for (what, program, writable) in [("call the owner", o, false), ("call the account", p, false), ("write to it", solana_sdk_ids::compute_budget::id(), true), ("give it to nobody", sys, true)] {
            c.run(what, &[Instruction { program_id: program, accounts: vec![AccountMeta { pubkey: p, is_signer: false, is_writable: writable }], data: if program == sys { [&[1u8, 0, 0, 0][..], sys.as_ref()].concat() } else { vec![2, 64, 13, 3, 0] } }]) }
        c.look(); c.to(70); c.look(); c.done() });
    chain("two forks", &only, || { let mut c = Chain::start(&setup(mixed())); for e in 1..=8 { c.epoch(e) } c.to(8 * 32 + 20); c.pay("closed next", pda(1), SOL); c.done(); let parent = c.bank.clone(); let first = Bank::new_from_parent_with_bank_forks(&c.forks, parent.clone(), c.leader, 9 * 32);
        let second = Bank::new_from_parent_with_bank_forks(&c.forks, parent, c.leader, 9 * 32 + 1); for (i, b) in [second, first].into_iter().enumerate() { c.bank = b; c.look(); c.done(); let s = c.bank.slot() + 2; c.to(s); c.look(); c.to(320 + i as u64); c.look(); c.done() } });
    chain("vote accounts change", &only, || { let mut c = Chain::start(&setup(mixed())); c.epoch(1); c.to(40);
        c.change("a", |s, _| { s.inflation_rewards_commission_bps = 4321; s.epoch_credits = vec![(1, 500, 100)]; s.pending_delegator_rewards = 7 * SOL }); c.change("b", |s, _| s.node_pubkey = key("node a")); c.change("c", |s, _| s.bls_pubkey_compressed = None); c.change("collectors", |_, l| *l = 20_000_000);
        for e in 2..=5 { c.epoch(e); let s = c.bank.slot() + 9; c.to(s); if e == 3 { c.change("a", |s, _| { s.epoch_credits.push((3, 900, 500)) }); c.change("b", |s, _| s.node_pubkey = key("node b")); c.change("poor", |_, l| *l = 5000 * SOL) } } c.done() });
    for (what, offset, on) in [("half an epoch", 16u64, true), ("two epochs", 64, true), ("half an epoch, turned on later", 16, false)] { chain(&format!("another offset of the leader schedule: {what}"), &only, || { let mut c = Chain::start(&Setup { offset, on, ..setup(mixed()) }); if !on { c.to(3); ask(&c) } for e in 1..=4 { c.epoch(e) } c.done() }) }
    chain("short epochs at the start", &only, || { let mut c = Chain::start(&Setup { epoch: 256, offset: 256, warmup: true, ..setup(mixed()) }); for e in 1..=12 { c.epoch(e) } c.done() });
    chain("without Alpenglow", &only, || { let mut c = Chain::start(&Setup { alpenglow: false, ..setup(mixed()) }); for e in 1..=3 { c.epoch(e) } c.done() });
    chain("one validator", &only, || { let mut c = Chain::start(&setup(vec![val("a", 50 * SOL)])); for e in 1..=10 { c.epoch(e) } c.done() });
    for (n, same) in [(1999usize, false), (2000, true), (2003, false), (2003, true)] { chain(&format!("{n} validators, equal stakes {same}"), &only, || { let vals = (0..n).map(|i| val(&format!("v{i}"), if same && i > 0 { 9 * SOL } else { 10 * SOL + (i as u64 * 7919) % 5003 })).collect(); let mut c = Chain::start(&setup(vals)); for e in 1..=2 { c.epoch(e) } c.done() }) }
    let base = setup(mixed()); let at = |e: u64| { let mut c = Chain::start(&base); c.detail = false; for e in 1..=e { c.epoch(e) } c };
    for e in [0u64, 1, 3, 9] { chain(&format!("save and load in epoch {e}"), &only, || { let mut c = at(e); let s = c.bank.slot() + 6; c.to(s); if c.save_and_load(&base, "nothing wrong", |_| ()) { for x in e + 1..=e + 3 { let s = c.bank.slot() + 1; c.to(s); c.epoch(x) } c.done() } }) }
    chain("save and load, turned on between", &only, || { let s0 = Setup { on: false, ..base.clone() }; let mut c = Chain::start(&s0); c.detail = false; c.epoch(1); c.epoch(2); c.to(70); ask(&c); if c.save_and_load(&s0, "asked for", |_| ()) { c.epoch(3); c.to(100); if c.save_and_load(&s0, "on since this epoch", |_| ()) { c.epoch(4); c.epoch(5); c.to(170); if c.save_and_load(&s0, "on for two epochs", |_| ()) { c.epoch(6); c.done() } } } });
    chain("save and load after epochs without blocks", &only, || { let mut c = Chain::start(&base); c.detail = false; for e in [1, 2, 6, 7] { c.epoch(e) } c.to(230); if c.save_and_load(&base, "nothing wrong", |_| ()) { c.epoch(8); c.done() } });
    type Harm = (&'static str, u64, fn(&mut AccountSharedData));
    fn put(a: &mut AccountSharedData, at: usize, with: &[u8]) { let mut d = a.data().to_vec(); d[at..at + with.len()].copy_from_slice(with); a.set_data_from_slice(&d) }
    fn add(a: &mut AccountSharedData, at: usize) { let b = a.data()[at].wrapping_add(1); put(a, at, &[b]) }
    let harms: [Harm; 24] = [
        ("owner", 4, |a| a.set_owner(solana_sdk_ids::system_program::id())), ("gone", 4, |a| a.set_lamports(0)), ("gone in the middle", 2, |a| a.set_lamports(0)), ("executable", 4, |a| a.set_executable(true)), ("more money", 4, |a| a.set_lamports(a.lamports() + 5)), ("less money", 4, |a| a.set_lamports(a.lamports() - 5)),
        ("version", 4, |a| add(a, 0)), ("number of entries", 4, |a| add(a, 4)), ("epoch", 4, |a| add(a, 8)), ("sum of stakes", 4, |a| add(a, 16)), ("zeros of the header", 4, |a| add(a, 31)),
        ("one byte more", 4, |a| { let mut d = a.data().to_vec(); d.push(0); a.set_data_from_slice(&d) }), ("one entry less", 4, |a| { let d = a.data()[..a.data().len() - 248].to_vec(); a.set_data_from_slice(&d) }),
        ("order", 4, |a| { let d = a.data().to_vec(); put(a, 32, &d[280..528]); put(a, 280, &d[32..280]) }), ("identity", 4, |a| add(a, 32 + 32)), ("commission", 4, |a| add(a, 32 + 80)), ("signer index", 4, |a| add(a, 32 + 84)), ("zeros of an entry", 4, |a| add(a, 32 + 90)), ("bls key", 4, |a| add(a, 32 + 130)),
        ("pending rewards", 4, |a| add(a, 32 + 144)), ("last reward", 4, |a| add(a, 32 + 160)), ("collector", 4, |a| add(a, 32 + 170)), ("zeros at the end", 4, |a| add(a, 32 + 247)), ("a place on earth", 4, |a| add(a, 32 + 232)) ];
    for (what, e, f) in harms { chain(&format!("damaged: {what}"), &only, || { let mut c = at(4); c.to(4 * 32 + 9); let ok = c.save_and_load(&base, what, |b| { let mut a = b.get_account(&pda(e)).expect("nothing to damage"); f(&mut a); store(b, &pda(e), &a) }); if ok { c.epoch(5); c.done() } }) }
    chain("damaged: an account too many", &only, || { let mut c = at(4); c.to(4 * 32 + 9); let ok = c.save_and_load(&base, "the next epoch is there already", |b| { let mut a = b.get_account(&pda(4)).unwrap(); put(&mut a, 8, &5u64.to_le_bytes()); store(b, &pda(5), &a) }); if ok { c.epoch(5); c.done() } });
}
