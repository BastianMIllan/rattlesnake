// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! A chain with the programs of the tests, and how its blocks run: one transaction after the other as in ../../replay/src/engine.rs, or on several
//! threads with ../../replay/src/stream.rs.

use {
    crate::{
        ids,
        stream::{Next, Results, Settings, Stream, View, Writes},
    },
    agave_feature_set::{FEATURE_NAMES, FeatureSet},
    bytes::Bytes,
    solana_account::{Account, AccountSharedData, ReadableAccount},
    solana_accounts_db::accounts_db::ACCOUNTS_DB_CONFIG_FOR_TESTING,
    solana_cluster_type::ClusterType,
    solana_epoch_schedule::EpochSchedule,
    solana_fee_calculator::FeeRateGovernor,
    solana_genesis_config::GenesisConfig,
    solana_hash::Hash,
    solana_keypair::Keypair,
    solana_leader_schedule::SlotLeader,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::{
        bank::Bank,
        bank_forks::BankForks,
        genesis_utils::{activate_feature, create_genesis_config_with_leader_ex_no_features},
        runtime_config::RuntimeConfig,
    },
    solana_runtime_transaction::runtime_transaction::ReplayTransaction as Tx,
    solana_sdk_ids::{address_lookup_table, bpf_loader, bpf_loader_deprecated, bpf_loader_upgradeable, system_program},
    solana_signer::Signer,
    solana_svm::{transaction_commit_result::TransactionCommitResult, transaction_processor::ExecutionRecordingConfig},
    solana_svm_timings::ExecuteTimings,
    solana_transaction::TransactionVerificationMode,
    solana_transaction_error::TransactionError,
    std::sync::{Arc, Mutex, RwLock},
};

const V0: &[u8] = include_bytes!("../program/robot_v0.so");
const V3: &[u8] = include_bytes!("../program/robot_v3.so");

fn key(kind: u8, i: u8) -> Pubkey {
    let mut k = [kind; 32];
    k[0] = 9;
    k[1] = i;
    k.into()
}
/// Ten programs that can all call each other. Both versions of the machine code, both loaders with ABIv1.
pub fn robot(i: u8) -> Pubkey {
    assert!(i < 10);
    key(1, i)
}
/// the same with the loader v1: another way to hand over the accounts
pub fn old() -> Pubkey {
    key(2, 0)
}
/// 256 bytes that belong to robot `i`
pub fn data(i: u8) -> Pubkey {
    key(3, i)
}
/// an account that does not exist
pub fn nobody(i: u8) -> Pubkey {
    key(4, i)
}
pub fn table() -> Pubkey {
    key(5, 0)
}
/// the addresses in the table
pub fn listed(i: u8) -> Pubkey {
    key(6, i)
}
pub fn payer(i: usize) -> Keypair {
    Keypair::new_from_array([100 + i as u8; 32])
}
pub const PAYERS: usize = 6;

/// what else is active
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rest {
    /// everything that this version knows, but Alpenglow
    All,
    /// without SIMD-0449, the slice of account pointers
    NoPointers,
    /// without the new memory mapping: the accounts are copied into the input region
    Copied,
    /// both
    CopiedNoPointers,
}
impl Rest {
    pub const EACH: [Self; 4] = [Self::All, Self::NoPointers, Self::Copied, Self::CopiedNoPointers];
    pub fn pointers(self) -> bool {
        matches!(self, Self::All | Self::Copied)
    }
    pub fn copied(self) -> bool {
        matches!(self, Self::Copied | Self::CopiedNoPointers)
    }
}

pub fn genesis(rest: Rest, four: u8) -> GenesisConfig {
    let rent = Rent::default();
    let account = |data: Vec<u8>, owner: Pubkey, executable| {
        AccountSharedData::from(Account { lamports: rent.minimum_balance(data.len()), data, owner, executable, rent_epoch: u64::MAX })
    };
    let mut accounts = vec![];
    for i in 0..10 {
        let elf = if i % 3 == 1 { V3 } else { V0 };
        if i % 3 == 0 {
            accounts.push((robot(i), account(elf.to_vec(), bpf_loader::id(), true)));
        } else {
            let program_data = Pubkey::find_program_address(&[robot(i).as_ref()], &bpf_loader_upgradeable::id()).0;
            accounts.push((robot(i), account([&[2, 0, 0, 0], program_data.as_ref()].concat(), bpf_loader_upgradeable::id(), true)));
            // made in slot 0, by nobody
            accounts.push((program_data, account([&[3, 0, 0, 0], &[0; 41][..], elf].concat(), bpf_loader_upgradeable::id(), false)));
        }
        accounts.push((data(i), account(vec![0; 256], robot(i), false)));
    }
    accounts.push((old(), account(V0.to_vec(), bpf_loader_deprecated::id(), true)));
    let head = [&[1, 0, 0, 0][..], &[0xff; 8], &[0; 44]].concat();
    let addresses = (0..=255).flat_map(|i| listed(i).to_bytes());
    accounts.push((table(), account(head.into_iter().chain(addresses).collect(), address_lookup_table::id(), false)));
    for i in 0..PAYERS {
        accounts.push((payer(i).pubkey(), AccountSharedData::new(1_000_000_000_000, 0, &system_program::id())));
    }
    let mut genesis = create_genesis_config_with_leader_ex_no_features(
        1_000_000_000_000,
        &key(7, 0),
        &key(7, 1),
        &key(7, 2),
        &key(7, 3),
        None,
        1_000_000_000,
        1_000_000_000,
        FeeRateGovernor::new(5000, 0),
        rent,
        ClusterType::Development,
        accounts,
    );
    // the same chain every time
    genesis.creation_time = 1_700_000_000;
    genesis.epoch_schedule = EpochSchedule::custom(32, 32, false);
    let mut features: Vec<Pubkey> = FEATURE_NAMES.keys().copied().collect();
    features.sort();
    let off = |id: &Pubkey| {
        *id == agave_feature_set::alpenglow::id()
            || ids::FOUR.iter().any(|f| f.1 == *id)
            || !rest.pointers() && *id == agave_feature_set::direct_account_pointers_in_program_input::id()
            || rest.copied()
                && (*id == agave_feature_set::virtual_address_space_adjustments::id() || *id == agave_feature_set::account_data_direct_mapping::id())
    };
    features.iter().filter(|id| !off(id)).for_each(|id| activate_feature(&mut genesis, *id));
    ids::FOUR.iter().filter(|f| four & f.0 != 0).for_each(|f| activate_feature(&mut genesis, f.1));
    genesis
}

/// What everybody else has to get as well. The state after the block is in its hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// None: the block cannot contain this transaction
    pub charged: bool,
    pub status: Result<(), TransactionError>,
    pub units: u64,
    pub fee: u64,
    pub loaded: u32,
    pub returned: Option<(Pubkey, Vec<u8>)>,
    /// for each instruction of the transaction: height, number of the program, accounts, data
    pub inner: Vec<Vec<(u8, u8, Vec<u8>, Vec<u8>)>>,
    pub logs: Vec<String>,
}
impl Outcome {
    fn refused(e: TransactionError) -> Self {
        Self { charged: false, status: Err(e), units: 0, fee: 0, loaded: 0, returned: None, inner: vec![], logs: vec![] }
    }
    pub fn new(result: TransactionCommitResult) -> Self {
        let done = match result {
            Ok(done) => done,
            Err(e) => return Self::refused(e),
        };
        let inner = done.inner_instructions.unwrap_or_default().into_iter().map(|list| {
            list.into_iter().map(|i| (i.stack_height, i.instruction.program_id_index, i.instruction.accounts, i.instruction.data)).collect()
        });
        Self {
            charged: true,
            status: done.status,
            units: done.executed_units,
            fee: done.fee_details.total_fee(),
            loaded: done.loaded_account_stats.loaded_accounts_data_size,
            returned: done.return_data.map(|r| (r.program_id, r.data)),
            inner: inner.collect(),
            logs: done.log_messages.unwrap_or_default(),
        }
    }
    pub fn calls(&self) -> usize {
        self.inner.iter().map(Vec::len).sum()
    }
    pub fn line(&self) -> String {
        let hash = |s: String| blake3::hash(s.as_bytes()).to_hex()[..12].to_string();
        let returned = self.returned.as_ref().map_or("-".into(), |r| r.1.iter().map(|b| format!("{b:02x}")).collect::<String>());
        let head = if self.charged { "" } else { "not charged: " };
        let status = self.status.as_ref().map_or_else(|e| format!("{e:?}"), |()| "Ok".into());
        format!(
            "{head}{status} units={} fee={} loaded={} returned={returned} calls={}/{} logs={}/{}",
            self.units,
            self.fee,
            self.loaded,
            self.calls(),
            hash(format!("{:?}", self.inner)),
            self.logs.len(),
            hash(self.logs.join("\n")),
        )
    }
}

const RECORDING: ExecutionRecordingConfig = ExecutionRecordingConfig {
    enable_cpi_recording: true,
    enable_log_recording: true,
    enable_return_data_recording: true,
    enable_transaction_balance_recording: false,
};

/// the last block hash that a block can use, known in advance
pub fn blockhash(slot: u64) -> Hash {
    Hash::new_from_array(*blake3::hash(format!("block {slot}").as_bytes()).as_bytes())
}
pub fn view(bytes: Vec<u8>) -> View {
    View::try_new_unsanitized(Bytes::from(bytes)).expect("a transaction that nobody can read")
}

/// blocks of the scheduler, and those that it has left to the usual way
pub static STREAM: Mutex<[u64; 2]> = Mutex::new([0; 2]);

#[derive(Default)]
struct Collected(Mutex<Vec<(usize, Outcome)>>);
impl Results for Collected {
    fn give(&self, _: u64, index: usize, _: &Tx, result: TransactionCommitResult, _: Writes) {
        self.0.lock().unwrap().push((index, Outcome::new(result)));
    }
}

pub struct World {
    pub forks: Arc<RwLock<BankForks>>,
    pub bank: Arc<Bank>,
    leader: SlotLeader,
    /// 0: one transaction after the other, without the scheduler
    threads: usize,
    simulate: bool,
}
impl World {
    pub fn new(genesis: &GenesisConfig, config: RuntimeConfig, threads: usize, simulate: bool) -> Self {
        let leader = SlotLeader { id: key(7, 1), vote_address: key(7, 2) };
        let bank =
            Bank::new_from_genesis(genesis, Arc::new(config), vec![], None, ACCOUNTS_DB_CONFIG_FOR_TESTING, None, Some(leader), Arc::default(), None, None);
        bank.register_recent_blockhash_for_test(&blockhash(0), None);
        let (bank, forks) = bank.wrap_with_bank_forks_for_tests();
        Self { forks, bank, leader, threads, simulate }
    }
    pub fn features(&self) -> &FeatureSet {
        &self.bank.feature_set
    }
    /// a new block
    pub fn open(&mut self, slot: u64) -> Arc<Bank> {
        self.bank.freeze();
        let bank = Bank::new_from_parent(self.bank.clone(), self.leader, slot);
        self.bank = self.forks.write().unwrap().insert(bank).clone_without_scheduler();
        self.bank.show_to_helpers();
        self.bank.clone()
    }
    /// Runs the transactions on the open bank.
    pub fn run(&mut self, txs: Vec<Vec<u8>>) -> Vec<Outcome> {
        if self.threads > 0 { self.run_stream(txs) } else { txs.into_iter().map(|tx| self.run_one(tx)).collect() }
    }
    /// the end of the block
    pub fn close(&mut self) -> Hash {
        self.bank.register_recent_blockhash_for_test(&blockhash(self.bank.slot()), None);
        self.bank.freeze();
        self.bank.hash()
    }
    pub fn read(&self, key: &Pubkey) -> Vec<u8> {
        self.bank.get_account(key).map_or(vec![], |a| a.data().to_vec())
    }

    fn run_one(&self, tx: Vec<u8>) -> Outcome {
        let bank = &self.bank;
        let tx = match bank.verify_transaction(view(tx), TransactionVerificationMode::FullVerification) {
            Ok(tx) => tx,
            Err(e) => return Outcome::refused(e),
        };
        // a node that answers questions runs it without a commit
        let simulated = self.simulate.then(|| bank.simulate_transaction_unchecked(&tx, true));
        let batch = bank.prepare_unlocked_batch_from_single_tx(&tx);
        let mut timings = ExecuteTimings::default();
        let outcome = if self.simulate {
            // as a node replays a block that it has not made: a look at the results before anything is stored
            let done = bank.load_execute_and_commit_transactions_with_pre_commit_callback(&batch, RECORDING, &mut timings, Some(10_000), |results| {
                results.iter().find_map(|r| r.as_ref().err()).map_or(Ok(()), |e| Err(e.clone()))
            });
            done.map_or_else(Outcome::refused, |(mut results, _)| Outcome::new(results.pop().unwrap()))
        } else {
            let (mut results, _) = bank.load_execute_and_commit_transactions(&batch, RECORDING, &mut timings, Some(10_000));
            Outcome::new(results.pop().unwrap())
        };
        if let Some(s) = simulated {
            assert_eq!(s.result, outcome.status, "simulated");
            assert_eq!(s.units_consumed, outcome.units, "simulated");
            assert_eq!(s.return_data.map(|r| (r.program_id, r.data)), outcome.returned, "simulated");
            assert_eq!(s.logs, outcome.logs, "simulated");
            // a leader locks in another way
            let locked = bank.prepare_sanitized_batch(std::slice::from_ref(&tx)).lock_results()[0].clone();
            let errors = [TransactionError::TooManyAccountLocks, TransactionError::AccountLoadedTwice];
            let expected = outcome.status.clone().err().filter(|e| errors.contains(e));
            assert_eq!(locked.err(), expected, "the locks of a leader");
        }
        outcome
    }

    fn run_stream(&self, txs: Vec<Vec<u8>>) -> Vec<Outcome> {
        // who cannot even be read does not get as far as the scheduler
        let mut outcomes: Vec<Option<Outcome>> = vec![];
        let mut good = vec![];
        for tx in txs {
            let refused = self.bank.verify_transaction(view(tx.clone()), TransactionVerificationMode::FullVerification).err();
            if refused.is_none() {
                good.push((outcomes.len(), view(tx)));
            }
            outcomes.push(refused.map(Outcome::refused));
        }
        let results = Arc::new(Collected::default());
        let settings = Settings { recording: RECORDING, signatures: true, strict: false, ready: solana_program_runtime::cross::ready };
        let (places, views): (Vec<usize>, Vec<View>) = good.into_iter().unzip();
        let mut next = Some(Next::of_views(self.bank.slot(), views, None));
        let mut stream = Stream::start(self.threads, settings, results.clone(), Box::new(move || next.take()));
        stream.run(&self.bank).unwrap();
        stream.settle(&self.bank).unwrap();
        let report = stream.finish(&self.bank);
        let mut ways = STREAM.lock().unwrap();
        ways[0] += report["blocks"].as_u64().unwrap();
        ways[1] += report["blocks_on_the_stock_path"].as_u64().unwrap();
        if std::env::var_os("SCENES_REPORT").is_some() {
            eprintln!("{report}");
        }
        drop(ways);
        for (i, outcome) in results.0.lock().unwrap().drain(..) {
            assert!(outcomes[places[i]].replace(outcome).is_none(), "a result came twice");
        }
        outcomes.into_iter().map(|o| o.expect("no result")).collect()
    }
}
