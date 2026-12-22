//! prototype "flat": one table per bank with everything the transaction path has to know about an
//! account, and a fast path for batches of one transaction (replay). The table is only a copy: every
//! write still goes to accounts-db at once, and the table is dropped whenever the store generation of
//! the bank shows a write that did not go through it. Everything unusual is found before the first
//! side effect and left to the stock path.
use {
    crate::{
        account_loader::{
            ADDRESS_LOOKUP_TABLE_BASE_SIZE, AccountLoader, CheckedTransactionDetails, LoadedTransaction,
            TRANSACTION_ACCOUNT_BASE_SIZE, construct_instructions_account, fee_payer_load_filter,
            update_rent_exempt_status_for_account, validate_fee_payer,
        },
        nonce_info::NonceInfo,
        program_loader::filter_executable_program_accounts,
        rent_calculator::{
            RENT_EXEMPT_RENT_EPOCH, RentState, check_rent_state_with_account, get_post_exec_account_rent_state,
            get_pre_exec_account_rent_state,
        },
        rollback_accounts::RollbackAccounts,
        transaction_error_metrics::TransactionErrorMetrics,
        transaction_execution_result::{AccountsDeltas, ExecutedTransaction, TransactionExecutionDetails},
        transaction_processing_result::{ProcessedTransaction, TransactionProcessingResult},
        transaction_processor::{
            TransactionBatchProcessor, TransactionProcessingConfig, TransactionProcessingEnvironment,
        },
    },
    solana_account::{AccountSharedData, ReadableAccount, WritableAccount, state_traits::StateMutWincode as _},
    solana_clock::Epoch,
    solana_instruction_error::InstructionError,
    solana_loader_v3_interface::state::UpgradeableLoaderState,
    solana_message::{compiled_instruction::CompiledInstruction, inner_instruction::InnerInstruction},
    solana_nonce::{
        NONCED_TX_MARKER_IX_INDEX,
        state::{DurableNonce, State as NonceState},
        versions::Versions as NonceVersions,
    },
    solana_nonce_account::verify_nonce_account,
    solana_program_runtime::{
        invoke_context::{EnvironmentConfig, InvokeContext},
        loaded_programs::{ForkGraph, ProgramCacheForTxBatch, ProgramRuntimeEnvironment},
        program_cache_entry::{ProgramCacheEntry, ProgramCacheEntryType},
    },
    solana_pubkey::Pubkey,
    solana_sdk_ids::{
        bpf_loader, bpf_loader_deprecated, bpf_loader_upgradeable, loader_v4, native_loader, stake,
        system_program, sysvar, vote,
    },
    solana_svm_callback::{AccountLoadCallback, InvokeContextCallback, TransactionProcessingCallback},
    solana_svm_log_collector::LogCollector,
    solana_svm_timings::ExecuteTimings,
    solana_svm_transaction::svm_transaction::SVMTransaction,
    solana_svm_type_overrides::sync::Arc,
    solana_transaction_context::{
        IndexOfAccount,
        transaction::{ComputeMeter, ContextParts, TransactionContext},
    },
    solana_transaction_error::TransactionError,
    std::{
        any::Any,
        collections::hash_map::RandomState,
        hash::BuildHasher,
        rc::Rc,
        sync::atomic::{AtomicU64, Ordering},
    },
};

/// what the owner of an account means for the transaction path
pub const C_OTHER: u8 = 0;
pub const C_V1: u8 = 1;
pub const C_V2: u8 = 2;
pub const C_V3: u8 = 3;
pub const C_V4: u8 = 4;
pub const C_NATIVE: u8 = 5;
pub const C_VOTE: u8 = 6;
pub const C_STAKE: u8 = 7;

/// the bank has the account (its balance is not zero)
pub const F_PRESENT: u8 = 1;
/// program data account of a program in this table
pub const F_PDATA: u8 = 4;
/// address of the instructions sysvar
pub const F_IXSYSVAR: u8 = 8;

const P_UNKNOWN: u8 = 0;
const P_NONE: u8 = 1;
const P_BUILTIN: u8 = 2;
const P_LOADED: u8 = 3;

const UNKNOWN: u32 = u32::MAX;
const NONE: u32 = u32::MAX - 1;
/// more accounts than this in one bank: start again with an empty table
const MAX_RECORDS: usize = 1 << 20;
/// a larger table does not go to the next bank
const MAX_INHERITED: usize = 1 << 17;
const MAX_INHERITED_BYTES: u64 = 1 << 30;

/// 128 bytes: what the bank returns for `key`, or the default account if there is none
#[repr(C, align(64))]
pub struct Rec {
    pub key: Pubkey,
    pub owner: Pubkey,
    pub lamports: u64,
    pub rent_epoch: u64,
    pub data: Arc<Vec<u8>>,
    /// entry of the program cache, valid while `pgen` is the one of the table
    prog: Option<Arc<ProgramCacheEntry>>,
    pub len: u32,
    /// record of the program data account of a loader v3 program, NONE for everything else
    pdata: u32,
    /// last transaction that names this account
    stamp: u32,
    /// last transaction that was charged for this program data account
    charge: u32,
    pgen: u32,
    pub flags: u8,
    pub class: u8,
    pstate: u8,
    pub executable: bool,
    /// number of the bank (`Table::epoch`) in which a transaction wrote this account last
    pub written: u32,
}
const _: () = assert!(size_of::<Rec>() == 128);
impl Rec {
    #[inline(always)]
    pub fn present(&self) -> bool {
        self.flags & F_PRESENT != 0
    }
    pub fn account(&self) -> AccountSharedData {
        AccountSharedData::create_from_existing_shared_data(
            self.lamports,
            Arc::clone(&self.data),
            self.owner,
            self.executable,
            self.rent_epoch,
        )
    }
    #[inline(always)]
    fn fill(&mut self, acc: &AccountSharedData) {
        self.owner = *acc.owner();
        self.lamports = acc.lamports();
        self.rent_epoch = acc.rent_epoch();
        self.executable = acc.executable();
        self.data = acc.data_clone();
        self.len = self.data.len() as u32;
    }
}

#[inline(always)]
fn words(k: &Pubkey) -> [u64; 4] {
    unsafe { std::ptr::from_ref(k).cast::<[u64; 4]>().read_unaligned() }
}
#[inline(always)]
pub fn same(a: &Pubkey, b: &Pubkey) -> bool {
    let (a, b) = (words(a), words(b));
    a[0] == b[0] && a[1] == b[1] && a[2] == b[2] && a[3] == b[3]
}
#[inline(always)]
fn fold(a: u64, b: u64) -> u64 {
    let p = (a as u128) * (b as u128);
    p as u64 ^ (p >> 64) as u64
}
#[inline(always)]
fn prefetch<T>(p: *const T) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
        _mm_prefetch::<_MM_HINT_T0>(p.cast());
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = p;
}

/// into the second level: the present transaction still needs the first one
#[inline(always)]
fn prefetch2<T>(p: *const T, bytes: usize) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        use std::arch::x86_64::{_MM_HINT_T1, _mm_prefetch};
        let mut o = 0;
        while o < bytes {
            _mm_prefetch::<_MM_HINT_T1>(p.cast::<i8>().wrapping_add(o));
            o += 64;
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = (p, bytes);
}

/// what the first run of each program of the transaction touches, one level of pointers after the other
#[inline(never)]
fn fetch_programs(t: &Table, found: &[u32]) {
    use solana_program_runtime::solana_sbpf::{jit, prof, program::JitProgram};
    let mut at: [*const JitProgram; 16] = [std::ptr::null(); 16];
    let mut n = 0;
    let entry = |r: &u32| t.recs[*r as usize].prog.as_ref().unwrap();
    for r in found.iter().take(16) {
        let p = Arc::as_ptr(entry(r)).cast::<u8>();
        for k in 0..size_of::<ProgramCacheEntry>().div_ceil(64) {
            prefetch(p.wrapping_add(64 * k));
        }
    }
    for r in found.iter().take(16) {
        if let ProgramCacheEntryType::Loaded(exe) = &entry(r).program {
            let p = exe.compiled_ptr();
            if !p.is_null() {
                for k in 0..size_of::<JitProgram>().div_ceil(64) {
                    prefetch(p.cast::<u8>().wrapping_add(64 * k));
                }
                at[n] = p;
                n += 1;
            }
        }
    }
    for p in &at[..n] {
        jit::fetch_program(unsafe { &**p }, prof::pre(4));
    }
}

static NUMBER: AtomicU64 = AtomicU64::new(1);
pub fn new_number() -> AtomicU64 {
    AtomicU64::new(NUMBER.fetch_add(1, Ordering::Relaxed))
}
pub fn renumber(n: &AtomicU64) {
    n.store(NUMBER.fetch_add(1, Ordering::Relaxed), Ordering::Release);
}

pub fn class_of(owner: &Pubkey) -> u8 {
    if same(owner, &system_program::ID) {
        C_OTHER
    } else if same(owner, &bpf_loader_upgradeable::ID) {
        C_V3
    } else if same(owner, &bpf_loader::ID) {
        C_V2
    } else if same(owner, &vote::ID) {
        C_VOTE
    } else if same(owner, &stake::ID) {
        C_STAKE
    } else if same(owner, &native_loader::ID) {
        C_NATIVE
    } else if same(owner, &bpf_loader_deprecated::ID) {
        C_V1
    } else if same(owner, &loader_v4::ID) {
        C_V4
    } else {
        C_OTHER
    }
}
#[inline(always)]
fn is_loader(class: u8) -> bool {
    (C_V1..=C_V4).contains(&class)
}

/// a writable account before the execution
struct Pre {
    at: u32,
    len: u32,
    lamports: u64,
    owner: Pubkey,
}

/// everything one transaction needs, used again for the next one
#[derive(Default)]
pub struct Tx {
    /// record of every account key
    pub idx: Vec<u32>,
    /// table version the record numbers belong to
    pub version: u64,
    pub cache: ProgramCacheForTxBatch,
    builtins: u64,
    /// loaded accounts data size
    pub size: u32,
    /// fee payer after the fee
    pub payer: AccountSharedData,
    /// rent epoch of the fee payer in the bank
    pub payer_epoch: Epoch,
    /// position and next state of the durable nonce account
    pub nonce: Option<(u32, AccountSharedData)>,
    /// bit per account key: program of a top level instruction
    pub invoked: [u64; 4],
    /// instructions sysvar of this transaction and its position
    pub sysvar: Option<(u32, AccountSharedData)>,
    hashes: Vec<u64>,
    progs: Vec<u32>,
    v3: Vec<u32>,
    found: Vec<u32>,
    /// accounts of a loader that are not linked to the program cache
    slow: Vec<(u32, Pubkey)>,
    /// what was found out about them, for the table
    learned: Vec<(u32, Option<Arc<ProgramCacheEntry>>)>,
    pgen: u32,
    /// environment kept by the bank
    pub ext: Option<Box<dyn Any + Send + Sync>>,

    /// vectors of the transaction context
    pub parts: ContextParts,
    pre: Vec<Pre>,
    lamports_before: u128,
    parents: Vec<usize>,
    /// accounts to store: position in the transaction, contents
    pub store: Vec<(u32, AccountSharedData)>,
    /// positions of the accounts that the vote or stake program owned before
    voting: Vec<u32>,
    /// positions of the accounts to show to the stakes cache
    pub stakes: Vec<u32>,
}

pub struct Table {
    /// store generation the records were last known to be right for
    pub gen_: u64,
    pub bank: u64,
    seed: [u64; 4],
    /// open addressing: high half of the hash, record number + 1
    index: Vec<u64>,
    mask: usize,
    pub recs: Vec<Rec>,
    pub stamp: u32,
    /// program links with another number are decided again
    pgen: u32,
    builtins: u64,
    prog_env: Option<ProgramRuntimeEnvironment>,
    /// changes when records lose their numbers
    pub version: u64,
    /// changes when the table goes to the next bank
    pub epoch: u32,
    /// data bytes of the accounts that were loaded, to limit what the table keeps in memory
    bytes: u64,
    /// the feature set that the records were loaded with
    features: Option<Arc<dyn Any + Send + Sync>>,
    pub pool: Vec<Box<Tx>>,
    /// accounts of the store that is running
    pub changing: Vec<(u32, AccountSharedData)>,
}
impl std::fmt::Debug for Table {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Table").field("records", &self.recs.len()).finish()
    }
}
impl Default for Table {
    fn default() -> Self {
        let s = RandomState::new();
        Self {
            gen_: u64::MAX,
            bank: u64::MAX,
            seed: std::array::from_fn(|i| s.hash_one(i) | 1),
            index: Vec::new(),
            mask: 0,
            recs: Vec::new(),
            stamp: 0,
            pgen: 1,
            builtins: u64::MAX,
            prog_env: None,
            version: 1,
            epoch: 1,
            bytes: 0,
            features: None,
            pool: Vec::new(),
            changing: Vec::new(),
        }
    }
}

static READY: std::sync::Mutex<Option<Box<Table>>> = std::sync::Mutex::new(None);
/// an empty table with room for 32,768 accounts, allocated and touched before the first transaction
pub fn ready() {
    let mut t = Box::<Table>::default();
    t.recs.reserve_exact(1 << 15);
    let (p, n) = (t.recs.as_mut_ptr().cast::<u8>(), t.recs.capacity() * size_of::<Rec>());
    for i in (0..n).step_by(4096) {
        unsafe { p.add(i).write_volatile(0) };
    }
    t.grow();
    *READY.lock().unwrap() = Some(t);
}
/// the table for a bank that has none
#[cold]
#[inline(never)]
pub fn first() -> Box<Table> {
    READY.lock().unwrap().take().unwrap_or_default()
}

impl Table {
    fn clear(&mut self) {
        if !self.recs.is_empty() {
            rsflat::event(42);
            self.recs.clear();
            self.index.fill(0);
        }
        self.version += 1;
        self.stamp = 0;
        self.pgen = 1;
        self.epoch = 1;
        self.bytes = 0;
    }
    /// The table of the frozen bank `parent` becomes the one of its new child: until the child writes, it
    /// sees exactly the accounts of its parent. False: the table is not up to date or too large.
    fn pass_on(&mut self, parent: u64, child: u64) -> bool {
        let g = rsflat::generation(child);
        if !self.in_step(parent)
            || g & (rsflat::DONE - 1) != 0
            || self.recs.len() > MAX_INHERITED
            || self.bytes > MAX_INHERITED_BYTES
            || self.epoch == u32::MAX
        {
            return false;
        }
        self.bank = child;
        self.gen_ = g;
        self.epoch += 1;
        true
    }
    /// The feature set of the bank changed: decide everything again.
    #[inline]
    pub fn for_features<F: Any + Send + Sync>(&mut self, features: &Arc<F>) {
        // the table holds the Arc, so an equal address is an unchanged object
        if self.features.as_ref().map(|f| Arc::as_ptr(f).cast::<()>()) != Some(Arc::as_ptr(features).cast::<()>()) {
            self.clear();
            self.features = Some(features.clone());
        }
    }
    /// bring the table in step with the bank; false: somebody is writing right now
    #[inline]
    pub fn sync(&mut self, bank: u64) -> bool {
        let g = rsflat::generation(bank);
        if g & (rsflat::DONE - 1) != 0 {
            return false;
        }
        if g != self.gen_ || bank != self.bank || self.recs.len() > MAX_RECORDS || self.stamp >= u32::MAX - 2 {
            self.clear();
            self.gen_ = g;
            self.bank = bank;
        }
        if self.index.is_empty() {
            self.grow();
        }
        true
    }
    /// nobody has written behind the back of the table and nobody is writing
    #[inline]
    pub fn in_step(&self, bank: u64) -> bool {
        self.bank == bank && self.gen_ == rsflat::generation(bank)
    }
    /// After the store of `changing`: take over the accounts, unless somebody else wrote as well.
    pub fn stored(&mut self) {
        let mut changing = std::mem::take(&mut self.changing);
        if self.only_we_stored() {
            for (r, account) in &changing {
                self.set(*r, account);
            }
        }
        changing.clear();
        self.changing = changing;
    }
    /// After one store of this bank that was in step: true if it was the only one.
    #[inline]
    pub fn only_we_stored(&mut self) -> bool {
        let g = rsflat::generation(self.bank);
        if g == self.gen_.wrapping_add(rsflat::DONE) {
            self.gen_ = g;
            true
        } else {
            self.clear();
            self.gen_ = u64::MAX;
            false
        }
    }

    #[inline(always)]
    fn hash(&self, key: &Pubkey) -> u64 {
        let k = words(key);
        let s = &self.seed;
        let a = fold(k[0] ^ s[0], k[1] ^ s[1]);
        let b = fold(k[2] ^ s[2], k[3] ^ s[3]);
        fold(a ^ s[1], b ^ s[2])
    }
    #[inline(always)]
    pub fn find(&self, key: &Pubkey) -> Option<u32> {
        if self.index.is_empty() {
            return None;
        }
        self.probe(self.hash(key), key).ok()
    }
    #[inline(always)]
    fn probe(&self, h: u64, key: &Pubkey) -> Result<u32, usize> {
        let mut i = h as usize & self.mask;
        loop {
            let e = self.index[i];
            if e == 0 {
                return Err(i);
            }
            if (e ^ h) >> 32 == 0 {
                let r = e as u32 - 1;
                if same(&self.recs[r as usize].key, key) {
                    return Ok(r);
                }
            }
            i = (i + 1) & self.mask;
        }
    }
    pub fn record<CB: AccountLoadCallback>(&mut self, cb: &CB, key: &Pubkey) -> u32 {
        let h = self.hash(key);
        self.record_hashed(cb, key, h)
    }
    #[inline(always)]
    fn record_hashed<CB: AccountLoadCallback>(&mut self, cb: &CB, key: &Pubkey, h: u64) -> u32 {
        match self.probe(h, key) {
            Ok(r) => r,
            Err(slot) => self.load(cb, key, h, slot),
        }
    }
    #[cold]
    fn grow(&mut self) {
        let n = (self.index.len() * 2).max(8192);
        self.index = vec![0; n];
        self.mask = n - 1;
        for r in 0..self.recs.len() {
            let h = self.hash(&self.recs[r].key);
            let mut i = h as usize & self.mask;
            while self.index[i] != 0 {
                i = (i + 1) & self.mask;
            }
            self.index[i] = (h >> 32 << 32) | (r as u64 + 1);
        }
    }
    #[inline(never)]
    fn load<CB: AccountLoadCallback>(&mut self, cb: &CB, key: &Pubkey, h: u64, slot: usize) -> u32 {
        rsflat::count(2, 1);
        let r = self.recs.len() as u32;
        let acc = cb.get_account_shared_data(key).filter(|a| a.lamports() != 0);
        let mut flags = 0;
        if acc.is_some() {
            flags |= F_PRESENT;
        }
        if sysvar::instructions::check_id(key) {
            flags |= F_IXSYSVAR;
        }
        let acc = acc.unwrap_or_default();
        self.bytes += acc.data().len() as u64;
        self.recs.push(Rec {
            key: *key,
            owner: *acc.owner(),
            lamports: acc.lamports(),
            rent_epoch: acc.rent_epoch(),
            data: acc.data_clone(),
            prog: None,
            len: acc.data().len() as u32,
            pdata: UNKNOWN,
            stamp: 0,
            charge: 0,
            pgen: 0,
            flags,
            class: if flags & F_PRESENT != 0 { class_of(acc.owner()) } else { C_OTHER },
            pstate: P_UNKNOWN,
            executable: acc.executable(),
            written: 0,
        });
        self.index[slot] = (h >> 32 << 32) | (r as u64 + 1);
        if self.recs.len() * 2 >= self.index.len() {
            self.grow();
        }
        r
    }
    /// the bank now returns `acc` for the key of record `r`
    #[inline]
    pub fn set(&mut self, r: u32, acc: &AccountSharedData) {
        if rsflat::on(rsflat::BREAK) && self.stamp % 100 == 99 {
            return;
        }
        let rec = &mut self.recs[r as usize];
        let was = rec.class;
        if acc.lamports() == 0 {
            rec.fill(&AccountSharedData::default());
            rec.flags &= !F_PRESENT;
            rec.class = C_OTHER;
        } else {
            if rec.flags & F_PRESENT == 0 || !same(&rec.owner, acc.owner()) {
                rec.class = class_of(acc.owner());
            }
            rec.fill(acc);
            rec.flags |= F_PRESENT;
        }
        if is_loader(was) || is_loader(rec.class) || rec.flags & F_PDATA != 0 {
            // a program may have been deployed, changed or closed
            rec.pdata = UNKNOWN;
            self.pgen += 1;
        }
    }
    /// keep what a transaction found out about programs
    #[inline]
    pub fn learn(&mut self, x: &mut Tx) {
        if !x.learned.is_empty() {
            let fresh = x.version == self.version && x.pgen == self.pgen;
            for (r, entry) in x.learned.drain(..) {
                if fresh {
                    let rec = &mut self.recs[r as usize];
                    rec.pstate = if entry.is_some() { P_LOADED } else { P_NONE };
                    rec.prog = entry;
                }
            }
        }
    }
    /// record of the program data account of a loader v3 program
    #[inline]
    fn pdata<CB: AccountLoadCallback>(&mut self, cb: &CB, r: u32) -> u32 {
        let p = self.recs[r as usize].pdata;
        if p != UNKNOWN { p } else { self.find_pdata(cb, r) }
    }
    #[cold]
    fn find_pdata<CB: AccountLoadCallback>(&mut self, cb: &CB, r: u32) -> u32 {
        let p = match self.recs[r as usize].account().state() {
            Ok(UpgradeableLoaderState::Program { programdata_address }) => {
                let p = self.record(cb, &programdata_address);
                self.recs[p as usize].flags |= F_PDATA;
                p
            }
            _ => NONE,
        };
        self.recs[r as usize].pdata = p;
        p
    }
    /// test mode: a record must be what the bank returns
    pub fn check<CB: AccountLoadCallback>(&self, cb: &CB, r: u32) {
        let rec = &self.recs[r as usize];
        let bank = cb.get_account_shared_data(&rec.key).filter(|a| a.lamports() != 0);
        assert_eq!(rec.present(), bank.is_some(), "flat table: presence of {}", rec.key);
        let bank = bank.unwrap_or_default();
        assert!(bank == rec.account(), "flat table: contents of {}", rec.key);
        assert_eq!(rec.len as usize, bank.data().len());
        assert_eq!(rec.class, if rec.present() { class_of(bank.owner()) } else { C_OTHER });
        rsflat::event(43);
    }
}

impl CheckedTransactionDetails {
    /// prototype "flat": for the commit in the bank
    pub fn flat_fee_details(&self) -> solana_fee_structure::FeeDetails {
        self.compute_budget_and_limits.fee_details
    }
}

impl Tx {
    /// Bit CONTEXT without COMMIT: the finished transaction in the form of the stock code.
    pub fn executed(
        &mut self,
        details: TransactionExecutionDetails,
        checked: &CheckedTransactionDetails,
    ) -> ProcessedTransaction {
        let a = &self.parts.accounts;
        let mut touched_flags: Box<[bool]> = (0..a.len()).map(|i| a.touched(i)).collect();
        touched_flags[0] = true;
        let nonce = self.nonce.take().map(|(at, account)| NonceInfo::new(*a.key(at as usize), account));
        ProcessedTransaction::Executed(Box::new(ExecutedTransaction {
            loaded_transaction: LoadedTransaction {
                accounts: (0..a.len()).map(|i| (*a.key(i), a.account(i))).collect(),
                touched_flags,
                fee_details: checked.compute_budget_and_limits.fee_details,
                rollback_accounts: RollbackAccounts::new(
                    nonce,
                    *a.key(0),
                    std::mem::take(&mut self.payer),
                    self.payer_epoch,
                ),
                compute_budget: checked.compute_budget_and_limits.budget,
                loaded_accounts_data_size: self.size,
            },
            execution_details: details,
            programs_modified_by_tx: Default::default(),
        }))
    }
    /// Which accounts the stakes cache has to see: all named accounts of the vote or stake program.
    pub fn find_stakes(&mut self) {
        self.stakes.clear();
        for (i, account) in &self.store {
            if matches!(class_of(account.owner()), C_VOTE | C_STAKE) {
                self.stakes.push(*i);
            }
        }
        for i in &self.voting {
            if !self.store.iter().any(|(k, _)| k == i) {
                self.stakes.push(*i);
            }
        }
        self.stakes.sort_unstable();
    }
    /// Accounts to write back, in the order of account_saver.rs, and the balance of the fee payer.
    pub fn collect(&mut self, tx: &impl SVMTransaction, success: bool) -> u64 {
        self.store.clear();
        let a = &self.parts.accounts;
        if success {
            for pre in &self.pre {
                let i = pre.at as usize;
                // the fee payer was changed before the execution
                if i != 0 && !a.touched(i) {
                    continue;
                }
                if self.invoked[i >> 6] >> (i & 63) & 1 != 0 && !tx.is_instruction_account(i) {
                    continue;
                }
                let n = self.store.len();
                if n == self.store.capacity() {
                    self.store.reserve(1);
                }
                // SAFETY: there is room for one more, and both parts are written before the length changes
                unsafe {
                    let p = self.store.as_mut_ptr().add(n);
                    (&raw mut (*p).0).write(pre.at);
                    (&raw mut (*p).1).write(a.account(i));
                    self.store.set_len(n + 1);
                }
            }
            a.lamports(0)
        } else {
            let at = self.nonce.as_ref().map(|(at, _)| *at);
            let nonce = self.nonce.take().map(|(at, account)| NonceInfo::new(*a.key(at as usize), account));
            let rollback = RollbackAccounts::new(nonce, *a.key(0), std::mem::take(&mut self.payer), self.payer_epoch);
            let balance = rollback.fee_payer().1.lamports();
            let two = rollback.count() == 2;
            for (i, (_, account)) in rollback.iter().enumerate() {
                self.store.push((if two && i == 1 { at.unwrap() } else { 0 }, account.clone()));
            }
            balance
        }
    }
    /// drop the accounts of the transaction, keep the vectors
    pub fn finish(&mut self) {
        self.parts.accounts.clear();
        self.store.clear();
        self.nonce = None;
        self.sysvar = None;
    }
}

impl<FG: ForkGraph> TransactionBatchProcessor<FG> {
    /// Hand the table of a frozen bank to its first child. `parent` and `child` are bank numbers.
    pub fn flat_pass_on(&self, to: &Self, parent: u64, child: u64) {
        let Some(mut t) = self.flat.lock().unwrap().take() else { return };
        if !t.pass_on(parent, child) {
            rsflat::event(45);
            return;
        }
        // links to programs stay valid if the child starts with the same builtins
        if t.builtins == self.flat_builtins.load(Ordering::Acquire)
            && self
                .builtin_program_cache
                .read()
                .unwrap()
                .flat_same(&to.builtin_program_cache.read().unwrap())
        {
            t.builtins = to.flat_builtins.load(Ordering::Acquire);
        }
        *to.flat.lock().unwrap() = Some(t);
        rsflat::event(46);
    }

    /// Resolve the accounts of a transaction, validate nonce and fee payer, add up the loaded size and
    /// collect the programs. Returns false, before any side effect outside the table, if the stock path
    /// would not go on to execute the transaction or if the case is rare.
    fn flat_prepare<CB: TransactionProcessingCallback>(
        &self,
        t: &mut Table,
        x: &mut Tx,
        cb: &CB,
        tx: &impl SVMTransaction,
        checked: &CheckedTransactionDetails,
        env: &TransactionProcessingEnvironment,
    ) -> bool {
        let mut _t = rsflat::tnow();
        let builtins = self.flat_builtins.load(Ordering::Acquire);
        if x.builtins != builtins {
            let from = self.builtin_program_cache.read().unwrap();
            if from.hit_max_limit {
                return false;
            }
            x.cache.flat_start(&from);
            x.builtins = builtins;
        } else {
            x.cache.flat_reset();
        }
        if x.cache.flat_builtins() == 0 {
            return false;
        }
        let exec_env = env.program_runtime_environments.get_env_for_execution();
        if t.builtins != builtins || t.prog_env.as_ref() != Some(exec_env) {
            t.builtins = builtins;
            t.prog_env = Some(exec_env.clone());
            t.pgen += 1;
        }

        // one lookup per account key; index, records and data headers are fetched ahead
        t.stamp += 1;
        let stamp = t.stamp;
        let keys = tx.account_keys();
        let n = keys.len();
        if n > 256 || n == 0 {
            return false;
        }
        x.hashes.clear();
        for key in keys.iter() {
            let h = t.hash(key);
            prefetch(&raw const t.index[h as usize & t.mask]);
            x.hashes.push(h);
        }
        for h in &x.hashes {
            let e = t.index[*h as usize & t.mask];
            if e != 0 {
                let rec = t.recs.as_ptr().wrapping_add(e as u32 as usize - 1);
                prefetch(rec);
                prefetch(rec.cast::<u8>().wrapping_add(64));
            }
        }
        const BASE: u64 = TRANSACTION_ACCOUNT_BASE_SIZE as u64;
        let mut size = (tx.num_lookup_tables() as u64).saturating_mul(ADDRESS_LOOKUP_TABLE_BASE_SIZE as u64);
        let mut sysvar = None;
        x.idx.clear();
        x.progs.clear();
        x.v3.clear();
        x.voting.clear();
        for (i, key) in keys.iter().enumerate() {
            let r = t.record_hashed(cb, key, x.hashes[i]);
            let pgen = t.pgen;
            let rec = &mut t.recs[r as usize];
            rec.stamp = stamp;
            x.idx.push(r);
            prefetch(Arc::as_ptr(&rec.data));
            if rec.flags & (F_IXSYSVAR | F_PRESENT) == F_PRESENT {
                // only a sum above the limit is an error, so the order does not matter
                size += BASE + u64::from(rec.len);
                if rec.class == C_V3 && rec.pdata != NONE {
                    x.v3.push(r);
                }
                if rec.class >= C_VOTE {
                    x.voting.push(i as u32);
                }
            } else if rec.flags & F_IXSYSVAR != 0 {
                sysvar = Some(i);
            }
            if rec.pgen != pgen || rec.pstate != P_NONE {
                x.progs.push(r);
            }
        }
        x.version = t.version;
        if rsflat::on(rsflat::SHADOW) {
            for i in 0..n {
                t.check(cb, x.idx[i]);
            }
        }
        rsflat::lap(51, &mut _t);

        // durable nonce: the conditions of validate_transaction_nonce
        x.nonce = None;
        if let Some(address) = checked.nonce_address {
            let Some(r) = t.find(&address) else { return false };
            let Some(at) = x.idx.iter().position(|i| *i == r) else { return false };
            let rec = &t.recs[r as usize];
            if !tx.is_writable(at) || !rec.present() {
                return false;
            }
            let mut account = rec.account();
            let Some(data) = verify_nonce_account(&account, tx.recent_blockhash()) else {
                return false;
            };
            let next = DurableNonce::from_blockhash(&env.blockhash);
            if data.durable_nonce == next
                || !tx
                    .get_ix_signers(NONCED_TX_MARKER_IX_INDEX as usize)
                    .any(|signer| *signer == data.authority)
            {
                return false;
            }
            let state = NonceState::new_initialized(&data.authority, next, env.blockhash_lamports_per_signature);
            if account.set_state(&NonceVersions::new(state)).is_err() {
                return false;
            }
            x.nonce = Some((at as u32, account));
        }

        // fee payer: the conditions of validate_transaction_fee_payer
        let limits = &checked.compute_budget_and_limits;
        {
            let rec = &t.recs[x.idx[0] as usize];
            if !rec.present() || !fee_payer_load_filter(rec.lamports, &rec.owner, rec.len as usize) {
                return false;
            }
            x.payer_epoch = rec.rent_epoch;
            x.payer = rec.account();
            update_rent_exempt_status_for_account(&env.rent, &mut x.payer);
            if validate_fee_payer(
                &mut x.payer,
                0,
                &mut TransactionErrorMetrics::default(),
                &env.rent,
                limits.fee_details.total_fee(),
                env.feature_set.relax_post_exec_min_balance_check,
            )
            .is_err()
            {
                return false;
            }
        }

        // loaded accounts data size: program data of loader v3 programs, once and only if not named
        let floor = env.feature_set.loaderv3_programdata_size_floor;
        for k in 0..x.v3.len() {
            let p = t.pdata(cb, x.v3[k]);
            if p != NONE {
                let data = &mut t.recs[p as usize];
                if data.stamp != stamp && data.charge != stamp {
                    data.charge = stamp;
                    if rsflat::on(rsflat::SHADOW) {
                        t.check(cb, p);
                    }
                    let data = &t.recs[p as usize];
                    size += if floor {
                        BASE + (data.len as u64).max(UpgradeableLoaderState::size_of_programdata_metadata() as u64)
                    } else if data.present() {
                        BASE + u64::from(data.len)
                    } else {
                        0
                    };
                }
            }
        }
        if size > u64::from(limits.loaded_accounts_data_size_limit) {
            return false;
        }
        x.size = size as u32;
        x.sysvar = None;
        if let Some(i) = sysvar {
            if i == 0 || tx.is_writable(i) {
                return false;
            }
            let Ok(account) = construct_instructions_account(tx) else { return false };
            x.sysvar = Some((i as u32, account));
        }

        // programs of the top level instructions
        x.invoked = [0; 4];
        for (_, ix) in tx.program_instructions_iter() {
            let p = ix.program_id_index as usize;
            let Some(r) = x.idx.get(p) else { return false };
            let rec = &t.recs[*r as usize];
            if !rec.present() || !(C_V1..=C_NATIVE).contains(&rec.class) {
                return false;
            }
            x.invoked[p >> 6] |= 1 << (p & 63);
        }
        rsflat::lap(52, &mut _t);

        // program cache entries; from here on the transaction is executed
        x.found.clear();
        x.slow.clear();
        for k in 0..x.progs.len() {
            let r = x.progs[k];
            let rec = &mut t.recs[r as usize];
            if rec.pgen != t.pgen {
                rec.pgen = t.pgen;
                rec.prog = None;
                rec.pstate = if let Some(entry) = x.cache.flat_find(&rec.key) {
                    rec.prog = Some(entry.clone());
                    P_BUILTIN
                } else if is_loader(rec.class) {
                    P_UNKNOWN
                } else {
                    P_NONE
                };
            }
            match rec.pstate {
                P_NONE => {}
                P_BUILTIN => {
                    rec.prog.as_ref().unwrap().stats.uses.fetch_add(1, Ordering::Relaxed);
                }
                P_LOADED => x.found.push(r),
                _ => {
                    x.slow.push((r, rec.key));
                    if rec.class == C_V3 {
                        // so that a write to the program data is noticed
                        t.pdata(cb, r);
                    }
                }
            }
        }
        x.pgen = t.pgen;
        if !x.found.is_empty() {
            for r in &x.found {
                let rec = &t.recs[*r as usize];
                x.cache.flat_push(&rec.key, rec.prog.as_ref().unwrap().clone());
            }
            let global = self.global_program_cache.read().unwrap();
            global.flat_found(
                x.cache.slot(),
                x.found.iter().map(|r| t.recs[*r as usize].prog.as_ref().unwrap()),
            );
            if solana_program_runtime::solana_sbpf::prof::pre(2) {
                fetch_programs(t, &x.found);
            }
            if solana_program_runtime::solana_sbpf::prof::kf(16) {
                for (_, ix) in tx.program_instructions_iter() {
                    let rec = &t.recs[x.idx[ix.program_id_index as usize] as usize];
                    let Some(ProgramCacheEntryType::Loaded(exe)) = rec.prog.as_ref().map(|e| &e.program) else { continue };
                    let p = exe.compiled_ptr();
                    if !p.is_null() {
                        let kind = ix.data.first().map_or(256, |b| *b as u32);
                        solana_program_runtime::solana_sbpf::jit::fetch_instruction(unsafe { &*p }, kind);
                    }
                }
            }
        }
        rsflat::lap(53, &mut _t);
        true
    }

    /// A transaction that runs soon. The pointers to what it needs form a chain, one link of it is followed per transaction
    /// that still runs before: index of the table, records, headers of contents and programs, then contents and code.
    pub fn flat_look<CB: AccountLoadCallback>(&self, t: &mut Table, cb: &CB, tx: &impl SVMTransaction, distance: usize) {
        use solana_program_runtime::solana_sbpf::{jit, prof::look, program::JitProgram};
        let keys = tx.account_keys();
        if t.index.is_empty() || keys.len() > 256 {
            return;
        }
        let loaded = |rec: &Rec| match rec.prog.as_ref().map(|e| &e.program) {
            Some(ProgramCacheEntryType::Loaded(exe)) => exe.compiled_ptr(),
            _ => std::ptr::null(),
        };
        match distance {
            4 => {
                for key in keys.iter() {
                    prefetch2(&raw const t.index[t.hash(key) as usize & t.mask], 8);
                }
            }
            3 => {
                for key in keys.iter() {
                    let e = t.index[t.hash(key) as usize & t.mask];
                    if e != 0 {
                        prefetch2(t.recs.as_ptr().wrapping_add(e as u32 as usize - 1), size_of::<Rec>());
                    }
                }
            }
            2 => {
                for key in keys.iter() {
                    let r = match t.find(key) {
                        Some(r) => r,
                        None if look(4) => t.record(cb, key),
                        None => continue,
                    };
                    let rec = &t.recs[r as usize];
                    if look(1) {
                        prefetch2(Arc::as_ptr(&rec.data), 24);
                    }
                    if look(2) && let Some(e) = &rec.prog {
                        prefetch2(Arc::as_ptr(e), size_of::<ProgramCacheEntry>());
                    }
                }
            }
            _ => {
                for key in keys.iter() {
                    let Some(r) = t.find(key) else { continue };
                    let rec = &t.recs[r as usize];
                    if look(1) && !is_loader(rec.class) {
                        prefetch2(rec.data.as_ptr(), (rec.len as usize).min(512));
                    }
                    if look(2) {
                        prefetch2(loaded(rec), if loaded(rec).is_null() { 0 } else { size_of::<JitProgram>() });
                    }
                }
                if look(2) {
                    for (id, ix) in tx.program_instructions_iter() {
                        let Some(r) = t.find(id) else { continue };
                        let p = loaded(&t.recs[r as usize]);
                        if !p.is_null() {
                            jit::fetch_instruction(unsafe { &*p }, ix.data.first().map_or(256, |b| *b as u32));
                        }
                    }
                }
            }
        }
    }

    /// Loader accounts that are new or may have changed: the stock functions decide. Runs without the
    /// lock of the table, a program may have to be compiled. The transaction holds a lock on these
    /// accounts, so nobody deploys them meanwhile.
    #[cold]
    #[inline(never)]
    fn flat_programs<CB: AccountLoadCallback>(
        &self,
        x: &mut Tx,
        cb: &CB,
        env: &TransactionProcessingEnvironment,
        timings: &mut ExecuteTimings,
    ) {
        let slow = std::mem::take(&mut x.slow);
        for (r, key) in &slow {
            rsflat::count(3, 1);
            let loader = AccountLoader::new_with_loaded_accounts_capacity(None, cb, &env.feature_set, 0);
            let missing = filter_executable_program_accounts(&loader, &x.cache, std::iter::once(key));
            if missing.is_empty() {
                x.learned.push((*r, None));
                continue;
            }
            self.replenish_program_cache(
                &loader,
                missing,
                env.program_runtime_environments.get_env_for_execution(),
                &mut x.cache,
                timings,
                false, // limit_to_load_programs
                true,  // increment_usage_counter
            );
            let Some(entry) = x.cache.flat_take(key) else { continue };
            if matches!(entry.program, ProgramCacheEntryType::Loaded(_)) && x.cache.slot() >= entry.effective_slot() {
                x.learned.push((*r, Some(entry.clone())));
            }
            x.cache.flat_push(key, entry);
        }
        x.slow = slow;
        x.slow.clear();
    }

    /// Bit TABLE alone: hand the prepared transaction to the stock code that executes and commits.
    pub fn flat_load<CB: TransactionProcessingCallback>(
        &self,
        t: &mut Table,
        x: &mut Tx,
        cb: &CB,
        tx: &impl SVMTransaction,
        checked: &CheckedTransactionDetails,
        env: &TransactionProcessingEnvironment,
    ) -> Option<LoadedTransaction> {
        if !self.flat_prepare(t, x, cb, tx, checked, env) {
            return None;
        }
        let mut _t = rsflat::tnow();
        let mut accounts = Vec::with_capacity(x.idx.len());
        accounts.push((*tx.fee_payer(), x.payer.clone()));
        for i in 1..x.idx.len() {
            let rec = &t.recs[x.idx[i] as usize];
            let account = if rec.flags & (F_IXSYSVAR | F_PRESENT) == F_PRESENT {
                let mut account = rec.account();
                if tx.is_writable(i) {
                    update_rent_exempt_status_for_account(&env.rent, &mut account);
                }
                account
            } else if rec.flags & F_IXSYSVAR != 0 {
                x.sysvar.take().unwrap().1
            } else {
                let mut account = AccountSharedData::default();
                account.set_rent_epoch(RENT_EXEMPT_RENT_EPOCH);
                account
            };
            accounts.push((rec.key, account));
        }
        let nonce = x.nonce.take().map(|(at, account)| NonceInfo::new(t.recs[x.idx[at as usize] as usize].key, account));
        let limits = &checked.compute_budget_and_limits;
        let loaded = LoadedTransaction {
            accounts,
            touched_flags: Box::default(),
            fee_details: limits.fee_details,
            rollback_accounts: RollbackAccounts::new(
                nonce,
                *tx.fee_payer(),
                std::mem::take(&mut x.payer),
                x.payer_epoch,
            ),
            compute_budget: limits.budget,
            loaded_accounts_data_size: x.size,
        };
        rsflat::lap(54, &mut _t);
        Some(loaded)
    }

    /// Execute what `flat_load` returned with the stock code.
    pub fn flat_execute<CB: TransactionProcessingCallback + InvokeContextCallback>(
        &self,
        x: &mut Tx,
        cb: &CB,
        tx: &impl SVMTransaction,
        loaded: LoadedTransaction,
        env: &TransactionProcessingEnvironment,
        config: &TransactionProcessingConfig,
        timings: &mut ExecuteTimings,
    ) -> TransactionProcessingResult {
        if !x.slow.is_empty() {
            self.flat_programs(x, cb, env, timings);
        }
        let sysvar_cache = self.sysvar_cache();
        let executed = self.execute_loaded_transaction(
            cb,
            tx,
            &sysvar_cache,
            loaded,
            timings,
            &mut TransactionErrorMetrics::default(),
            &mut x.cache,
            env,
            config,
        );
        drop(sysvar_cache);
        let result = match &executed.execution_details.status {
            Err(TransactionError::InstructionError(_, InstructionError::BailOut)) => Err(TransactionError::BailOut),
            status => {
                if status.is_ok() && !executed.programs_modified_by_tx.is_empty() {
                    x.cache.merged_modified = true;
                }
                Ok(ProcessedTransaction::Executed(Box::new(executed)))
            }
        };
        self.flat_evict(x);
        result
    }

    /// same condition and call as at the end of load_and_execute_sanitized_transactions
    fn flat_evict(&self, x: &Tx) {
        if x.cache.loaded_missing || x.cache.merged_modified {
            self.global_program_cache
                .write()
                .unwrap()
                .evict_using_random_selection(90, x.cache.slot());
        }
    }

    /// Bit CONTEXT: as `flat_load`, but the accounts go straight into the arrays of the context.
    pub fn flat_fill<CB: TransactionProcessingCallback>(
        &self,
        t: &mut Table,
        x: &mut Tx,
        cb: &CB,
        tx: &impl SVMTransaction,
        checked: &CheckedTransactionDetails,
        env: &TransactionProcessingEnvironment,
    ) -> bool {
        if !self.flat_prepare(t, x, cb, tx, checked, env) {
            return false;
        }
        let mut _t = rsflat::tnow();
        let a = &mut x.parts.accounts;
        a.clear();
        a.reserve(x.idx.len());
        x.pre.clear();
        let ahead = solana_program_runtime::solana_sbpf::prof::pre(1);
        let mut sum = 0u128;
        for (i, r) in x.idx.iter().enumerate() {
            let rec = &t.recs[*r as usize];
            let writable = tx.is_writable(i);
            if i == 0 {
                let p = &x.payer;
                a.push(&rec.key, p.owner(), p.lamports(), p.rent_epoch(), p.executable(), p.data_clone());
            } else if rec.flags & (F_IXSYSVAR | F_PRESENT) == F_PRESENT {
                let mut epoch = rec.rent_epoch;
                // update_rent_exempt_status_for_account
                if writable && epoch != RENT_EXEMPT_RENT_EPOCH && env.rent.is_exempt(rec.lamports, rec.len as usize) {
                    epoch = RENT_EXEMPT_RENT_EPOCH;
                }
                if ahead && !is_loader(rec.class) {
                    let (p, n) = (rec.data.as_ptr(), (rec.len as usize).min(512));
                    let mut o = 0;
                    while o < n { prefetch(p.wrapping_add(o)); o += 64; }
                }
                a.push(&rec.key, &rec.owner, rec.lamports, epoch, rec.executable, Arc::clone(&rec.data));
            } else if rec.flags & F_IXSYSVAR != 0 {
                let (_, s) = x.sysvar.take().unwrap();
                a.push(&rec.key, s.owner(), s.lamports(), s.rent_epoch(), s.executable(), s.data_clone());
            } else {
                a.push(&rec.key, &Pubkey::default(), 0, RENT_EXEMPT_RENT_EPOCH, false, Arc::default());
            }
            sum += u128::from(a.lamports(i));
            if writable {
                x.pre.push(Pre { at: i as u32, len: a.data_len(i) as u32, lamports: a.lamports(i), owner: *a.owner(i) });
            }
        }
        x.lamports_before = sum;
        rsflat::lap(54, &mut _t);
        true
    }

    /// `execute_loaded_transaction` for the accounts of `flat_fill`. The accounts after the execution stay
    /// in `x.parts`. The status is that of the stock code; BailOut has to be handled by the caller.
    pub fn flat_run<CB: TransactionProcessingCallback + InvokeContextCallback>(
        &self,
        x: &mut Tx,
        cb: &CB,
        tx: &impl SVMTransaction,
        checked: &CheckedTransactionDetails,
        env: &TransactionProcessingEnvironment,
        config: &TransactionProcessingConfig,
        timings: &mut ExecuteTimings,
    ) -> TransactionExecutionDetails {
        let mut _t = rsflat::tnow();
        if !x.slow.is_empty() {
            self.flat_programs(x, cb, env, timings);
        }
        let sysvar_cache = self.sysvar_cache();
        let budget = checked.compute_budget_and_limits.budget;
        let mut context = TransactionContext::from_parts(
            std::mem::take(&mut x.parts),
            env.rent.clone(),
            budget.max_instruction_stack_depth,
            budget.max_instruction_trace_length,
            tx.num_instructions(),
            ComputeMeter::new(budget.compute_unit_limit),
        );
        let recording = &config.recording_config;
        let log_collector = recording.enable_log_recording.then(|| match config.log_messages_bytes_limit {
            None => LogCollector::new_ref(),
            limit => LogCollector::new_ref_with_limit(limit),
        });
        let mut executed_units = 0u64;
        let mut invoke_context = InvokeContext::new(
            &mut context,
            &mut x.cache,
            EnvironmentConfig::new(
                env.blockhash,
                env.blockhash_lamports_per_signature,
                env.alpenglow_migration_succeeded,
                cb,
                &env.feature_set,
                &env.program_runtime_environments,
                &sysvar_cache,
            ),
            log_collector.clone(),
            budget,
            self.execution_cost,
        );
        rsflat::lap(56, &mut _t);
        let result = invoke_context.process_message(tx, timings, &mut executed_units);
        rsflat::lap(24, &mut _t);
        drop(invoke_context);
        drop(sysvar_cache);

        let log_messages = log_collector
            .and_then(|logs| Rc::try_unwrap(logs).map(|logs| logs.into_inner().into_messages()).ok());

        // deconstruct_transaction
        let inner_instructions = recording.enable_cpi_recording.then(|| {
            let cpis = context.number_of_cpis_in_trace();
            let top_level = context.get_instruction_trace_length().saturating_sub(cpis);
            let mut outer: Vec<Vec<InnerInstruction>> = vec![Vec::new(); top_level];
            let parents = &mut x.parents;
            parents.clear();
            context.drain_cpis(top_level, |frame, accounts, data| {
                // callers precede callees in the trace
                let caller = frame.index_of_caller_instruction as usize;
                let at = if caller < top_level { caller } else { parents[caller - top_level] };
                parents.push(at);
                outer[at].push(InnerInstruction {
                    instruction: CompiledInstruction::new_from_raw_parts(
                        frame.program_account_index_in_tx as u8,
                        data.into_owned(),
                        accounts.iter().map(|a| a.index_in_transaction as u8).collect(),
                    ),
                    stack_height: u8::try_from(frame.nesting_level.saturating_add(1)).unwrap_or(u8::MAX),
                });
            });
            outer
        });
        let (parts, return_data, resize_delta) = context.into_parts();
        x.parts = parts;
        let a = &x.parts.accounts;

        // TransactionAccountStateInfo, verify_changes, get_uninitialized_accounts_size: an account with the
        // same balance, length and owner as before always passes and adds nothing
        let relax = env.feature_set.relax_post_exec_min_balance_check;
        let mut uninitialized = 0u64;
        let status = result
            .map_err(|(index, err)| TransactionError::InstructionError(index, err))
            .and_then(|_| {
                for pre in &x.pre {
                    let i = pre.at as usize;
                    let (lamports, len) = (a.lamports(i), a.data_len(i));
                    let pre_len = pre.len as usize;
                    if lamports == pre.lamports && len == pre_len && same(a.owner(i), &pre.owner) {
                        continue;
                    }
                    let before =
                        get_pre_exec_account_rent_state(pre.lamports, pre_len, env.rent.minimum_balance(pre_len), relax);
                    let relaxed = relax
                        && pre_len >= len
                        && before == RentState::RentExempt
                        && same(a.owner(i), &pre.owner);
                    let after = get_post_exec_account_rent_state(
                        lamports,
                        len,
                        env.rent.minimum_balance(len),
                        &before,
                        pre.lamports,
                        relaxed,
                    );
                    check_rent_state_with_account(&before, &after, a.key(i), i as IndexOfAccount)?;
                    if after == RentState::Uninitialized {
                        uninitialized += len as u64;
                    }
                }
                if a.lamports_sum() != x.lamports_before {
                    return Err(TransactionError::UnbalancedTransaction);
                }
                Ok(())
            });
        timings.details.total_account_count += a.len() as u64;
        timings.details.changed_account_count += (a.touched_count() + usize::from(!a.touched(0))) as u64;
        if !x.cache.drain_modified_entries().is_empty() && status.is_ok() {
            x.cache.merged_modified = true;
        }
        self.flat_evict(x);
        rsflat::lap(55, &mut _t);
        TransactionExecutionDetails {
            accounts_deltas: status.is_ok().then_some(AccountsDeltas {
                accounts_resize_delta: resize_delta,
                accounts_uninitialized_size: uninitialized,
            }),
            status,
            log_messages,
            inner_instructions,
            return_data: (recording.enable_return_data_recording && !return_data.data.is_empty()).then_some(return_data),
            executed_units,
        }
    }
}
