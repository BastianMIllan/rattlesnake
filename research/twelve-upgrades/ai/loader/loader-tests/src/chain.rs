// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! A small chain of banks whose hashes depend on nothing but the scenario, and what is written down about it.

use {
    crate::{
        new_features, stream,
        ways::{self, Way},
    },
    bytes::Bytes,
    solana_account::{Account, AccountSharedData, ReadableAccount},
    solana_genesis_config::GenesisConfig,
    solana_hash::Hash,
    solana_instruction::Instruction,
    solana_keypair::Keypair,
    solana_leader_schedule::SlotLeader,
    solana_message::{Message, VersionedMessage, v1},
    solana_pubkey::Pubkey,
    solana_runtime::{bank::Bank, bank_forks::BankForks, genesis_utils},
    solana_runtime_transaction::{runtime_transaction::RuntimeTransaction, transaction_with_meta::TransactionWithMeta},
    solana_signer::Signer,
    solana_svm::{transaction_commit_result::TransactionCommitResult, transaction_processor::ExecutionRecordingConfig},
    solana_svm_timings::ExecuteTimings,
    solana_transaction::{Transaction, TransactionVerificationMode::FullVerification, versioned::VersionedTransaction},
    solana_transaction_error::TransactionError,
    std::{
        collections::BTreeMap,
        fmt::Write as _,
        sync::{Arc, Mutex, RwLock},
    },
};

pub const SOL: u64 = 1_000_000_000;
/// Agave's limit for the log of one transaction in the replay
const LOG_LIMIT: Option<usize> = Some(10_000);
pub const SLOTS_PER_EPOCH: u64 = 32;

/// The key pair that belongs to a name.
pub fn pair(name: &str) -> Keypair {
    Keypair::new_from_array(solana_sha256_hasher::hashv(&[b"loader-tests", name.as_bytes()]).to_bytes())
}
pub fn key(name: &str) -> Pubkey {
    pair(name).pubkey()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    /// at most 1232 bytes
    Legacy,
    /// at most 4096 bytes, SIMD-0385
    V1,
    /// Without any limit: it is not made from bytes. For instruction data that no format of today can carry.
    Raw,
}
#[derive(Clone, Debug)]
pub struct Tx {
    pub instructions: Vec<Instruction>,
    /// names, see `pair`; the first one pays the fee
    pub signers: Vec<String>,
    pub format: Format,
    pub units: u32,
}
impl Tx {
    pub fn new(instructions: Vec<Instruction>, signers: &[&str]) -> Self {
        let mut all = vec!["fees".to_string()];
        all.extend(signers.iter().filter(|s| **s != "fees").map(|s| s.to_string()));
        Self { instructions, signers: all, format: Format::Legacy, units: 200_000 }
    }
    pub fn v1(mut self) -> Self {
        self.format = Format::V1;
        self
    }
    pub fn raw(mut self) -> Self {
        self.format = Format::Raw;
        self
    }
    pub fn units(mut self, units: u32) -> Self {
        self.units = units;
        self
    }
    /// Somebody else pays the fee.
    pub fn paid_by(mut self, name: &str) -> Self {
        self.signers.retain(|s| s != name && s != "fees");
        self.signers.insert(0, name.into());
        self
    }
    pub fn signed(&self, blockhash: Hash) -> VersionedTransaction {
        let pairs: Vec<Keypair> = self.signers.iter().map(|s| pair(s)).collect();
        let payer = pairs[0].pubkey();
        let message = match self.format {
            Format::Legacy | Format::Raw => VersionedMessage::Legacy(self.legacy(&payer, blockhash)),
            Format::V1 => {
                let config = v1::TransactionConfig::empty().with_compute_unit_limit(self.units).with_loaded_accounts_data_size_limit(64 << 20);
                VersionedMessage::V1(v1::Message::try_compile_with_config(&payer, &self.instructions, blockhash, config).unwrap())
            }
        };
        // every key that the message wants a signature of has to be in the list, in any order
        let wanted = message.static_account_keys()[..usize::from(message.header().num_required_signatures)].to_vec();
        let data = message.serialize();
        let signatures = wanted
            .iter()
            .map(|k| pairs.iter().find(|p| p.pubkey() == *k).unwrap_or_else(|| panic!("{k} has to sign")).sign_message(&data))
            .collect();
        VersionedTransaction { signatures, message }
    }
    fn legacy(&self, payer: &Pubkey, blockhash: Hash) -> Message {
        Message::new_with_blockhash(&self.instructions, Some(payer), &blockhash)
    }
    pub fn bytes(&self, blockhash: Hash) -> Vec<u8> {
        wincode::serialize(&self.signed(blockhash)).unwrap()
    }
}

#[derive(Clone, Default)]
pub struct Scenario {
    pub name: String,
    /// which of the three features may change something here
    pub touches: u8,
    /// older features that are not active in this scenario
    pub without: Vec<Pubkey>,
    /// accounts cost no rent on this chain
    pub no_rent: bool,
    pub accounts: Vec<(Pubkey, AccountSharedData)>,
    pub blocks: Vec<Vec<Tx>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub program: Pubkey,
    pub accounts: Vec<Pubkey>,
    pub data: Vec<u8>,
    pub height: u8,
}
/// What the chain says about one transaction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub status: Result<(), TransactionError>,
    /// it was charged and is a part of the block
    pub committed: bool,
    pub logs: Vec<String>,
    pub calls: Vec<Vec<Call>>,
    pub answer: String,
    pub units: u64,
    pub fee: u64,
    pub loaded: (usize, u32),
}
impl Receipt {
    fn new(result: TransactionCommitResult, keys: &[Pubkey]) -> Self {
        match result {
            Err(e) => {
                Self { status: Err(e), committed: false, logs: vec![], calls: vec![], answer: String::new(), units: 0, fee: 0, loaded: (0, 0) }
            }
            Ok(done) => Self {
                status: done.status,
                committed: true,
                logs: done.log_messages.unwrap_or_default(),
                calls: calls(done.inner_instructions.unwrap_or_default(), keys),
                answer: format!("{:?}", done.return_data),
                units: done.executed_units,
                fee: done.fee_details.total_fee(),
                loaded: (done.loaded_account_stats.loaded_accounts_count, done.loaded_account_stats.loaded_accounts_data_size),
            },
        }
    }
    pub fn has_log(&self, text: &str) -> bool {
        self.logs.iter().any(|l| l.contains(text))
    }
}
fn calls(list: solana_message::inner_instruction::InnerInstructionsList, keys: &[Pubkey]) -> Vec<Vec<Call>> {
    let call = |x: solana_message::inner_instruction::InnerInstruction| Call {
        program: keys[usize::from(x.instruction.program_id_index)],
        accounts: x.instruction.accounts.iter().map(|i| keys[usize::from(*i)]).collect(),
        data: x.instruction.data,
        height: x.stack_height,
    };
    list.into_iter().map(|inner| inner.into_iter().map(call).collect()).collect()
}
#[derive(Clone, PartialEq, Eq)]
pub struct BlockRecord {
    pub slot: u64,
    pub receipts: Vec<Receipt>,
    /// every account that the scenario names, after the block
    pub accounts: BTreeMap<Pubkey, Account>,
    pub hash: Hash,
    pub signatures: u64,
}
#[derive(Clone, PartialEq, Eq)]
pub struct Record(pub Vec<BlockRecord>);
impl Record {
    /// transaction `t` of block `b`
    pub fn tx(&self, b: usize, t: usize) -> &Receipt {
        &self.0[b].receipts[t]
    }
    /// an account after the last block
    pub fn account(&self, k: &Pubkey) -> Option<&Account> {
        self.0.last().unwrap().accounts.get(k)
    }
    pub fn lamports(&self, k: &Pubkey) -> u64 {
        self.account(k).map_or(0, |a| a.lamports)
    }
    pub fn text(&self) -> String {
        let mut s = String::new();
        for b in &self.0 {
            writeln!(s, "slot {} hash {} signatures {}", b.slot, b.hash, b.signatures).unwrap();
            for (i, r) in b.receipts.iter().enumerate() {
                writeln!(s, "  tx {i} {:?} committed {} units {} fee {} loaded {:?} answer {}", r.status, r.committed, r.units, r.fee, r.loaded, r.answer).unwrap();
                r.logs.iter().for_each(|l| writeln!(s, "    log {l}").unwrap());
                for (i, c) in r.calls.iter().enumerate().flat_map(|(i, list)| list.iter().map(move |c| (i, c))) {
                    let accounts: Vec<_> = c.accounts.iter().map(|k| k.to_string()).collect();
                    writeln!(s, "    call {i} height {} {} [{}] {}", c.height, c.program, accounts.join(" "), short(&c.data)).unwrap();
                }
            }
            for (k, a) in &b.accounts {
                writeln!(s, "  account {k} lamports {} owner {} executable {} data {}", a.lamports, a.owner, a.executable, short(&a.data)).unwrap();
            }
        }
        s
    }
    pub fn digest(&self) -> Hash {
        solana_sha256_hasher::hash(self.text().as_bytes())
    }
}
/// The first bytes, and for more of them the length and the hash of all.
fn short(data: &[u8]) -> String {
    let hex = |d: &[u8]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
    if data.len() <= 64 { hex(data) } else { format!("{}.. {} bytes {}", hex(&data[..45]), data.len(), solana_sha256_hasher::hash(data)) }
}

/// How the three features get active.
#[derive(Clone, Debug)]
pub enum Switch {
    /// from the start
    Mask(u8),
    /// By the chain itself: their accounts are there and ask for the activation from the given epoch on (0: active from the start; None: nobody asks).
    /// Every block is the first one of an epoch.
    Epochs([Option<u64>; 3]),
}

pub struct Chain {
    forks: Arc<RwLock<BankForks>>,
    pub bank: Arc<Bank>,
    switch: Switch,
    way: Way,
    stream: Option<(stream::Stream, crossbeam_channel::Sender<stream::Next>, Arc<Got>)>,
    fillers: u64,
}
type Key = (u64, usize);
#[derive(Default)]
struct Got(Mutex<BTreeMap<Key, (TransactionCommitResult, Vec<Pubkey>)>>);
impl stream::Results for Got {
    fn give(
        &self,
        slot: u64,
        index: usize,
        tx: &solana_runtime_transaction::runtime_transaction::ReplayTransaction,
        result: TransactionCommitResult,
        _: stream::Writes,
    ) {
        use solana_svm_transaction::svm_message::SVMMessage as _;
        let keys = tx.account_keys().iter().copied().collect();
        assert!(self.0.lock().unwrap().insert((slot, index), (result, keys)).is_none(), "two results for one transaction");
    }
}
pub fn recording() -> ExecutionRecordingConfig {
    ExecutionRecordingConfig {
        enable_cpi_recording: true,
        enable_log_recording: true,
        enable_return_data_recording: true,
        enable_transaction_balance_recording: false,
    }
}

/// The only validator. It makes all blocks and gets the fees.
fn leader() -> SlotLeader {
    SlotLeader { id: key("validator"), vote_address: key("vote") }
}

impl Chain {
    pub fn start(s: &Scenario, switch: Switch, way: Way) -> Self {
        let leader = leader();
        let mut genesis = genesis_utils::create_genesis_config_with_leader_ex_no_features(
            SOL,
            &key("mint"),
            &leader.id,
            &leader.vote_address,
            &key("stake"),
            Some([7; 48]),
            1_000_000 * SOL,
            1000 * SOL,
            solana_fee_calculator::FeeRateGovernor::new(5000, 0),
            GenesisConfig::default().rent,
            solana_cluster_type::ClusterType::Development,
            vec![],
        );
        genesis.creation_time = 1_790_000_000;
        genesis.ticks_per_slot = 2;
        genesis.poh_config.hashes_per_tick = None;
        genesis.epoch_schedule = solana_epoch_schedule::EpochSchedule::custom(SLOTS_PER_EPOCH, SLOTS_PER_EPOCH, false);
        if s.no_rent {
            genesis.rent.lamports_per_byte = 0;
        }
        genesis_utils::activate_all_features_tower(&mut genesis);
        // in an engine that knows the three they are in the list now
        for id in new_features().iter().chain(&s.without) {
            genesis.accounts.remove(id);
        }
        if let Switch::Epochs(epochs) = &switch {
            for (id, epoch) in new_features().iter().zip(epochs) {
                match epoch {
                    Some(0) => genesis_utils::activate_feature(&mut genesis, *id),
                    _ => (),
                }
            }
        }
        for (k, a) in &s.accounts {
            assert!(genesis.accounts.insert(*k, a.clone().into()).is_none(), "{k} twice in {}", s.name);
        }
        for name in ["fees", "filler-a", "filler-b"] {
            let account = Account::new(1000 * SOL, 0, &solana_sdk_ids::system_program::id());
            genesis.accounts.entry(key(name)).or_insert(account);
        }
        let mut bank = Bank::new_for_tests(&genesis);
        if let Switch::Mask(mask) = switch {
            let mut set = (*bank.feature_set).clone();
            for (i, id) in new_features().iter().enumerate().filter(|(i, _)| mask >> i & 1 != 0) {
                assert!(!set.is_active(id), "{i} is active already");
                set.activate(id, 0);
            }
            bank.feature_set = Arc::new(set);
        }
        let (bank, forks) = bank.wrap_with_bank_forks_for_tests();
        let stream = (way == Way::Stream).then(|| {
            let (send, blocks) = crossbeam_channel::unbounded();
            let got = Arc::new(Got::default());
            let set = stream::Settings { recording: recording(), signatures: true, strict: false, ready: solana_program_runtime::cross::ready };
            (stream::Stream::start(ways::THREADS, set, got.clone(), Box::new(move || blocks.try_recv().ok())), send, got)
        });
        // nothing happens in the first block: the programs of the genesis get visible
        let mut chain = Self { forks, bank, switch, way, stream, fillers: 0 };
        ways::follow(&chain.bank);
        chain.ask();
        chain.next();
        chain
    }
    /// Features whose turn is the epoch of the next block: somebody puts the account there that asks for the activation.
    fn ask(&mut self) {
        if let Switch::Epochs(epochs) = &self.switch {
            let next = self.bank.epoch() + 1;
            for (id, _) in new_features().iter().zip(epochs).filter(|(_, epoch)| **epoch == Some(next)) {
                let feature = solana_feature_gate_interface::Feature { activated_at: None };
                let account = solana_feature_gate_interface::state::create_account(&feature, SOL);
                self.bank.store_account(id, &account);
            }
        }
    }
    /// The end of this block and the bank of the next one.
    fn next(&mut self) {
        // the hash of a tick is a function of the one before
        let mut hash = self.bank.last_blockhash();
        while !self.bank.is_complete() {
            hash = solana_sha256_hasher::hashv(&[hash.as_ref(), b"tick"]);
            self.bank.register_tick_for_test(&hash);
        }
        self.bank.freeze();
        let slot = match self.switch {
            Switch::Mask(_) => self.bank.slot() + 1,
            Switch::Epochs(_) => (self.bank.epoch() + 1) * SLOTS_PER_EPOCH,
        };
        self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), leader(), slot);
        ways::follow(&self.bank);
    }
    /// A transfer that has nothing to do with the rest.
    fn filler(&mut self, name: &str) -> Tx {
        self.fillers += 1;
        let to = key(&format!("{name}-to"));
        Tx::new(vec![solana_system_interface::instruction::transfer(&key(name), &to, SOL + self.fillers)], &[]).paid_by(name)
    }
    /// Runs one block and closes it. Before and behind every transaction stands one that has nothing to do with it.
    pub fn block(&mut self, txs: &[Tx], watched: &[Pubkey]) -> BlockRecord {
        let bank = self.bank.clone();
        let blockhash = bank.last_blockhash();
        let accounts = txs.iter().flat_map(|tx| &tx.instructions).flat_map(|i| i.accounts.iter().filter(|m| !m.is_writable).map(|m| &m.pubkey).chain([&i.program_id]));
        ways::names(accounts);
        let groups: Vec<[Tx; 3]> = txs.iter().map(|tx| [self.filler("filler-a"), tx.clone(), self.filler("filler-b")]).collect();
        let receipts = if self.stream.is_some() { self.streamed(&bank, blockhash, &groups) } else { self.direct(&bank, blockhash, &groups) };
        self.ask();
        self.next();
        let accounts = watched.iter().filter_map(|k| Some((*k, Account::from(bank.get_account(k)?)))).collect();
        BlockRecord { slot: bank.slot(), receipts, accounts, hash: bank.hash(), signatures: bank.signature_count() }
    }
    fn direct(&mut self, bank: &Arc<Bank>, blockhash: Hash, groups: &[[Tx; 3]]) -> Vec<Receipt> {
        let mut receipts = vec![];
        for group in groups {
            let keys = |tx: &Tx| tx.signed(blockhash).message.static_account_keys().to_vec();
            let results = if group[1].format == Format::Raw {
                let made: Vec<_> = group
                    .iter()
                    .map(|tx| {
                        let signers: Vec<Keypair> = tx.signers.iter().map(|s| pair(s)).collect();
                        let signers: Vec<&Keypair> = signers.iter().collect();
                        let message = tx.legacy(&signers[0].pubkey(), blockhash);
                        let mut made = RuntimeTransaction::from_transaction_for_tests(Transaction::new(&signers, message, blockhash));
                        if !bank.feature_set.snapshot().loaderv3_programdata_size_floor {
                            made.load_implicit_read_locks();
                        }
                        made
                    })
                    .collect();
                self.execute(bank, &made)
            } else {
                let made: Vec<_> = group
                    .iter()
                    .map(|tx| {
                        let view = agave_transaction_view::transaction_view::TransactionView::try_new_unsanitized(Bytes::from(tx.bytes(blockhash))).unwrap();
                        bank.verify_transaction(view, FullVerification).unwrap()
                    })
                    .collect();
                self.execute(bank, &made)
            };
            let mut results = results.into_iter().zip(group).map(|(r, tx)| Receipt::new(r, &keys(tx)));
            assert_eq!(results.next().unwrap().status, Ok(()));
            receipts.push(results.next().unwrap());
            assert_eq!(results.next().unwrap().status, Ok(()));
        }
        receipts
    }
    fn execute<T: TransactionWithMeta>(&self, bank: &Bank, made: &[T]) -> Vec<TransactionCommitResult> {
        let mut timings = ExecuteTimings::default();
        let commit = |batch: &solana_runtime::transaction_batch::TransactionBatch<T>, timings: &mut ExecuteTimings| {
            bank.load_execute_and_commit_transactions_with_pre_commit_callback(batch, recording(), timings, LOG_LIMIT, |_| Ok(())).unwrap().0
        };
        if self.way == Way::Batch {
            let locks = bank.try_lock_accounts(made);
            assert!(locks.iter().all(|l| l.is_ok()), "{locks:?}");
            let batch = solana_runtime::transaction_batch::TransactionBatch::new(
                locks,
                bank,
                solana_runtime::transaction_batch::OwnedOrBorrowed::Borrowed(made),
            );
            return commit(&batch, &mut timings);
        }
        let mut results = vec![];
        for tx in made {
            let trial = (self.way == Way::Simulate).then(|| bank.simulate_transaction_unchecked(tx, true));
            let result = commit(&bank.prepare_unlocked_batch_from_single_tx(tx), &mut timings).pop().unwrap();
            if let (Some(trial), Ok(done)) = (trial, &result) {
                assert_eq!(trial.result, done.status, "a simulation ends in another way");
                // a transaction that only paid its fee has no log, for a simulation that is an empty one
                assert_eq!(trial.logs, done.log_messages.clone().unwrap_or_default());
                assert_eq!(trial.units_consumed, done.executed_units);
                assert_eq!(trial.return_data, done.return_data);
                assert_eq!(trial.inner_instructions.unwrap_or_default(), done.inner_instructions.clone().unwrap_or_default());
            }
            results.push(result);
        }
        results
    }
    fn streamed(&mut self, bank: &Arc<Bank>, blockhash: Hash, groups: &[[Tx; 3]]) -> Vec<Receipt> {
        let (stream, send, got) = self.stream.as_mut().unwrap();
        let view = |tx: &Tx| stream::View::try_new_unsanitized(Bytes::from(tx.bytes(blockhash))).unwrap();
        let views = groups.iter().flatten().map(view).collect();
        send.send(stream::Next::of_views(bank.slot(), views, None)).unwrap();
        stream.run(bank).unwrap();
        stream.settle(bank).unwrap();
        let got = std::mem::take(&mut *got.0.lock().unwrap());
        assert_eq!(got.len(), 3 * groups.len());
        let mut receipts = vec![];
        for (i, ((slot, index), (result, keys))) in got.into_iter().enumerate() {
            assert_eq!((slot, index), (bank.slot(), i));
            let receipt = Receipt::new(result, &keys);
            if i % 3 == 1 {
                receipts.push(receipt);
            } else {
                assert_eq!(receipt.status, Ok(()));
            }
        }
        receipts
    }
}

/// All accounts that a scenario names.
fn watched(s: &Scenario) -> Vec<Pubkey> {
    let named = s.blocks.iter().flatten().flat_map(|tx| {
        let metas = tx.instructions.iter().flat_map(|i| i.accounts.iter().map(|m| m.pubkey).chain([i.program_id]));
        metas.chain(tx.signers.iter().map(|n| key(n)))
    });
    let mut all: Vec<_> = named.chain(s.accounts.iter().map(|a| a.0)).collect();
    all.sort();
    all.dedup();
    all
}
pub fn run(s: &Scenario, switch: Switch, way: Way) -> Record {
    let watched = watched(s);
    let mut chain = Chain::start(s, switch, way);
    let record = Record(s.blocks.iter().map(|txs| chain.block(txs, &watched)).collect());
    crate::ways::look();
    if let Some((stream, ..)) = chain.stream.take() {
        stream.finish(&chain.bank);
    }
    record
}
/// The usual way, with these features active from the start.
pub fn stock(s: &Scenario, mask: u8) -> Record {
    run(s, Switch::Mask(mask), Way::Stock)
}
pub fn balance(a: &AccountSharedData) -> u64 {
    a.lamports()
}
