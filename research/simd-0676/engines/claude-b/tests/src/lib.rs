//! Chains of blocks on a bank, for SIMD-0676 (On-Chain Epoch Stakes).
//!
//! [`Chain`] makes one block after the other. After each of them it compares every account that the text speaks about with what has to be there:
//! the data of each published snapshot, made from the accounts of the block before by [`model`]; its balance; which ones are closed; that nothing
//! else appears; and that the capitalization is the sum of all accounts. So every test of this crate checks all of that in every block, whatever
//! else it is about.
//!
//! The crate uses nothing that SIMD-0676 has brought to the engine (but for tests/format.rs), so it also compiles with the engine as it was.

pub mod model;

use {
    agave_feature_set::FEATURE_NAMES,
    agave_snapshots::{
        SnapshotArchiveKind, SnapshotKind,
        snapshot_archive_info::{FullSnapshotArchiveInfo, IncrementalSnapshotArchiveInfo},
        snapshot_config::SnapshotConfig,
    },
    solana_account::{Account, AccountSharedData, ReadableAccount, WritableAccount},
    solana_bls_signatures::keypair::Keypair as BlsKeypair,
    solana_clock::{Epoch, Slot},
    solana_cluster_type::ClusterType,
    solana_epoch_schedule::EpochSchedule,
    solana_feature_gate_interface::{self as feature, Feature},
    solana_fee_calculator::FeeRateGovernor,
    solana_genesis_config::GenesisConfig,
    solana_hash::Hash,
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_message::Message,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::{
        bank::{Bank, test_utils::goto_end_of_slot},
        bank_forks::BankForks,
        genesis_utils::{activate_alpenglow_at_genesis, activate_feature, create_genesis_config_with_leader_ex_no_features},
        runtime_config::RuntimeConfig,
        snapshot_bank_utils::{bank_from_snapshot_archives, bank_from_snapshot_dir, bank_to_full_snapshot_archive, bank_to_incremental_snapshot_archive},
        snapshot_package::SnapshotPackage,
        snapshot_utils::{BankSnapshotInfo, mark_bank_snapshot_as_loadable, serialize_snapshot},
    },
    solana_runtime_transaction::runtime_transaction::RuntimeTransaction,
    solana_sdk_ids::{stake, system_program, sysvar, vote},
    solana_signer::Signer,
    solana_stake_interface::{
        stake_history::StakeHistory,
        state::{Authorized, Delegation, Lockup, Meta, Stake, StakeStateV2},
    },
    solana_svm::transaction_processor::ExecutionRecordingConfig,
    solana_svm_timings::ExecuteTimings,
    solana_transaction::Transaction,
    solana_transaction_error::TransactionError,
    solana_vote_interface::state::{VoteState1_14_11, VoteStateV4, VoteStateVersions},
    std::{
        collections::BTreeMap,
        sync::{Arc, RwLock},
    },
};

pub const SOL: u64 = 1_000_000_000;
/// Slots of an epoch, unless a test wants something else
pub const SLOTS: u64 = 32;

/// On-chain epoch stakes. Written out, because the engine before the change doesn't know it.
pub fn simd_0676() -> Pubkey {
    "2cuCgLgm8oGdMYMJquJQrCqPNCvsipCPibgAXWHuFLuR".parse().unwrap()
}

/// The same key each time
pub fn keypair(name: &str) -> Keypair {
    Keypair::new_from_array(solana_sha256_hasher::hash(name.as_bytes()).to_bytes())
}
pub fn key(name: &str) -> Pubkey {
    keypair(name).pubkey()
}
pub fn bls_key(name: &str) -> [u8; 48] {
    BlsKeypair::derive_from_signer(&keypair(name), b"alpenglow").unwrap().public.to_bytes_compressed()
}

/// One validator of the genesis block
#[derive(Clone, Debug)]
pub struct Validator {
    pub vote: Pubkey,
    /// what is staked to it
    pub stake: u64,
    pub lamports: u64,
    pub state: VoteStateV4,
    /// the format of its vote account: 4, 3 or 1 (for 1.14.11)
    pub format: u8,
}
impl Validator {
    pub fn new(i: usize, stake: u64) -> Self {
        let name = |what: &str| format!("{what} {i}");
        let (vote, node) = (key(&name("vote")), key(&name("node")));
        let mut state = VoteStateV4 {
            node_pubkey: node,
            authorized_withdrawer: key(&name("withdrawer")),
            inflation_rewards_collector: vote,
            block_revenue_collector: node,
            inflation_rewards_commission_bps: 500,
            block_revenue_commission_bps: 10_000,
            bls_pubkey_compressed: Some(bls_key(&name("bls"))),
            ..VoteStateV4::default()
        };
        state.authorized_voters.insert(0, key(&name("voter")));
        Self { vote, stake, lamports: 1_000 * SOL, state, format: 4 }
    }
    /// Changes its vote state.
    pub fn with(mut self, f: impl FnOnce(&mut VoteStateV4)) -> Self {
        f(&mut self.state);
        self
    }
    pub fn account(&self) -> AccountSharedData {
        let s = self.state.clone();
        let versions = match self.format {
            4 => VoteStateVersions::new_v4(s),
            3 => {
                let v3 = solana_vote_interface::state::VoteStateV3 {
                    node_pubkey: s.node_pubkey,
                    authorized_withdrawer: s.authorized_withdrawer,
                    commission: (s.inflation_rewards_commission_bps / 100) as u8,
                    authorized_voters: s.authorized_voters,
                    epoch_credits: s.epoch_credits,
                    ..Default::default()
                };
                VoteStateVersions::V3(Box::new(v3))
            }
            1 => {
                let old = VoteState1_14_11 {
                    node_pubkey: s.node_pubkey,
                    authorized_withdrawer: s.authorized_withdrawer,
                    commission: (s.inflation_rewards_commission_bps / 100) as u8,
                    authorized_voters: s.authorized_voters,
                    epoch_credits: s.epoch_credits,
                    ..Default::default()
                };
                VoteStateVersions::V1_14_11(Box::new(old))
            }
            other => panic!("format {other}"),
        };
        let size = if self.format == 1 { 3731 } else { 3762 };
        let mut data = bincode::serialize(&versions).unwrap();
        assert!(data.len() <= size);
        data.resize(size, 0);
        let mut account = AccountSharedData::new(self.lamports, 0, &vote::id());
        account.set_data_from_slice(&data);
        account
    }
}
/// A stake account that is fully active from the start of the chain
pub fn stake_account(voter: &Pubkey, stake: u64) -> AccountSharedData {
    stake_account_since(voter, stake, u64::MAX)
}
// one field of `Meta` has no meaning any more, but it is still in the account
#[allow(deprecated)]
pub fn stake_account_since(voter: &Pubkey, lamports: u64, activation: Epoch) -> AccountSharedData {
    let reserve = Rent::default().minimum_balance(StakeStateV2::size_of());
    let staker = key("staker");
    let state = StakeStateV2::Stake(
        Meta { rent_exempt_reserve: reserve, authorized: Authorized { staker, withdrawer: staker }, lockup: Lockup::default() },
        Stake { delegation: Delegation::new(voter, lamports, activation), credits_observed: 0 },
        Default::default(),
    );
    let mut account = AccountSharedData::new(reserve + lamports, StakeStateV2::size_of(), &stake::id());
    let bytes = bincode::serialize(&state).unwrap();
    account.data_as_mut_slice()[..bytes.len()].copy_from_slice(&bytes);
    account
}

/// How a chain starts
#[derive(Clone)]
pub struct Start {
    pub validators: Vec<Validator>,
    pub schedule: EpochSchedule,
    pub rent: Rent,
    /// features that are never active
    pub without: Vec<Pubkey>,
    /// SIMD-0676 from the genesis block on
    pub published_from_genesis: bool,
    pub alpenglow: bool,
    pub accounts: Vec<(Pubkey, AccountSharedData)>,
}
impl Default for Start {
    fn default() -> Self {
        Self {
            validators: (0..5).map(|i| Validator::new(i, (i as u64 + 1) * 1_000 * SOL)).collect(),
            schedule: EpochSchedule::custom(SLOTS, SLOTS, false),
            rent: Rent::default(),
            without: vec![],
            published_from_genesis: true,
            alpenglow: true,
            accounts: vec![],
        }
    }
}
impl Start {
    pub fn never() -> Self {
        Self { published_from_genesis: false, ..Self::default() }
    }
    pub fn genesis(&self) -> GenesisConfig {
        let first = &self.validators[0];
        let mut genesis = create_genesis_config_with_leader_ex_no_features(
            500_000_000 * SOL,
            &key("payer"),
            &first.state.node_pubkey,
            &first.vote,
            &key("first stake"),
            first.state.bls_pubkey_compressed,
            1_000 * SOL,
            1_000 * SOL,
            FeeRateGovernor::new(5_000, 0),
            self.rent.clone(),
            ClusterType::Development,
            vec![],
        );
        genesis.creation_time = 1_700_000_000;
        genesis.epoch_schedule = self.schedule.clone();
        genesis.accounts.remove(&key("first stake"));
        for (i, v) in self.validators.iter().enumerate() {
            genesis.accounts.insert(v.vote, v.account().into());
            genesis.accounts.insert(key(&format!("stake {i}")), stake_account(&v.vote, v.stake).into());
            genesis.accounts.insert(v.state.node_pubkey, Account::new(1_000 * SOL, 0, &system_program::id()));
        }
        // from here the tests take lamports for what they store, so that the capitalization stays right
        genesis.accounts.insert(key("bag"), Account::new(50_000_000 * SOL, 0, &system_program::id()));
        for (key, account) in &self.accounts {
            genesis.accounts.insert(*key, account.clone().into());
        }
        let alpenglow = agave_feature_set::alpenglow::id();
        let mut features: Vec<Pubkey> = FEATURE_NAMES.keys().copied().collect();
        features.sort();
        for id in features {
            if id != alpenglow && id != simd_0676() && !self.without.contains(&id) {
                activate_feature(&mut genesis, id);
            }
        }
        if self.alpenglow {
            activate_alpenglow_at_genesis(&mut genesis);
        }
        if self.published_from_genesis {
            activate_feature(&mut genesis, simd_0676());
        }
        genesis
    }
}

/// What is at the address of one epoch
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum There {
    Published { lamports: u64, data: Vec<u8> },
    /// lamports that somebody has sent there, without a snapshot
    Placeholder(u64),
    /// It belongs to the owner of the snapshots, but the runtime has not published it. Only a genesis block or a strange snapshot has that.
    Stray { lamports: u64, data: Vec<u8> },
}

pub struct Chain {
    pub genesis: GenesisConfig,
    pub forks: Arc<RwLock<BankForks>>,
    pub bank: Arc<Bank>,
    pub payer: Keypair,
    /// what has to be at the address of each epoch, nothing if it isn't in here
    pub there: BTreeMap<Epoch, There>,
    /// the epoch of the first snapshot, `A` in the text
    pub activation: Option<Epoch>,
    /// does the model know what to expect? Not if the test has put something else there
    pub checked: bool,
    /// what transactions have paid in this block: it isn't on any account until the block ends
    fees: u64,
    number: u32,
    dirs: Vec<tempfile::TempDir>,
}

impl Chain {
    pub fn new(start: &Start) -> Self {
        Self::start(start, true)
    }
    /// For a chain with something in it that the model doesn't know
    pub fn new_unchecked(start: &Start) -> Self {
        Self::start(start, false)
    }
    fn start(start: &Start, checked: bool) -> Self {
        ways();
        let genesis = start.genesis();
        let (bank, forks) = Bank::new_for_tests(&genesis).wrap_with_bank_forks_for_tests();
        let mut chain = Self {
            genesis,
            forks,
            bank,
            payer: keypair("payer"),
            there: BTreeMap::new(),
            activation: start.published_from_genesis.then_some(0),
            checked,
            fees: 0,
            number: 0,
            dirs: vec![],
        };
        for (key, account) in &start.accounts {
            let epoch = (0..100).find(|e| model::address(*e) == *key);
            if let Some(epoch) = epoch
                && *account.owner() == model::owner()
            {
                chain.there.insert(epoch, There::Stray { lamports: account.lamports(), data: account.data().to_vec() });
            }
        }
        if start.published_from_genesis && checked {
            let accounts: BTreeMap<_, _> = chain.genesis.accounts.iter().map(|(k, a)| (*k, AccountSharedData::from(a.clone()))).collect();
            chain.publish(&accounts);
        }
        chain.check();
        chain
    }
    pub fn slot(&self) -> Slot {
        self.bank.slot()
    }
    pub fn epoch(&self) -> Epoch {
        self.bank.epoch()
    }
    pub fn first_slot(&self, epoch: Epoch) -> Slot {
        self.bank.epoch_schedule().get_first_slot_in_epoch(epoch)
    }
    pub fn is_active(&self) -> bool {
        self.bank.feature_set.is_active(&simd_0676())
    }
    pub fn account(&self, key: &Pubkey) -> AccountSharedData {
        self.bank.get_account(key).unwrap_or_default()
    }
    /// Everything that exists now
    pub fn accounts(&self) -> BTreeMap<Pubkey, AccountSharedData> {
        all_accounts(&self.bank)
    }

    /// The next block, in that slot.
    pub fn go_to(&mut self, slot: Slot) {
        self.end();
        self.fees = 0;
        let parent = self.bank.clone();
        let leader = *parent.leader();
        self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, parent.clone(), leader, slot);
        if self.epoch() > parent.epoch() {
            self.boundary(&all_accounts(&parent));
        }
        self.check();
    }
    /// What the text says about the first block of an epoch: publish, fund, close.
    fn boundary(&mut self, before: &BTreeMap<Pubkey, AccountSharedData>) {
        if !self.is_active() || !self.checked {
            return;
        }
        self.publish(before);
        let epoch = self.epoch();
        // max(A, E.saturating_sub(7)) <= snapshot_epoch: whatever is below and has the owner of the snapshots goes
        let oldest = epoch.saturating_sub(7).max(*self.activation.get_or_insert(epoch));
        self.there.retain(|e, there| *e >= oldest || matches!(there, There::Placeholder(_)));
    }
    fn publish(&mut self, before: &BTreeMap<Pubkey, AccountSharedData>) {
        let history: StakeHistory = bincode::deserialize(self.account(&sysvar::stake_history::id()).data()).unwrap_or_default();
        let epoch = self.epoch();
        let rent = self.bank.get_minimum_balance_for_rent_exemption(VoteStateV4::size_of());
        let ticket = self.bank.minimum_vote_account_balance_for_vat() - rent;
        let admitted = model::admitted(before, epoch, &history, rent, ticket);
        let data = model::data(epoch, admitted);
        let per_byte = self.bank.rent_collector().rent.lamports_per_byte;
        let existing = match self.there.get(&epoch) {
            Some(There::Placeholder(lamports) | There::Stray { lamports, .. }) => *lamports,
            None => 0,
            Some(x) => panic!("{x:?} was there before epoch {epoch}"),
        };
        let lamports = existing.max(model::rent(per_byte, data.len()));
        self.there.insert(epoch, There::Published { lamports, data });
    }
    /// Compares the bank with `there`, for all epochs until now and some after them.
    pub fn check(&self) {
        if !self.checked {
            return;
        }
        for epoch in 0..self.epoch() + 4 {
            let account = self.bank.get_account(&model::address(epoch)).filter(|a| a.lamports() > 0);
            let who = format!("slot {}, epoch_stakes({epoch})", self.slot());
            match (self.there.get(&epoch), account) {
                (None, None) => {}
                (None, Some(a)) => panic!("{who}: {} lamports that should not be there, owner {}", a.lamports(), a.owner()),
                (Some(there), None) => panic!("{who} is missing: {there:?}"),
                (Some(There::Placeholder(lamports)), Some(a)) => {
                    assert_eq!((a.lamports(), *a.owner(), a.data().len()), (*lamports, system_program::id(), 0), "{who}");
                }
                (Some(There::Published { lamports, data } | There::Stray { lamports, data }), Some(a)) => {
                    assert_eq!(*a.owner(), model::owner(), "{who}");
                    assert!(!a.executable());
                    if a.data() != data {
                        let at = a.data().iter().zip(data).position(|(x, y)| x != y);
                        panic!("{who}: {} bytes instead of {}, the first difference at {at:?}", a.data().len(), data.len());
                    }
                    assert_eq!(a.lamports(), *lamports, "{who}");
                }
            }
        }
        assert!(self.bank.get_account(&model::owner()).is_none_or(|a| *a.owner() == system_program::id() && a.data().is_empty()));
        self.check_capitalization();
    }
    pub fn check_capitalization(&self) {
        let fees = if self.bank.is_frozen() { 0 } else { self.fees };
        assert_eq!(self.bank.capitalization(), self.bank.calculate_capitalization_for_tests() + fees, "capitalization in slot {}", self.slot());
    }
    /// The next block is the one after this.
    pub fn next(&mut self) {
        self.go_to(self.slot() + 1);
    }
    /// One block after the other until the first of that epoch.
    pub fn walk_to(&mut self, epoch: Epoch) {
        while self.epoch() < epoch {
            self.next();
        }
    }
    /// A few blocks of this epoch, then the first slot of `epoch`. Blocks aren't the same as slots: there are far fewer.
    pub fn stride_to(&mut self, epoch: Epoch) {
        while self.epoch() < epoch {
            // long enough for the payment of the rewards
            for _ in 0..3 {
                self.next();
            }
            self.go_to(self.first_slot(self.epoch() + 1));
        }
    }

    /// Puts an account there as if transactions had done it. The lamports come from a bag.
    pub fn store(&self, key: &Pubkey, account: &AccountSharedData) {
        store(&self.bank, key, account);
    }
    /// Changes a vote account.
    pub fn vote(&self, vote: &Pubkey, f: impl FnOnce(&mut VoteStateV4)) {
        let mut account = self.account(vote);
        let mut state = model::read_vote(&account);
        f(&mut state);
        model::write_vote(&mut account, state);
        self.store(vote, &account);
    }
    /// The vote account has earned something in this epoch: what footers do with the votes of a block.
    pub fn earn(&self, vote: &Pubkey, lamports: u64) {
        let epoch = self.epoch();
        self.vote(vote, |state| earn(state, epoch, lamports));
    }
    /// The chain turns this feature on with the next epoch.
    pub fn order(&self, id: &Pubkey) {
        let lamports = Rent::default().minimum_balance(Feature::size_of());
        self.store(id, &feature::create_account(&Feature { activated_at: None }, lamports));
    }

    /// One transaction. It pays 5000 lamports for each signature.
    pub fn run(&mut self, instructions: &[Instruction], signers: &[&Keypair]) -> Result<(), TransactionError> {
        self.run_with_logs(instructions, signers).0
    }
    pub fn run_with_logs(&mut self, instructions: &[Instruction], signers: &[&Keypair]) -> (Result<(), TransactionError>, Vec<String>) {
        self.number += 1;
        // nothing but another signature each time
        let mut all = vec![solana_system_interface::instruction::transfer(&self.payer.pubkey(), &self.payer.pubkey(), self.number.into())];
        all.extend_from_slice(instructions);
        let signers: Vec<&Keypair> = [&self.payer].into_iter().chain(signers.iter().copied()).collect();
        let message = Message::new(&all, Some(&self.payer.pubkey()));
        let tx = Transaction::new(&signers, message, self.bank.last_blockhash());
        let tx = RuntimeTransaction::from_transaction_for_tests(tx);
        let batch = self.bank.prepare_unlocked_batch_from_single_tx(&tx);
        let recording = ExecutionRecordingConfig {
            enable_cpi_recording: false,
            enable_log_recording: true,
            enable_return_data_recording: false,
            enable_transaction_balance_recording: false,
        };
        let (mut results, _) = self.bank.load_execute_and_commit_transactions(&batch, recording, &mut ExecuteTimings::default(), Some(10_000));
        match results.pop().unwrap() {
            Ok(x) => {
                self.fees += x.fee_details.total_fee();
                (x.status, x.log_messages.unwrap_or_default())
            }
            Err(e) => (Err(e), vec![]),
        }
    }
    /// Somebody sends lamports to the address of that epoch.
    pub fn send(&mut self, epoch: Epoch, lamports: u64) -> Result<(), TransactionError> {
        let to = model::address(epoch);
        let transfer = solana_system_interface::instruction::transfer(&self.payer.pubkey(), &to, lamports);
        self.run(&[transfer], &[])?;
        match self.there.entry(epoch).or_insert(There::Placeholder(0)) {
            There::Published { lamports: l, .. } | There::Placeholder(l) | There::Stray { lamports: l, .. } => *l += lamports,
        }
        self.check();
        Ok(())
    }

    fn end(&self) {
        if !self.bank.is_frozen() {
            goto_end_of_slot(self.bank.clone());
        }
    }
    /// The hash of the state after this block. Nothing can run in it any more.
    pub fn close(&self) -> Hash {
        self.end();
        self.bank.hash()
    }
    /// The same chain until now; from here on it can go another way, over other slots.
    pub fn fork(&self) -> Self {
        self.with_bank(self.bank.clone(), self.forks.clone(), vec![])
    }
    fn with_bank(&self, bank: Arc<Bank>, forks: Arc<RwLock<BankForks>>, dirs: Vec<tempfile::TempDir>) -> Self {
        Self {
            genesis: self.genesis.clone(),
            forks,
            bank,
            payer: self.payer.insecure_clone(),
            there: self.there.clone(),
            activation: self.activation,
            checked: self.checked,
            fees: if self.bank.is_frozen() { 0 } else { self.fees },
            number: self.number,
            dirs,
        }
    }

    // ---- programs

    /// Puts a program there as if it had been deployed in the slot before.
    pub fn program(&self, id: &Pubkey, elf: &[u8]) {
        use solana_loader_v3_interface::{get_program_data_address, state::UpgradeableLoaderState as State};
        let data = get_program_data_address(id);
        for (at, state, head, rest) in [
            (*id, State::Program { programdata_address: data }, State::size_of_program(), &[][..]),
            (data, State::ProgramData { slot: 0, upgrade_authority_address: None }, State::size_of_programdata_metadata(), elf),
        ] {
            let mut bytes = bincode::serialize(&state).unwrap();
            bytes.resize(head, 0);
            bytes.extend_from_slice(rest);
            let mut account = AccountSharedData::new(Rent::default().minimum_balance(bytes.len()), 0, &solana_sdk_ids::bpf_loader_upgradeable::id());
            account.set_data_from_slice(&bytes);
            account.set_executable(at == *id);
            self.store(&at, &account);
        }
    }

    // ---- snapshots

    pub fn config(&mut self) -> SnapshotConfig {
        let dir = folder();
        let sub = |name: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(&path).unwrap();
            path
        };
        let config = SnapshotConfig {
            full_snapshot_archives_dir: sub("full"),
            incremental_snapshot_archives_dir: sub("incremental"),
            bank_snapshots_dir: sub("bank"),
            ..SnapshotConfig::default()
        };
        self.dirs.push(dir);
        config
    }
    /// A snapshot of this block
    pub fn full(&mut self) -> (SnapshotConfig, FullSnapshotArchiveInfo) {
        let config = self.config();
        let info = self.full_in(&config);
        (config, info)
    }
    pub fn full_in(&mut self, config: &SnapshotConfig) -> FullSnapshotArchiveInfo {
        self.end();
        Bank::calculate_and_set_block_id_for_dcou(&self.bank);
        let _guard = one_at_a_time();
        bank_to_full_snapshot_archive(config, &self.bank).unwrap()
    }
    pub fn incremental_in(&mut self, config: &SnapshotConfig, base: Slot) -> IncrementalSnapshotArchiveInfo {
        self.end();
        Bank::calculate_and_set_block_id_for_dcou(&self.bank);
        let _guard = one_at_a_time();
        bank_to_incremental_snapshot_archive(config, &self.bank, base).unwrap()
    }
    /// The chain of a validator that starts from these snapshots, or why it refuses them. A refusal by panic counts as well.
    pub fn load(
        &self,
        config: &SnapshotConfig,
        full: &FullSnapshotArchiveInfo,
        incremental: Option<&IncrementalSnapshotArchiveInfo>,
    ) -> Result<Chain, String> {
        self.load_and(config, full, incremental, |_| {})
    }
    /// The same, and the test changes the bank before anybody uses it.
    pub fn load_and(
        &self,
        config: &SnapshotConfig,
        full: &FullSnapshotArchiveInfo,
        incremental: Option<&IncrementalSnapshotArchiveInfo>,
        change: impl FnOnce(&mut Bank),
    ) -> Result<Chain, String> {
        self.load_archives(config, full, incremental, None, change)
    }
    /// The same with the option that only loads so many slots, the oldest ones. It also turns off the comparison of hash and capitalization.
    pub fn load_limited(
        &self,
        config: &SnapshotConfig,
        full: &FullSnapshotArchiveInfo,
        incremental: Option<&IncrementalSnapshotArchiveInfo>,
        limit: usize,
    ) -> Result<Chain, String> {
        self.load_archives(config, full, incremental, Some(limit), |_| {})
    }
    fn load_archives(
        &self,
        config: &SnapshotConfig,
        full: &FullSnapshotArchiveInfo,
        incremental: Option<&IncrementalSnapshotArchiveInfo>,
        limit: Option<usize>,
        change: impl FnOnce(&mut Bank),
    ) -> Result<Chain, String> {
        let dir = folder();
        let accounts = dir.path().join("accounts");
        let snapshot = dir.path().join("accounts/snapshot");
        let run = accounts.join("run");
        std::fs::create_dir_all(&snapshot).unwrap();
        std::fs::create_dir_all(&run).unwrap();
        let load = || {
            bank_from_snapshot_archives(
                &[run],
                full,
                incremental,
                config,
                &self.genesis,
                &RuntimeConfig::default(),
                None,
                Some(*self.bank.leader()),
                limit,
                false,
                solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
                None,
                Arc::default(),
            )
        };
        self.started(dir, load, change)
    }
    /// A validator that stops after this block and starts again from the folder it has left, without an archive. Both use the same files, so this
    /// chain can't go on.
    pub fn load_folder(&mut self, limit: Option<usize>) -> Result<Chain, String> {
        self.end();
        Bank::calculate_and_set_block_id_for_dcou(&self.bank);
        let bank = &self.bank;
        bank.squash();
        bank.rehash();
        bank.force_flush_accounts_cache();
        let dir = folder();
        let package = SnapshotPackage::new(
            SnapshotKind::Archive(SnapshotArchiveKind::Full),
            bank,
            bank.get_snapshot_storages(None),
            bank.status_cache.read().unwrap().root_slot_deltas(),
        );
        let guard = one_at_a_time();
        let info = serialize_snapshot(
            dir.path(),
            SnapshotConfig::default().snapshot_version,
            package.bank_snapshot_package,
            &package.snapshot_storages,
            true,
            &package.startup_hints,
            &Default::default(),
        )
        .unwrap();
        drop(guard);
        mark_bank_snapshot_as_loadable(&info.snapshot_dir).unwrap();
        let info = BankSnapshotInfo::new_from_dir(dir.path(), bank.slot()).unwrap();
        let load = || {
            bank_from_snapshot_dir(
                &bank.rc.accounts.accounts_db.paths,
                &info,
                &self.genesis,
                &RuntimeConfig::default(),
                None,
                Some(*bank.leader()),
                limit,
                false,
                solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
                None,
                Arc::default(),
            )
        };
        self.started(dir, load, |_| {})
    }
    fn started(
        &self,
        dir: tempfile::TempDir,
        load: impl FnOnce() -> agave_snapshots::Result<Bank>,
        change: impl FnOnce(&mut Bank),
    ) -> Result<Chain, String> {
        let guard = one_at_a_time();
        let mut bank = std::panic::catch_unwind(std::panic::AssertUnwindSafe(load))
            .map_err(|panic| {
                let text = panic.downcast_ref::<String>().cloned().or(panic.downcast_ref::<&str>().map(|s| s.to_string()));
                format!("panic: {}", text.unwrap_or_default())
            })?
            .map_err(|e| e.to_string())?;
        drop(guard);
        change(&mut bank);
        let (bank, forks) = bank.wrap_with_bank_forks_for_tests();
        let chain = self.with_bank(bank, forks, vec![dir]);
        chain.check();
        Ok(chain)
    }
}

/// Appends to the history of rewards like the runtime does with the votes of a block.
pub fn earn(state: &mut VoteStateV4, epoch: Epoch, lamports: u64) {
    match state.epoch_credits.last().copied() {
        Some((e, credits, previous)) if e == epoch => *state.epoch_credits.last_mut().unwrap() = (e, credits + lamports, previous),
        last => {
            let credits = last.map_or(0, |l| l.1);
            state.epoch_credits.push((epoch, credits + lamports, credits));
            if state.epoch_credits.len() > 64 {
                state.epoch_credits.remove(0);
            }
        }
    }
}

/// A folder for snapshots, in the build output, so that nothing is left in the repository if a test is stopped
fn folder() -> tempfile::TempDir {
    let parent = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/snapshots");
    std::fs::create_dir_all(&parent).unwrap();
    tempfile::tempdir_in(parent).unwrap()
}
/// Snapshots are read and written with locked memory, of which a process gets little: one after the other.
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn all_accounts(bank: &Bank) -> BTreeMap<Pubkey, AccountSharedData> {
    let mut all = BTreeMap::new();
    bank.rc
        .accounts
        .scan_all(&bank.ancestors, bank.bank_id(), |found| {
            if let Some((key, account, _)) = found
                && account.lamports() > 0
            {
                all.insert(*key, account);
            }
        })
        .unwrap();
    all
}
pub fn store(bank: &Bank, at: &Pubkey, account: &AccountSharedData) {
    let bag = key("bag");
    let old = bank.get_balance(at);
    let mut rest = bank.get_account(&bag).unwrap();
    rest.set_lamports(rest.lamports() + old - account.lamports());
    bank.store_account(&bag, &rest);
    bank.store_account(at, account);
}

/// The ways of the engine to run a transaction: STAKES_WAY=flat is the one with tables of its own, with every record compared with the bank
/// before use. RSX_VOTES (read by the engine itself) is the sum of what it keeps in memory for vote accounts, hashes and sysvars.
pub fn ways() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("STAKES_LOG").is_some() {
            return;
        }
        rsflat::set(match std::env::var("STAKES_WAY").as_deref() {
            Err(_) | Ok("stock") => 0,
            Ok("flat") => rsflat::TABLE | rsflat::CONTEXT | rsflat::COMMIT | rsflat::INHERIT | rsflat::KEYS | rsflat::STATUS | rsflat::SHADOW,
            Ok(x) => panic!("STAKES_WAY={x}"),
        });
    });
}
