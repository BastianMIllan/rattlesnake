//! A bank of its own for each test, on-chain programs that hand over whatever a test wants, and a complete picture of what a transaction did.
//!
//! The engine has several ways to run a transaction and several to run a program. One process uses one of each, chosen by LAST_WAY and LAST_CODE:
//!
//! | LAST_WAY | |
//! |---|---|
//! | stock | (or nothing) Agave's own path through the bank |
//! | flat  | one table of accounts for the bank, context and commit straight from it; each record is compared with the bank before use |
//! | wave  | the shared table that several threads use when blocks are replayed: run first, commit afterwards |
//!
//! | LAST_CODE | |
//! |---|---|
//! | agave | (or nothing) machine code of Agave's compiler |
//! | interpreter | no machine code at all |
//! | own | the engine's own machine code. Its proved checker is not here, so nobody checks it (RS_CHECKED=0): this is for these tests only |
//! | steps | each program starts in the interpreter, then goes on in the code of Agave's compiler, then in the engine's own |
//! | chance | chance decides before every run between the interpreter and the engine's own code |
//!
//! `cargo test` runs everything in the first of each. In each file the test `every_way` then starts the other tests of the file again for all
//! fifteen pairs and compares all that the transactions did, word for word: see `in_every_way`.

use {
    solana_account::{AccountSharedData, ReadableAccount, WritableAccount},
    solana_clock::Slot,
    solana_compute_budget_interface::ComputeBudgetInstruction,
    solana_epoch_schedule::EpochSchedule,
    solana_feature_gate_interface::{self as feature, Feature},
    solana_hash::Hash,
    solana_instruction::{AccountMeta, Instruction},
    solana_keypair::Keypair,
    solana_loader_v3_interface::{get_program_data_address, instruction as loader, state::UpgradeableLoaderState},
    solana_message::Message,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::{
        bank::{Bank, flat::wave::Sums, test_utils::goto_end_of_slot},
        bank_forks::BankForks,
        genesis_utils::{GenesisConfigInfo, create_genesis_config_with_tower_leader},
    },
    solana_runtime_transaction::runtime_transaction::RuntimeTransaction,
    solana_sdk_ids::bpf_loader_upgradeable,
    solana_signer::Signer,
    solana_svm::{
        transaction_commit_result::TransactionCommitResult, transaction_processor::ExecutionRecordingConfig,
    },
    solana_svm_timings::ExecuteTimings,
    solana_transaction::Transaction,
    solana_transaction_error::TransactionError,
    std::{
        io::Write as _,
        str::FromStr as _,
        cell::Cell,
        collections::BTreeMap,
        path::{Path, PathBuf},
        sync::{
            Arc, OnceLock, RwLock,
            atomic::{AtomicU32, Ordering::Relaxed},
        },
    },
};

pub mod programs {
    //! What programs/build.sh has made.
    /// calls one syscall with five numbers of the test's choice
    pub const CALLER: &[u8] = include_bytes!("../programs/caller.so");
    /// the same in the newest program format
    pub const CALLER_V3: &[u8] = include_bytes!("../programs/caller_v3.so");
    /// the same without `sol_big_mod_exp`, so it can be loaded before SIMD-0529
    pub const CALLER_OLD: &[u8] = include_bytes!("../programs/caller_old.so");
    /// hands its instruction data to another program
    pub const RELAY: &[u8] = include_bytes!("../programs/relay.so");
    /// logs 1
    pub const PLAIN1: &[u8] = include_bytes!("../programs/plain1.so");
    /// logs 2
    pub const PLAIN2: &[u8] = include_bytes!("../programs/plain2.so");
    /// calls `sol_get_fees_sysvar`, which a feature can take away
    pub const FEES: &[u8] = include_bytes!("../programs/fees.so");
    /// PLAIN1 in the newest program format
    pub const PLAIN1_V3: &[u8] = include_bytes!("../programs/plain1_v3.so");
    /// PLAIN2 in the newest program format
    pub const PLAIN2_V3: &[u8] = include_bytes!("../programs/plain2_v3.so");
    /// FEES in the newest program format
    pub const FEES_V3: &[u8] = include_bytes!("../programs/fees_v3.so");
}

/// The four features. Written out, because the tests of the old behaviour also have to compile with the engine before the change.
pub fn simd_0529() -> Pubkey {
    Pubkey::from_str("AYZjUfsbjAnFmSAypngzFpYkHr6DbNU5WrJC6RXr6uDx").unwrap()
}
pub fn simd_0565() -> Pubkey {
    Pubkey::from_str("9zGxwrbGA4BUxBPYFiwHWqGLG1D5W48SrT9V5PRBqMtv").unwrap()
}
pub fn simd_0688() -> Pubkey {
    Pubkey::from_str("5wHPF2JdpG8rW9JLJmahXRDWs3sf1xu1ckotLMWnWEQ1").unwrap()
}
pub fn simd_0690() -> Pubkey {
    Pubkey::from_str("D7AQ88Bo1vGMrnWubZUe66MGHPdfH6irbSSrcCDrxA8C").unwrap()
}
pub fn the_four() -> [Pubkey; 4] {
    [simd_0529(), simd_0565(), simd_0688(), simd_0690()]
}

// ---------------------------------------------------------------- the way

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    Stock,
    Flat,
    Wave,
}
/// Reads the switches and prepares the engine, once.
pub fn way() -> Way {
    static WAY: OnceLock<Way> = OnceLock::new();
    *WAY.get_or_init(|| {
        match std::env::var("LAST_CODE").as_deref() {
            Err(_) | Ok("agave") => {}
            Ok("interpreter") => later("0,0", None),
            Ok("own") => own(),
            Ok("steps") => {
                own();
                later("1,6", None);
            }
            Ok("chance") => {
                own();
                later("0,1", Some("7"));
            }
            Ok(x) => panic!("LAST_CODE={x}"),
        }
        let way = match std::env::var("LAST_WAY").as_deref() {
            Err(_) | Ok("stock") => Way::Stock,
            Ok("flat") => Way::Flat,
            Ok("wave") => Way::Wave,
            Ok(x) => panic!("LAST_WAY={x}"),
        };
        rsflat::set(match way {
            Way::Stock => 0,
            _ => rsflat::TABLE | rsflat::CONTEXT | rsflat::COMMIT | rsflat::INHERIT | rsflat::KEYS | rsflat::STATUS | rsflat::SHADOW,
        });
        way
    })
}
/// The part of the engine that keeps programs and makes their code behind the runs, without threads of its own.
fn later(alone: &str, mix: Option<&str>) {
    // SAFETY: the first thing that this process does with the engine; the tests themselves set no variables
    unsafe {
        std::env::set_var("RS_LATER", "0");
        std::env::set_var("RS_LATER_ALONE", alone);
        if let Some(seed) = mix {
            std::env::set_var("RS_LATER_MIX", seed);
        }
    }
    std::mem::forget(solana_program_runtime::helpers::Helpers::start().unwrap());
}
/// The start of the replay program (replay/src/fang.rs), without the checker.
fn own() {
    use solana_program_runtime::solana_sbpf::{cross, prof, program::BuiltinProgram, setup, sysc};
    // SAFETY: as above
    unsafe {
        for (name, value) in [("RS_CHECKED", "0"), ("RS_SHAPE", "65535"), ("RS_OPT", "1788"), ("RSX_CROSS", "15679"), ("RS_SYS", "1048831")] {
            if std::env::var_os(name).is_none() {
                std::env::set_var(name, value);
            }
        }
    }
    sysc::opts();
    let loader = solana_builtins::BUILTINS.iter().find(|b| b.program_id == bpf_loader_upgradeable::id()).unwrap();
    let mut functions = BuiltinProgram::new_builtin();
    (loader.register_fn)(&mut functions, "entrypoint").unwrap();
    let entry = functions.get_function_registry().lookup_by_key(0x71E3CF81).map(|(_, (f, _))| f as *const () as usize).unwrap();
    cross::init(entry);
    setup::init();
    prof::init();
}

// ---------------------------------------------------------------- what a transaction did

/// Everything that another validator could see of it.
#[derive(Clone, PartialEq, Debug)]
pub struct Outcome {
    pub status: Result<(), TransactionError>,
    pub units: u64,
    pub logs: Vec<String>,
    pub return_data: Option<(Pubkey, Vec<u8>)>,
    /// calls between programs: program, accounts, data, height
    pub inner: String,
    pub fee: u64,
    pub loaded: u64,
    pub payer: Option<u64>,
}
impl Outcome {
    fn new(result: TransactionCommitResult) -> Self {
        match result {
            Ok(x) => Self {
                status: x.status,
                units: x.executed_units,
                // there are none if the accounts could not be loaded: then only the fee is paid
                logs: x.log_messages.unwrap_or_default(),
                return_data: x.return_data.map(|r| (r.program_id, r.data)),
                inner: format!("{:?}", x.inner_instructions.unwrap_or_default()),
                fee: x.fee_details.total_fee(),
                loaded: x.loaded_account_stats.loaded_accounts_data_size.into(),
                payer: x.fee_payer_post_balance,
            },
            // not in the block
            Err(e) => Self { status: Err(e), units: 0, logs: vec![], return_data: None, inner: String::new(), fee: 0, loaded: 0, payer: None },
        }
    }
    pub fn text(&self) -> String {
        format!(
            "{:?} units {} fee {} loaded {} payer {:?} return {} inner {}\n  {}",
            self.status,
            self.units,
            self.fee,
            self.loaded,
            self.payer,
            self.return_data.as_ref().map_or("-".into(), |(id, data)| format!("{id} {}", hex(data))),
            self.inner,
            self.logs.join("\n  ")
        )
    }
    pub fn bytes(&self) -> Vec<u8> {
        self.return_data.as_ref().map_or(vec![], |r| r.1.clone())
    }
    /// What the syscall returned, as `caller` has logged it.
    pub fn returned(&self) -> Option<u64> {
        let line = self.logs.iter().find(|l| l.starts_with("Program log: 0x"))?;
        u64::from_str_radix(line["Program log: 0x".len()..].split(',').next().unwrap(), 16).ok()
    }
    /// The compute units between the two notes that `caller` makes, or from the first one to the end if the syscall did not come back. The few
    /// instructions around the call are in it, and the 100 units of the second note.
    pub fn between(&self) -> u64 {
        let mut notes = self.logs.iter().filter_map(|l| l.strip_prefix("Program consumption: ")?.strip_suffix(" units remaining")?.parse::<u64>().ok());
        let first = notes.next().expect("no note of the units");
        let then = notes.next().unwrap_or_else(|| {
            let last = self.logs.iter().find(|l| l.contains(" consumed ")).unwrap();
            let words: Vec<&str> = last.split(' ').collect();
            words[5].parse::<u64>().unwrap() - words[3].parse::<u64>().unwrap()
        });
        first.checked_sub(then).unwrap_or_else(|| panic!("{}", self.text()))
    }
    /// The line that says why the program failed
    pub fn failure(&self) -> &str {
        self.logs.iter().rev().find_map(|l| l.split_once(" failed: ").map(|x| x.1)).unwrap_or("")
    }
}

/// LAST_OUT names a folder: each test writes down there what it has seen, one file per test.
pub fn note(text: &str) {
    write(&std::thread::current().name().unwrap_or("main").replace("::", "."), text);
}
fn write(name: &str, text: &str) {
    let Some(folder) = std::env::var_os("LAST_OUT") else { return };
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(Path::new(&folder).join(name)).unwrap();
    writeln!(file, "{text}").unwrap();
}

/// Starts all other tests of this file again, once for each way and each code, and compares what they have written down: status, units, logs,
/// return data, inner calls, fees, every account of every transaction, and the hashes of the states.
pub fn in_every_way() {
    all_ways();
}
/// The same, and in addition all of it has to be what another engine has written down in this folder: a hash of everything, and a short one of each
/// line, which tells where it differs. LAST_RECORD=1 writes it. Tests whose names begin with `with_` are about the features and not in the folder.
pub fn in_every_way_as_in(folder: &str) {
    let Some(mut seen) = all_ways() else { return };
    seen.retain(|name, _| !name.starts_with("with_"));
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder);
    if std::env::var_os("LAST_RECORD").is_some() {
        std::fs::create_dir_all(&folder).unwrap();
        for (name, text) in &seen {
            std::fs::write(folder.join(name), digest(text)).unwrap();
        }
    }
    let files = std::fs::read_dir(&folder).unwrap().count();
    assert_eq!(files, seen.len());
    for (name, text) in &seen {
        let (there, here) = (std::fs::read_to_string(folder.join(name)).unwrap(), digest(text));
        let first = there.lines().zip(here.lines()).skip(1).position(|(a, b)| a != b);
        assert!(there == here, "{name}: not as in {folder:?}, from line {first:?} on: {:?}", first.map(|i| text.lines().nth(i)));
    }
}
fn digest(text: &str) -> String {
    let short = |line: &str| hex(&solana_sha256_hasher::hash(line.as_bytes()).as_ref()[..4]);
    let lines: Vec<String> = text.lines().map(short).collect();
    format!("{}\n{}\n", hex(solana_sha256_hasher::hash(text.as_bytes()).as_ref()), lines.join("\n"))
}
fn same(name: &str, first: &str, text: &str, who: &str) {
    if let Some((i, (a, b))) = first.lines().zip(text.lines()).enumerate().find(|(_, (a, b))| a != b) {
        panic!("{name}, line {}: {who} differs\n{a}\n{b}", i + 1);
    }
    assert_eq!(first.len(), text.len(), "{name}: {who}");
}
fn all_ways() -> Option<BTreeMap<String, String>> {
    if std::env::var_os("LAST_OUT").is_some() {
        return None;
    }
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/ways").join(std::process::id().to_string());
    let (ways, codes) = (["stock", "flat", "wave"], ["agave", "interpreter", "own", "steps", "chance"]);
    let pairs: Vec<(&str, &str)> = ways.iter().flat_map(|w| codes.iter().map(move |c| (*w, *c))).collect();
    let run = |(way, code): (&str, &str)| -> BTreeMap<String, String> {
        let folder = base.join(format!("{way}-{code}"));
        std::fs::create_dir_all(&folder).unwrap();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--skip", "every_way", "--test-threads", "1"])
            .envs([("LAST_WAY", way), ("LAST_CODE", code)])
            .env("LAST_OUT", &folder)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{way} {code}: {}\n{text}\n{}", out.status, String::from_utf8_lossy(&out.stderr));
        let files = std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path());
        files.map(|f| (f.file_name().unwrap().to_str().unwrap().to_string(), std::fs::read_to_string(f).unwrap())).collect()
    };
    let mut seen: Vec<BTreeMap<String, String>> = vec![];
    for some in pairs.chunks(5) {
        seen.extend(std::thread::scope(|s| {
            let all: Vec<_> = some.iter().map(|&pair| s.spawn(move || run(pair))).collect();
            all.into_iter().map(|t| t.join().unwrap()).collect::<Vec<_>>()
        }));
    }
    for ((way, code), files) in pairs.iter().zip(&mut seen) {
        let counts = files.remove("counts").unwrap();
        let mut sums = [0; 5];
        for (i, line) in counts.lines().enumerate() {
            let now: Vec<u64> = line.split(' ').map(|x| x.parse().unwrap()).collect();
            // the first two are of one bank, the others of the whole process
            (sums[0], sums[1]) = (sums[0] + now[0], sums[1] + now[1]);
            sums[2..].copy_from_slice(&now[2..]);
            assert!(i < 10_000);
        }
        println!("{way:5} {code:11} taken by this way {:5}, left to Agave's {:4}; runs: interpreter {:5}, Agave's code {:5}, own code {:5}", sums[0], sums[1], sums[2], sums[3], sums[4]);
        assert_eq!(*way == "stock", sums[0] == 0, "{way} {code}");
        match *code {
            "agave" | "own" => assert_eq!(sums[2..], [0; 3]),
            "interpreter" => assert!(sums[2] > 0 && sums[3..] == [0; 2]),
            "chance" => assert!(sums[2] > 0 && sums[3] == 0),
            _ => assert!(sums[2] > 0 && sums[3] > 0),
        }
        // a program has to run several times before the engine makes its own code for it
        if matches!(*code, "steps" | "chance") && sums[2..].iter().sum::<u64>() > 1_000 {
            assert!(sums[4] > 100);
        }
    }
    for ((way, code), files) in pairs.iter().zip(&seen).skip(1) {
        assert_eq!(files.keys().collect::<Vec<_>>(), seen[0].keys().collect::<Vec<_>>());
        for (name, text) in files {
            same(name, &seen[0][name], text, &format!("{way} {code}"));
        }
    }
    println!("{} tests, {} lines each time", seen[0].len(), seen[0].values().map(|t| t.lines().count()).sum::<usize>());
    std::fs::remove_dir_all(&base).unwrap();
    Some(seen.swap_remove(0))
}

// ---------------------------------------------------------------- the bank

pub struct World {
    pub forks: Arc<RwLock<BankForks>>,
    pub bank: Arc<Bank>,
    pub payer: Keypair,
    /// what `run` asks for: the most units of a transaction, and bytes of heap for each program
    pub limit: u32,
    pub heap: u32,
    /// no two transactions are the same
    number: u32,
    keys: u8,
    /// how many transactions the way took itself, and how many it left to Agave's path
    taken: [Cell<u64>; 2],
}

/// Slots of an epoch: the fewest that are allowed
pub const EPOCH: Slot = 32;

impl World {
    /// Every feature that the engine knows is active, except for these. Everything is the same each time, also the hashes.
    pub fn without(features: &[Pubkey]) -> Self {
        Self::new(features, vec![])
    }
    pub fn new(features: &[Pubkey], accounts: Vec<(Pubkey, AccountSharedData)>) -> Self {
        way();
        let payer = Keypair::new_from_array([1; 32]);
        // all features, but the chain with votes in transactions: the new consensus would need blocks with certificates
        let GenesisConfigInfo { mut genesis_config, mint_keypair, .. } =
            create_genesis_config_with_tower_leader(1_000_000_000_000_000, &Pubkey::new_from_array([2; 32]), 1_000_000_000_000);
        // what is random or free of charge there
        let mint = genesis_config.accounts.remove(&mint_keypair.pubkey()).unwrap();
        genesis_config.accounts.insert(payer.pubkey(), mint);
        genesis_config.creation_time = 1_700_000_000;
        genesis_config.rent = Rent::default();
        genesis_config.epoch_schedule = EpochSchedule::custom(EPOCH, EPOCH, false);
        genesis_config.fee_rate_governor = Default::default();
        genesis_config.fee_rate_governor.lamports_per_signature = 5_000;
        for id in features {
            genesis_config.accounts.remove(id);
        }
        for (key, account) in accounts {
            genesis_config.accounts.insert(key, account.into());
        }
        let mut bank = Bank::new_for_tests(&genesis_config);
        for id in features {
            // some are known to tests only: the bank has to hear of them, otherwise it never looks for their account
            bank.deactivate_feature(id);
        }
        let (bank, forks) = bank.wrap_with_bank_forks_for_tests();
        let mut world = Self { forks, bank, payer, limit: 1_400_000, heap: 32 * 1024, number: 0, keys: 10, taken: Default::default() };
        // a program that was deployed in slot 0 can run from slot 1 on
        world.go_to(1);
        world
    }
    /// A new address, the same one in each run of the test
    pub fn key(&mut self) -> Keypair {
        self.keys += 1;
        Keypair::new_from_array([self.keys; 32])
    }
    pub fn store(&self, key: &Pubkey, account: &AccountSharedData) {
        self.bank.store_account(key, account);
    }
    pub fn account(&self, key: &Pubkey) -> AccountSharedData {
        self.bank.get_account(key).unwrap_or_default()
    }
    /// Puts a program there as if it had been deployed in slot 0. Nobody looks at the program before its first run.
    pub fn program(&mut self, elf: &[u8]) -> Pubkey {
        let id = self.key().pubkey();
        for (key, account) in program_accounts(&id, elf, Some(self.payer.pubkey())) {
            self.store(&key, &account);
        }
        id
    }
    pub fn slot(&self) -> Slot {
        self.bank.slot()
    }
    /// The next bank is the child of this one in that slot.
    pub fn go_to(&mut self, slot: Slot) {
        assert!(slot > self.slot());
        goto_end_of_slot(self.bank.clone());
        self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), *self.bank.leader(), slot);
        note(&format!("slot {slot}, parent {}", self.bank.parent_hash()));
    }
    /// One slot after the other, and the first bank of the second half of an epoch becomes the root: from then on the engine prepares its
    /// programs for the next epoch.
    pub fn walk_to(&mut self, slot: Slot) {
        while self.slot() < slot {
            self.go_to(self.slot() + 1);
            if self.slot() % EPOCH == EPOCH / 2 {
                self.bank.root_program_cache(&self.forks.read().unwrap());
            }
        }
    }
    /// The chain turns this feature on with the next epoch.
    pub fn order(&self, feature: &Pubkey) {
        let lamports = Rent::default().minimum_balance(Feature::size_of()).max(1);
        self.store(feature, &feature::create_account(&Feature { activated_at: None }, lamports));
    }
    pub fn is_active(&self, feature: &Pubkey) -> bool {
        self.bank.feature_set.is_active(feature)
    }
    /// The hash of the whole state. Nothing can run in this slot any more.
    pub fn hash(&self) -> Hash {
        self.bank.freeze();
        let hash = self.bank.hash();
        note(&format!("state {hash} capitalization {}", self.bank.capitalization()));
        hash
    }

    /// One transaction with these instructions.
    pub fn run(&mut self, instructions: &[Instruction], signers: &[&Keypair]) -> Outcome {
        self.number += 1;
        let mut all = vec![
            ComputeBudgetInstruction::set_compute_unit_limit(self.limit),
            ComputeBudgetInstruction::request_heap_frame(self.heap),
            // changes nothing but the signature
            ComputeBudgetInstruction::set_loaded_accounts_data_size_limit(64 * 1024 * 1024 - self.number),
        ];
        all.extend_from_slice(instructions);
        let signers: Vec<&Keypair> = [&self.payer].into_iter().chain(signers.iter().copied()).collect();
        let message = Message::new(&all, Some(&self.payer.pubkey()));
        let keys = message.account_keys.clone();
        let tx = RuntimeTransaction::from_transaction_for_tests(Transaction::new(&signers, message, self.bank.last_blockhash()));
        let out = Outcome::new(match way() {
            Way::Wave => self.wave(&tx),
            _ => self.batch(&tx),
        });
        note(&out.text());
        for key in keys {
            let account = self.account(&key);
            note(&format!(
                "    {key} {} {} {} {}",
                account.owner(),
                account.lamports(),
                account.data().len(),
                solana_sha256_hasher::hash(account.data())
            ));
        }
        out
    }
    fn batch(&self, tx: &RuntimeTransaction<solana_transaction::sanitized::SanitizedTransaction>) -> TransactionCommitResult {
        let count = || [rsflat::CNT[40].load(Relaxed), rsflat::CNT[41].load(Relaxed)];
        let before = count();
        let batch = self.bank.prepare_unlocked_batch_from_single_tx(tx);
        let (mut results, _) =
            self.bank.load_execute_and_commit_transactions(&batch, RECORDING, &mut ExecuteTimings::default(), LOG_LIMIT);
        for (sum, (after, before)) in self.taken.iter().zip(count().iter().zip(before)) {
            sum.set(sum.get() + after - before);
        }
        results.pop().unwrap()
    }
    /// What a thread of the replay does with one transaction (replay/src/stream.rs).
    fn wave(&self, tx: &RuntimeTransaction<solana_transaction::sanitized::SanitizedTransaction>) -> TransactionCommitResult {
        use solana_svm_transaction::svm_message::SVMMessage as _;
        let bank = &self.bank;
        let front = bank.wave_start(64, true, true).expect("somebody writes accounts");
        let w = &front.w;
        let (mut hashes, mut locks) = (vec![], vec![]);
        w.all(tx.account_keys().iter(), &mut hashes, &mut locks);
        let n = locks.len();
        for (i, lock) in locks.iter_mut().enumerate() {
            *lock = *lock << 1 | u32::from(tx.is_writable(i));
        }
        for i in 0..n {
            if let Some(data) = w.programdata(&**bank, locks[i] >> 1)
                && !locks.iter().any(|lock| lock >> 1 == data)
            {
                locks.push(data << 1);
            }
        }
        let seen: Vec<AtomicU32> = locks.iter().map(|_| AtomicU32::new(0)).collect();
        let mut timings = ExecuteTimings::default();
        let ran = bank.wave_run(&front, Box::default(), tx, &locks, &seen, |_| None, || true, RECORDING, LOG_LIMIT, &mut timings);
        let result = match ran {
            Ok(mut ran) => {
                self.taken[0].set(self.taken[0].get() + 1);
                let writes = std::mem::take(&mut ran.x.store);
                // the hash of the state is the business of whoever commits
                let mut sums = Sums::default();
                for (i, account) in &writes {
                    let key = &tx.account_keys()[*i as usize];
                    sums.change(key, bank.get_account(key).as_ref(), Some(account));
                }
                bank.wave_hashed(&mut sums);
                let (result, _, writes) = bank.wave_commit(tx, ran, writes, None);
                let first = w.stamps.0.fetch_add(writes.len() as u32, Relaxed) + 1;
                for (version, (i, account)) in (first..).zip(&writes) {
                    let record = locks[*i as usize] >> 1;
                    let gate = w.lock(record);
                    w.put(record, account, version, None);
                    w.unlock(record, gate);
                }
                Some(result)
            }
            Err(_) => None,
        };
        assert!(bank.wave_end(front), "the table is not in step with the bank any more");
        result.unwrap_or_else(|| {
            self.taken[1].set(self.taken[1].get() + 1);
            self.batch(tx)
        })
    }

    // ---- the loader

    /// A buffer with this program, as if it had been written in the slots before. The payer may deploy it.
    pub fn buffer(&mut self, elf: &[u8]) -> Pubkey {
        let key = self.key().pubkey();
        self.store(&key, &loader_account(&UpgradeableLoaderState::Buffer { authority_address: Some(self.payer.pubkey()) }, elf));
        key
    }
    /// `DeployWithMaxDataLen`: a new program, in one transaction
    pub fn deploy(&mut self, elf: &[u8]) -> (Pubkey, Outcome) {
        let (buffer, program, payer) = (self.buffer(elf), self.key(), self.payer.pubkey());
        let lamports = Rent::default().minimum_balance(UpgradeableLoaderState::size_of_program());
        let all = loader::deploy_with_max_program_len(&payer, &program.pubkey(), &buffer, &payer, lamports, elf.len()).unwrap();
        (program.pubkey(), self.run(&all, &[&program]))
    }
    /// `Upgrade`
    pub fn upgrade(&mut self, program: &Pubkey, elf: &[u8]) -> Outcome {
        let (buffer, payer) = (self.buffer(elf), self.payer.pubkey());
        self.run(&[loader::upgrade(program, &buffer, &payer, &payer)], &[])
    }
    /// `ExtendProgram`
    pub fn extend(&mut self, program: &Pubkey, more: u32) -> Outcome {
        let payer = self.payer.pubkey();
        self.run(&[loader::extend_program(program, Some(&payer), more)], &[])
    }
    /// Runs the program without data and without accounts.
    pub fn start(&mut self, program: &Pubkey) -> Outcome {
        self.run(&[Instruction::new_with_bytes(*program, &[], vec![])], &[])
    }

    // ---- calls of `programs::CALLER`

    /// Runs `call` of that program.
    pub fn call(&mut self, program: &Pubkey, call: &Call) -> Outcome {
        self.run(&[call.instruction(program)], &[])
    }
}
impl Drop for World {
    /// The last word of every test is the state of its bank.
    fn drop(&mut self) {
        if !std::thread::panicking() && std::env::var_os("LAST_OUT").is_some() {
            self.hash();
            let units = solana_program_runtime::solana_sbpf::later::totals();
            write("counts", &format!("{} {} {} {} {}", self.taken[0].get(), self.taken[1].get(), units[3], units[4], units[5]));
        }
    }
}
pub const LOG_LIMIT: Option<usize> = Some(10_000);
pub const RECORDING: ExecutionRecordingConfig = ExecutionRecordingConfig {
    enable_cpi_recording: true,
    enable_log_recording: true,
    enable_return_data_recording: true,
    enable_transaction_balance_recording: false,
};

pub fn program_accounts(id: &Pubkey, elf: &[u8], authority: Option<Pubkey>) -> [(Pubkey, AccountSharedData); 2] {
    let data = get_program_data_address(id);
    let mut account = loader_account(&UpgradeableLoaderState::ProgramData { slot: 0, upgrade_authority_address: authority }, elf);
    account.set_executable(false);
    let mut program = loader_account(&UpgradeableLoaderState::Program { programdata_address: data }, &[]);
    program.set_executable(true);
    [(*id, program), (data, account)]
}
/// An account of the loader: its state, and the program behind the place that is kept for the state.
pub fn loader_account(state: &UpgradeableLoaderState, elf: &[u8]) -> AccountSharedData {
    let head = match state {
        UpgradeableLoaderState::Buffer { .. } => UpgradeableLoaderState::size_of_buffer_metadata(),
        UpgradeableLoaderState::ProgramData { .. } => UpgradeableLoaderState::size_of_programdata_metadata(),
        _ => UpgradeableLoaderState::size_of_program(),
    };
    let mut data = bincode::serialize(state).unwrap();
    data.resize(head, 0);
    data.extend_from_slice(elf);
    let mut account = AccountSharedData::new(Rent::default().minimum_balance(data.len()), 0, &bpf_loader_upgradeable::id());
    account.set_data_from_slice(&data);
    account
}

// ---------------------------------------------------------------- calls of one syscall

/// Where the memory of a program begins
pub const TEXT: u64 = 0x1_0000_0000;
pub const STACK: u64 = 0x2_0000_0000;
pub const HEAP: u64 = 0x3_0000_0000;
pub const INPUT: u64 = 0x4_0000_0000;

pub const MODEXP: u8 = 0;
pub const VALIDATE: u8 = 1;
pub const GROUP_OP: u8 = 2;
pub const MSM: u8 = 3;
pub const DECOMPRESS: u8 = 4;
pub const PAIRING: u8 = 5;

#[derive(Clone, Default, Debug)]
pub struct Call {
    pub which: u8,
    /// how often, one after the other
    pub times: u16,
    pub args: [u64; 5],
    /// what comes back as return data: address and length
    pub back: (u64, u64),
    /// copied to the start of the heap
    pub heap: Vec<u8>,
    pub accounts: Vec<AccountMeta>,
}
impl Call {
    pub fn new(which: u8, args: [u64; 5]) -> Self {
        Self { which, times: 1, args, ..Self::default() }
    }
    /// puts these bytes behind the others; their address
    pub fn push(&mut self, bytes: &[u8]) -> u64 {
        self.heap.resize(self.heap.len().next_multiple_of(8), 0);
        let at = HEAP + self.heap.len() as u64;
        self.heap.extend_from_slice(bytes);
        at
    }
    pub fn data(&self) -> Vec<u8> {
        let mut data = vec![self.which, 0];
        data.extend(self.times.to_le_bytes());
        data.extend([0; 4]);
        data.extend(self.args.iter().chain([&self.back.0, &self.back.1]).flat_map(|x| x.to_le_bytes()));
        data.extend(&self.heap);
        data
    }
    pub fn instruction(&self, program: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(*program, &self.data(), self.accounts.clone())
    }
    /// through `programs::RELAY`, as a call from program to program
    pub fn relayed(&self, relay: &Pubkey, program: &Pubkey) -> Instruction {
        Instruction::new_with_bytes(*relay, &self.data(), vec![AccountMeta::new_readonly(*program, false)])
    }
}

// ---------------------------------------------------------------- small things

/// Numbers by chance, the same ones every time
pub struct Chance(u64);
impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678_9ABC_DEF1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let x = (self.0 ^ self.0 >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ x >> 31
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
