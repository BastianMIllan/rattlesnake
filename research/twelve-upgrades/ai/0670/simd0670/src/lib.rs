//! Whole transactions on a bank for the tests of SIMD-0670. See README.md.

pub mod chain;
pub mod lab;
pub mod model;
pub mod rules;
pub mod script;
pub mod ways;

use {
    agave_feature_set::{self as features, FeatureSet},
    sha2::{Digest, Sha256},
    solana_account::{Account, AccountSharedData, ReadableAccount},
    solana_cluster_type::ClusterType,
    solana_compute_budget_interface::ComputeBudgetInstruction,
    solana_epoch_schedule::EpochSchedule,
    solana_fee_calculator::FeeRateGovernor,
    solana_genesis_config::GenesisConfig,
    solana_instruction::{AccountMeta, Instruction},
    solana_leader_schedule::SlotLeader,
    solana_message::Message,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::{bank::Bank, bank_forks::BankForks, genesis_utils},
    solana_sdk_ids::{bpf_loader, bpf_loader_deprecated, bpf_loader_upgradeable, system_program},
    solana_svm::transaction_processor::ExecutionRecordingConfig,
    solana_transaction::Transaction,
    std::{
        fmt::Write,
        sync::{Arc, RwLock},
    },
};

/// The feature of SIMD-0670. Written out here, so that the same tests can be built with an engine that does not know it.
pub const FEATURE: Pubkey = Pubkey::from_str_const("GzNCNwQRTZdmHuhgfQ7PYFYX57Sd6Y2is1f5JeDDJTeZ");

pub fn address(name: &str) -> Pubkey {
    Pubkey::new_from_array(Sha256::digest(name).into())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Loader {
    V1,
    V2,
    V3,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sbpf {
    V0,
    V3,
}

/// One of the copies of the test program. `with`: it contains the new system call.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Program {
    pub loader: Loader,
    pub sbpf: Sbpf,
    pub with: bool,
    pub copy: u8,
}
pub const fn program(loader: Loader, sbpf: Sbpf, copy: u8) -> Program {
    Program { loader, sbpf, with: true, copy }
}
macro_rules! elf {
    ($loader:literal, $sbpf:literal, $with:literal) => {
        include_bytes!(concat!("../programs/loader-", $loader, "-sbpf-", $sbpf, "-", $with, ".so")).as_slice()
    };
}
impl Program {
    pub fn without(self) -> Self {
        Program { with: false, ..self }
    }
    pub fn id(&self) -> Pubkey {
        address(&format!("{self:?}"))
    }
    fn elf(&self) -> &'static [u8] {
        match (self.loader == Loader::V1, self.sbpf, self.with) {
            (true, Sbpf::V0, true) => elf!("v1", "v0", "with"),
            (true, Sbpf::V0, false) => elf!("v1", "v0", "without"),
            (true, Sbpf::V3, true) => elf!("v1", "v3", "with"),
            (true, Sbpf::V3, false) => elf!("v1", "v3", "without"),
            (false, Sbpf::V0, true) => elf!("v2", "v0", "with"),
            (false, Sbpf::V0, false) => elf!("v2", "v0", "without"),
            (false, Sbpf::V3, true) => elf!("v2", "v3", "with"),
            (false, Sbpf::V3, false) => elf!("v2", "v3", "without"),
        }
    }
    fn accounts(&self) -> Vec<(Pubkey, Account)> {
        let account = |data: Vec<u8>, owner, executable| Account { lamports: 100_000_000_000, data, owner, executable, rent_epoch: u64::MAX };
        match self.loader {
            Loader::V1 => vec![(self.id(), account(self.elf().to_vec(), bpf_loader_deprecated::id(), true))],
            Loader::V2 => vec![(self.id(), account(self.elf().to_vec(), bpf_loader::id(), true))],
            Loader::V3 => {
                let at = Pubkey::find_program_address(&[self.id().as_ref()], &bpf_loader_upgradeable::id()).0;
                let mut state = vec![2, 0, 0, 0]; // UpgradeableLoaderState::Program
                state.extend(at.to_bytes());
                let mut code = vec![0; 45]; // UpgradeableLoaderState::ProgramData, of slot 0, nobody may change it
                code[0] = 3;
                code.extend(self.elf());
                vec![
                    (self.id(), account(state, bpf_loader_upgradeable::id(), true)),
                    (at, account(code, bpf_loader_upgradeable::id(), false)),
                ]
            }
        }
    }
    pub fn all() -> Vec<Self> {
        let mut all = vec![];
        for loader in [Loader::V1, Loader::V2, Loader::V3] {
            for sbpf in [Sbpf::V0, Sbpf::V3] {
                for with in [true, false] {
                    for copy in 0..2 {
                        all.push(Program { loader, sbpf, with, copy });
                    }
                }
            }
        }
        all
    }
}

/// What the chain has switched on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Chain {
    /// SIMD-0670
    pub v2: bool,
    /// virtual_address_space_adjustments
    pub adjusted: bool,
    /// account_data_direct_mapping
    pub direct: bool,
}
pub const CHAINS: [Chain; 3] = [
    Chain { v2: true, adjusted: true, direct: true },
    Chain { v2: true, adjusted: true, direct: false },
    Chain { v2: true, adjusted: false, direct: false },
];
impl Chain {
    pub fn before(self) -> Self {
        Chain { v2: false, ..self }
    }
    fn features(&self) -> Vec<Pubkey> {
        let mut set = FeatureSet::all_enabled();
        // the other consensus, which needs other banks; and the feature itself, whether or not this engine knows it
        // the deployment of SBPF v0 stays possible, as it is today
        let old_programs = features::disable_sbpf_v0_v1_v2_deployment::id();
        for id in [features::alpenglow::id(), features::alpenglow_fast_leader_handover::id(), old_programs, FEATURE] {
            set.deactivate(&id);
        }
        if !self.adjusted {
            set.deactivate(&features::virtual_address_space_adjustments::id());
        }
        if !self.direct {
            set.deactivate(&features::account_data_direct_mapping::id());
        }
        let mut ids: Vec<Pubkey> = set.active().keys().copied().collect();
        if self.v2 {
            ids.push(FEATURE);
        }
        ids.sort();
        ids
    }
}

pub struct World {
    pub bank: Arc<Bank>,
    pub forks: Arc<RwLock<BankForks>>,
    pub payer: Pubkey,
}

/// Everything that a transaction leaves behind.
#[derive(Clone, PartialEq, Debug)]
pub struct Receipt {
    /// "Ok(())", or the error
    pub status: String,
    pub units: u64,
    pub logs: Vec<String>,
    pub inner: String,
    pub returned: Option<(Pubkey, Vec<u8>)>,
    /// fees, sizes and number of the loaded accounts, balance of the payer
    pub rest: String,
    /// the accounts that the transaction names, after it
    pub accounts: Vec<(Pubkey, Option<AccountSharedData>)>,
}
impl Receipt {
    pub fn ok(&self) -> bool {
        self.status == "Ok(())"
    }
    #[track_caller]
    pub fn must_be_ok(&self) -> &Self {
        assert!(self.ok(), "{}\n{}", self.status, self.logs.join("\n"));
        self
    }
    /// The error has to contain this text.
    #[track_caller]
    pub fn must_fail(&self, with: &str) -> &Self {
        assert!(!self.ok() && self.status.contains(with), "{} instead of {with}\n{}", self.status, self.logs.join("\n"));
        self
    }
    #[track_caller]
    pub fn must_log(&self, text: &str) -> &Self {
        assert!(self.logs.iter().any(|l| l.contains(text)), "{text} is not in\n{}", self.logs.join("\n"));
        self
    }
    #[track_caller]
    pub fn account(&self, key: &Pubkey) -> &AccountSharedData {
        self.accounts.iter().find(|a| a.0 == *key).expect("not in this transaction").1.as_ref().expect("no such account")
    }
    /// The fields that the programs have logged with `Script::log`, in order.
    pub fn fields(&self) -> Vec<Vec<u8>> {
        self.logs.iter().filter_map(|l| l.strip_prefix("Program data: ")).map(base64).collect()
    }
    pub fn text(&self) -> String {
        let mut o = format!("{} units {} {}\n", self.status, self.units, self.rest);
        self.logs.iter().for_each(|l| writeln!(o, "  {l}").unwrap());
        writeln!(o, "  inner {}\n  returned {:?}", self.inner, self.returned).unwrap();
        for (key, a) in &self.accounts {
            match a {
                None => writeln!(o, "  {key}: none"),
                Some(a) => writeln!(
                    o,
                    "  {key}: {} lamports, owner {}, {} bytes {}, executable {}, rent {}",
                    a.lamports(),
                    a.owner(),
                    a.data().len(),
                    hex(&Sha256::digest(a.data())),
                    a.executable(),
                    a.rent_epoch(),
                ),
            }
            .unwrap();
        }
        o
    }
    pub fn hash(&self) -> String {
        hex(&Sha256::digest(self.text()))[..32].to_string()
    }
}
pub fn hex(x: &[u8]) -> String {
    x.iter().map(|b| format!("{b:02x}")).collect()
}
fn base64(text: &str) -> Vec<u8> {
    let (mut out, mut bits, mut n) = (vec![], 0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => break,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

pub const SLOTS_PER_EPOCH: u64 = 32;

impl World {
    pub fn new(chain: Chain, accounts: Vec<(Pubkey, AccountSharedData)>) -> Self {
        ways::begin();
        let payer = address("payer");
        let leader = SlotLeader { id: address("validator"), vote_address: address("vote") };
        let mut genesis: GenesisConfig = genesis_utils::create_genesis_config_with_leader_ex_no_features(
            1_000_000_000_000_000,
            &payer,
            &leader.id,
            &leader.vote_address,
            &address("stake"),
            None,
            1_000_000_000,
            1_000_000_000,
            FeeRateGovernor::new(5000, 0),
            Rent::default(),
            ClusterType::Development,
            accounts,
        );
        genesis.creation_time = 1_700_000_000;
        genesis.epoch_schedule = EpochSchedule::custom(SLOTS_PER_EPOCH, SLOTS_PER_EPOCH, false);
        for id in chain.features() {
            genesis_utils::activate_feature(&mut genesis, id);
        }
        for program in Program::all() {
            genesis.accounts.extend(program.accounts());
        }
        let first = Bank::new_from_genesis(
            &genesis,
            Default::default(),
            vec![],
            None,
            solana_runtime_accounts_config(),
            None,
            Some(leader),
            Arc::default(),
            None,
            None,
        );
        let (bank, forks) = first.wrap_with_bank_forks_for_tests();
        let mut world = World { bank, forks, payer };
        // a program can be used one slot after its deployment
        world.next(1);
        world
    }
    /// The ticks to the end of the slot, the same ones each time.
    fn ticks(&self) {
        if self.bank.is_frozen() {
            return;
        }
        let before = self.bank.last_blockhash();
        for i in 0.. {
            if self.bank.last_blockhash() != before {
                break;
            }
            let hash = Sha256::digest(format!("slot {} tick {i}", self.bank.slot()));
            self.bank.register_tick_for_test(&solana_hash::Hash::new_from_array(hash.into()));
        }
    }
    /// The next bank, so many slots later.
    pub fn next(&mut self, slots: u64) {
        self.ticks();
        let slot = self.bank.slot() + slots;
        self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), *self.bank.leader(), slot);
        if self.bank.transaction_count() == 0 {
            ways::follow(&self.bank);
        }
    }
    pub fn store(&self, key: &Pubkey, account: &AccountSharedData) {
        self.bank.store_account(key, account);
    }
    pub fn transaction(&self, instructions: &[Instruction], units: u32) -> Transaction {
        let mut all = vec![ComputeBudgetInstruction::set_compute_unit_limit(units), ComputeBudgetInstruction::request_heap_frame(256 << 10)];
        all.extend_from_slice(instructions);
        let mut tx = Transaction::new_unsigned(Message::new(&all, Some(&self.payer)));
        tx.message.recent_blockhash = self.bank.last_blockhash();
        tx
    }
    pub fn run(&self, instructions: &[Instruction]) -> Receipt {
        self.run_with(instructions, 1_400_000)
    }
    pub fn run_with(&self, instructions: &[Instruction], units: u32) -> Receipt {
        self.execute(vec![self.transaction(instructions, units)]).pop().unwrap()
    }
    pub fn execute(&self, transactions: Vec<Transaction>) -> Vec<Receipt> {
        let keys: Vec<Vec<Pubkey>> = transactions.iter().map(|t| t.message.account_keys.clone()).collect();
        let batch = self.bank.prepare_batch_for_tests(transactions);
        let recording = ExecutionRecordingConfig {
            enable_cpi_recording: true,
            enable_log_recording: true,
            enable_return_data_recording: true,
            enable_transaction_balance_recording: false,
        };
        let (results, _) = self.bank.load_execute_and_commit_transactions(&batch, recording, &mut Default::default(), None);
        drop(batch);
        results
            .into_iter()
            .zip(keys)
            .map(|(result, keys)| {
                let accounts = keys.iter().map(|k| (*k, self.bank.get_account(k))).collect();
                match result {
                    Err(e) => Receipt {
                        status: format!("not committed: {e:?}"),
                        units: 0,
                        logs: vec![],
                        inner: String::new(),
                        returned: None,
                        rest: String::new(),
                        accounts,
                    },
                    Ok(done) => Receipt {
                        status: format!("{:?}", done.status),
                        units: done.executed_units,
                        logs: done.log_messages.unwrap(),
                        inner: format!("{:?}", done.inner_instructions.unwrap()),
                        returned: done.return_data.map(|r| (r.program_id, r.data)),
                        rest: format!("{:?} {:?} {:?}", done.fee_details, done.loaded_account_stats, done.fee_payer_post_balance),
                        accounts,
                    },
                }
            })
            .collect()
    }
    /// The state hash of this bank, which can take no more transactions then.
    pub fn close(&self) -> String {
        self.ticks();
        self.bank.freeze();
        self.bank.hash().to_string()
    }
}
fn solana_runtime_accounts_config() -> solana_accounts_db::accounts_db::AccountsDbConfig {
    solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING
}

pub fn account(lamports: u64, data: Vec<u8>, owner: Pubkey) -> AccountSharedData {
    AccountSharedData::from(Account { lamports, data, owner, executable: false, rent_epoch: u64::MAX })
}
pub fn wallet(lamports: u64) -> AccountSharedData {
    account(lamports, vec![], system_program::id())
}
pub fn instruction(program: Program, accounts: Vec<AccountMeta>, data: Vec<u8>) -> Instruction {
    Instruction { program_id: program.id(), accounts, data }
}
/// writable
pub fn w(key: Pubkey) -> AccountMeta {
    AccountMeta::new(key, false)
}
/// writable signer
pub fn ws(key: Pubkey) -> AccountMeta {
    AccountMeta::new(key, true)
}
/// readonly
pub fn r(key: Pubkey) -> AccountMeta {
    AccountMeta::new_readonly(key, false)
}
/// readonly signer
pub fn rs(key: Pubkey) -> AccountMeta {
    AccountMeta::new_readonly(key, true)
}
