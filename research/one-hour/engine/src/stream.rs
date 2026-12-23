// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The transactions of a chain of blocks on several threads, with the results of one transaction after the other.
//!
//! **One block.** The turn of a transaction comes when every earlier transaction that shares an account lock with it is committed (Agave's locks:
//! one writer or many readers). Commits happen only at the turn. A transaction may run before its turn, on the newest results of the transactions
//! before it, committed or not. Every content of an account has a version, equal versions mean equal contents, and a run notes the versions of all
//! accounts that it names before it reads them. At the turn they are compared with the committed ones: if all are equal the run has seen what it
//! has to see and its result is committed, otherwise the transaction runs again.
//!
//! **Several blocks.** The transactions of the next blocks are taken apart and run early as well, while the present block is still running, gets its
//! footer and is frozen, and the next bank is made. None of them has its turn before its own bank is there (`open`). What a transaction can see
//! beside the accounts that it names, and why nothing wrong slips through:
//! - Clock, SlotHashes and RecentBlockhashes as accounts: the contents that they will have follow from the footer and the last hash of the block
//!   before. They are early results of the start of the block, with versions of their own; the real contents get the same version only if they are
//!   equal.
//! - Sysvars through system calls, the queue of block hashes, fees, rent, features, epoch: all of it is one object (`Look`), made in advance and
//!   compared with the real bank when that is there. If anything differs, everything that was done in advance is thrown away.
//! - Programs: a block that has written an account of a loader changes what the programs of the next block are. Then the number of the program links
//!   changes when the next block opens, and no result from before that is accepted.
//! - Addresses from lookup tables: found in advance only in tables that nobody has begun to take away. If a table was written since, the
//!   transactions that name it are resolved again by the real bank.
//! - Copies: a message that is also in a block that is not finished runs only at its turn; copies in finished blocks are in the status cache.
//!   The entries for that cache are collected and stored together: before a copy has its turn, and at the end of the block.
//! - Transactions that name a loader run only at their turn, and so do those that depend on them directly.
//! - Epoch: no block runs early across the border of an epoch.
//!
//! - Accounts that a bank stores itself: what the end of a block pays into the vote accounts that transactions name follows from its footer and is
//!   an early result like the sysvars. Whatever else a bank stores gets a new version at once, and the early runs that have read it are repeated.
//!
//! Threads: `Stream` belongs to the thread that calls it, the main thread below. It opens the blocks, and while it waits for the end of a block it is
//! a worker like the others. To link the transactions (who waits for whom) and to hand over the next block is work for one thread at a time.
//!
//! RSX_STREAM (bit mask), for tests: 2 random delays, 4 more checks, 131072 some early runs wait for the next bank. Slower only: 256 durable nonces
//! run early only on committed state of their own block, 1024 sysvar accounts are not known in advance, 2048 the main thread only links, 4096 `run`
//! waits for everything that `settle` waits for, 8192 vote accounts are not known in advance, 16384 nobody hears of what a bank stores itself,
//! 1048576 a transaction whose inputs will probably change once more never runs early. For a bank that keeps the hash trees of long accounts:
//! 524288 these are not hashed in pieces by several threads.
//! Deliberate mistakes that tests must notice, only with the feature "mistakes": 8 early results are accepted without a comparison, 16 the same for
//! looks, 32 changed programs keep their links, 64 addresses are not resolved again, 128 copies run early, 512 one account in a hundred is hashed
//! wrongly, 32768 the bank may overwrite what is not hashed yet, 65536 early runs ask an older bank for programs, 262144 nobody waits for results
//! that somebody else is telling the status cache
//! RSX_STREAM_MB size of the accounts in the table after which it begins again with none (1024)
//! RSX_STREAM_AHEAD blocks that may run before their turn (3; 0: one block after the other)   RSX_STREAM_WIN transactions that may run early (2048)
//! RSX_STREAM_RESTART after so many blocks everything done in advance is thrown away (0: never)   RSX_STREAM_TRACE file for the times of all work

use {
    super::large::Large,
    agave_transaction_view::transaction_view::UnsanitizedTransactionView,
    bytes::Bytes,
    serde_json::{Value, json},
    solana_account::{AccountSharedData, ReadableAccount},
    solana_cost_model::{cost_model::CostModel, transaction_cost::TrackedCost},
    solana_entry::entry::{EntryVerificationData, EntryView},
    solana_hash::Hash,
    solana_program_runtime::solana_sbpf::halt,
    solana_pubkey::Pubkey,
    solana_runtime::{
        bank::{
            Bank, LoadAndExecuteTransactionsOutput, TxExecutionGuard,
            flat::wave::{LOGS_LATER, Look, Ran, Status, Sums, Tables, Tail, Tally},
        },
        transaction_execution::check_block_cost_limits,
    },
    solana_runtime_transaction::{runtime_transaction::ReplayTransaction as Tx, transaction_meta::TransactionMeta as _},
    solana_svm::{
        flat::{Tx as Object, wave::Wave},
        rollback_accounts::RollbackAccounts,
        transaction_commit_result::TransactionCommitResult,
        transaction_error_metrics::TransactionErrorMetrics,
        transaction_processing_result::{ProcessedTransaction, TransactionProcessingResult},
        transaction_processor::{ExecutionRecordingConfig, TransactionProcessingConfig},
    },
    solana_svm_timings::ExecuteTimings,
    solana_svm_transaction::svm_message::{SVMMessage as _, SVMStaticMessage as _},
    solana_transaction::TransactionVerificationMode::{FullVerification, HashOnly},
    solana_transaction_error::TransactionError,
    std::{
        cell::UnsafeCell,
        cmp::Reverse,
        collections::VecDeque,
        hint::spin_loop,
        ptr::null_mut,
        sync::{
            Arc, Condvar, Mutex,
            atomic::{
                AtomicBool, AtomicPtr, AtomicU8, AtomicU32, AtomicU64, AtomicUsize,
                Ordering::{AcqRel, Acquire, Relaxed, Release, SeqCst},
            },
        },
        thread::JoinHandle,
    },
};

pub type View = UnsanitizedTransactionView<Bytes>;
/// (index of the account key, new contents)
pub type Writes = Vec<(u32, AccountSharedData)>;

/// why a block is not valid
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invalid {
    Chain,
    Transaction(TransactionError),
}
impl From<TransactionError> for Invalid {
    fn from(e: TransactionError) -> Self {
        Self::Transaction(e)
    }
}
impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Chain => write!(f, "the chain of hashes is broken"),
            Self::Transaction(e) => write!(f, "{e:?}"),
        }
    }
}

/// Gets the result of every transaction when it is committed, on the thread that has committed it: not in the order of the block.
pub trait Results: Send + Sync {
    fn give(&self, slot: u64, index: usize, tx: &Tx, result: TransactionCommitResult, writes: Writes);
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub recording: ExecutionRecordingConfig,
    /// check signatures
    pub signatures: bool,
    /// a transaction that cannot be charged makes the block invalid
    pub strict: bool,
    /// what every worker does first
    pub ready: fn(),
}

const JITTER: u64 = 2;
const AUDIT: u64 = 4;
const ANY_VERSION: u64 = 8;
const ANY_LOOK: u64 = 16;
const OLD_PROGRAMS: u64 = 32;
const OLD_ADDRESSES: u64 = 64;
const COPIES: u64 = 128;
const NONCES: u64 = 256;
const BAD_HASH: u64 = 512;
const NO_SYSVARS: u64 = 1024;
const IDLE_MAIN: u64 = 2048;
const AT_ONCE: u64 = 4096;
const NO_VOTES: u64 = 8192;
const DEAF: u64 = 16384;
const LATE_HASH: u64 = 32768;
const OLD_BANK: u64 = 65536;
const HOLD: u64 = 131_072;
const TELL_AT_ONCE: u64 = 262_144;
const WHOLE: u64 = 524_288;
const NO_DOUBT: u64 = 1_048_576;
const MISTAKES: u64 = ANY_VERSION | ANY_LOOK | OLD_PROGRAMS | OLD_ADDRESSES | COPIES | BAD_HASH | LATE_HASH | OLD_BANK | TELL_AT_ONCE;

#[derive(Clone, Copy)]
struct Options {
    bits: u64,
    ahead: u32,
    window: usize,
    restart: u32,
    bytes: u64,
    seed: u64,
    trace: bool,
    set: Settings,
}
impl Options {
    fn has(&self, bit: u64) -> bool {
        self.bits & bit != 0
    }
}
fn env(name: &str, default: u64) -> u64 {
    std::env::var(name).map_or(default, |v| v.parse().unwrap_or_else(|_| panic!("{name}={v} is not a number")))
}
#[inline(always)]
fn tsc() -> u64 {
    unsafe { std::arch::x86_64::_rdtsc() }
}

/// limit for the log of one transaction, as in Agave's replay
const LOG_LIMIT: Option<usize> = Some(10_000);
/// signatures that are checked together
const GROUP: u32 = 8;
/// bytes of large accounts that results which are not committed may keep alive
const MAY_HOLD: usize = 256 << 20;
/// free records for accounts that a bank stores itself, beside those for the transactions of a block
const MARGIN: usize = 1 << 14;
/// when the accounts in the table are larger than this it begins again with none
const MOST_MB: u64 = 1024;
/// vote accounts that are followed, and for so many blocks after a transaction has named them
const VOTES: usize = 16;
const FOLLOWED: u32 = 16;

// A transaction has a number: that of its block in the line (from 1), and its place in the block (from 1; 0 is the start of the block).
const SHIFT: u32 = 17;
const PLACES: usize = (1 << SHIFT) - 2;
/// a line ends before its numbers do
const LAST: u32 = 32_000;
/// Blocks of a line that are in memory at the same time; a power of two.
const RING: usize = 8;
fn number(i: u32) -> u32 {
    i >> SHIFT
}
fn place(i: u32) -> usize {
    (i & ((1 << SHIFT) - 1)) as usize
}
const NIL: u32 = u32::MAX - 1;
const CLOSED: u32 = u32::MAX;

/// A value that belongs to one thread at a time; which one follows from the states below.
struct Cell<T>(UnsafeCell<T>);
unsafe impl<T: Send> Sync for Cell<T> {}
impl<T> Cell<T> {
    fn new(t: T) -> Self {
        Self(UnsafeCell::new(t))
    }
    /// Safety: the value belongs to the caller.
    #[allow(clippy::mut_from_ref)]
    unsafe fn get(&self) -> &mut T {
        unsafe { &mut *self.0.get() }
    }
    /// Safety: nobody writes the value at the moment.
    unsafe fn see(&self) -> &T {
        unsafe { &*self.0.get() }
    }
}
/// no other value in these cache lines
#[derive(Default)]
#[repr(align(128))]
struct Pad<T>(T);
impl<T> std::ops::Deref for Pad<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

struct Bits(Vec<AtomicU64>);
impl Bits {
    fn new(n: usize) -> Self {
        Self((0..n / 64 + 1).map(|_| AtomicU64::new(0)).collect())
    }
    fn set(&self, i: usize) {
        self.0[i / 64].fetch_or(1 << (i & 63), AcqRel);
    }
    fn get(&self, i: usize) -> bool {
        self.0[i / 64].load(Acquire) >> (i & 63) & 1 != 0
    }
    /// true: the caller has cleared it
    fn clear(&self, i: usize) -> bool {
        let bit = 1 << (i & 63);
        self.0[i / 64].fetch_and(!bit, AcqRel) & bit != 0
    }
}

// life of a transaction
const BLOCKED: u8 = 0; // it has not run
const CLAIMED: u8 = 1; // a worker is going to run it early, nothing was read yet
const RUNNING: u8 = 2; // early run; the versions in `seen` were noted before the first read
const SAVING: u8 = 3; // the early run is over, its worker stores the result
const DONE: u8 = 4; // early result in `res`
const STOLEN: u8 = 5; // the early run has become useless, somebody else runs the transaction
const REFUSED: u8 = 6; // as BLOCKED, but it runs only at its turn
const TURN: u8 = 8; // flag: every earlier transaction with a common lock is committed, and the block is open

#[repr(align(64))]
struct Node {
    state: AtomicU8,
    /// reads committed state only
    lone: AtomicBool,
    /// names a loader: it may change what a program is
    loader: AtomicBool,
    /// it never runs early: a loader, a copy, or behind a loader
    tied: AtomicBool,
    /// some run is over
    ran: AtomicBool,
    /// earlier transactions that are not committed, 1 while it is not linked, 1 while the block is not open
    pending: AtomicU32,
    /// first one in the list of those that wait for this one (index in `edges`); CLOSED once it is committed
    succ: AtomicU32,
    /// an earlier transaction that this one had better wait for (a hint)
    hold: AtomicU32,
    /// 1: the early run has read something that is out of date by now, 2: it was stopped
    cut: AtomicU32,
    /// candidates that wait for this one, and the next one in the list in which this one waits
    waiters: AtomicU32,
    next: AtomicU32,
    /// record * 2 + writable for the account keys in order, then record * 2 for ProgramData accounts that it may read
    locks: Cell<Vec<u32>>,
    /// versions of these accounts before the last run
    seen: Cell<Vec<AtomicU32>>,
    res: Cell<Option<Box<Kept>>>,
    /// keys with an entry of this transaction in `Lists::spec`
    put: Cell<Vec<u32>>,
}
/// a result that is not committed; `versions` of what it writes
struct Kept {
    how: How,
    writes: Writes,
    versions: Vec<u32>,
    took: u64,
    held: usize,
}
#[allow(clippy::large_enum_variant)]
enum How {
    Stock(LoadAndExecuteTransactionsOutput),
    Flat(Ran),
}

/// result for one account that is not committed
struct Spec {
    tx: u32,
    version: u32,
    account: AccountSharedData,
}
struct Locker {
    tx: u32,
    pos: u16,
}
/// all in the order of the transactions; `writers` are those lockers that may write
#[derive(Default)]
struct Lists {
    spec: Vec<Spec>,
    lockers: Vec<Locker>,
    writers: Vec<Locker>,
}
/// What the scheduler knows about an account, by the number of its record in the table. The record has the version of the committed contents
/// and `gate`: bit 0 locks the lists, the number above it is the length of `spec`.
#[repr(align(64))]
struct Acct {
    /// how many transactions with a write lock have run, and how many of them have really written
    runs: AtomicU32,
    wrote: AtomicU32,
    /// no transaction before this one that is not finished has a write lock (a hint)
    first: AtomicU32,
    /// The block (`serial`) that has written this account and still has to hash the last contents, 0: none.
    own: AtomicU32,
    /// the line that the lists belong to
    line: AtomicU32,
    lists: Cell<Lists>,
}
fn accounts(n: usize) -> Arc<Vec<Acct>> {
    let new = || Acct { runs: 0.into(), wrote: 0.into(), first: NIL.into(), own: 0.into(), line: 0.into(), lists: Cell::new(Lists::default()) };
    Arc::new((0..n).map(|_| new()).collect())
}
fn equal(a: &AccountSharedData, b: &AccountSharedData) -> bool {
    a.lamports() == b.lamports()
        && a.data().len() == b.data().len()
        && a.owner() == b.owner()
        && a.executable() == b.executable()
        && a.rent_epoch() == b.rent_epoch()
        && (a.data().as_ptr() == b.data().as_ptr() || a.data() == b.data())
}
/// an account that the block has written: record + 1 (0: not there yet), contents before the first write
struct Dirty {
    record: AtomicU32,
    before: Cell<Option<(Pubkey, AccountSharedData)>>,
}

// taken apart by a worker
const READY: u8 = 1;
/// only the bank of the block can say what this transaction is
const LATER: u8 = 2;
/// flag in `next_v`: the bank of the block is there
const OPEN: u32 = 1 << 31;

struct Block {
    slot: u64,
    entries: Vec<EntryVerificationData>,
    views: Vec<View>,
    tail: Option<Tail>,
    /// upper limit for the accounts that the transactions name
    keys: usize,

    // set before others see the block
    number: u32,
    /// not used twice as long as the process lives (well, 4 billion blocks)
    serial: u32,
    /// the open block when this one was handed over, and how many lookup tables were written until then
    since: u32,
    tables: usize,
    look: Option<Look>,
    /// records of sysvar accounts and the versions of what they will be
    sysvars: Vec<(u32, u32)>,

    /// by place; number 0 stands for the start of the block
    nodes: Vec<Node>,
    tx: Vec<Cell<Option<Tx>>>,
    parsed: Vec<AtomicU8>,
    /// kind of every transaction, and the way behind it: its own cost and the longest one of those that wait for it (0: not known yet)
    kinds: Vec<AtomicU64>,
    way: Vec<AtomicU32>,
    edges: Vec<AtomicU64>,
    costs: Vec<Cell<Option<TrackedCost>>>,
    /// the turn has come: with an early result, without one | candidates for an early run, results that are out of date | candidates in a
    /// waiting list, early results, early runs that are going on, commits
    fast: Bits,
    ready: Bits,
    cand: Bits,
    redo: Bits,
    parked: Bits,
    stored: Bits,
    active: Bits,
    committed: Bits,
    /// durable nonces that become candidates when the block opens
    nonces: Cell<Vec<u32>>,

    // work that is given out with counters: next one, and how much is left
    next_v: Pad<AtomicU32>,
    next_s: Pad<AtomicU32>,
    signatures: Pad<AtomicU32>,
    left: Pad<AtomicU32>,
    linked: Pad<AtomicU32>,
    /// everything before this place is committed
    first: Pad<AtomicU32>,
    /// chain of the entries: 0 not checked, 1 being checked, 2 right
    chain: Pad<AtomicU8>,
    /// the results of all transactions are in the status cache; numbers as above
    told: Pad<AtomicU8>,
    /// transactions whose cost is counted; the flag is the lock
    counted: Pad<AtomicU32>,
    counting: AtomicBool,

    /// Accounts to hash. `dirty`: written by the block, in the order of the first writes; `last`: record + 1 of those that nobody is going to
    /// write any more. `settled` counts contents, two for every account: before the first write and after the last one.
    dirty: Vec<Dirty>,
    dirty_len: Pad<AtomicU32>,
    dirty_at: Pad<AtomicU32>,
    last: Vec<AtomicU32>,
    last_len: Pad<AtomicU32>,
    last_at: Pad<AtomicU32>,
    scan_at: Pad<AtomicU32>,
    sweep_at: Pad<AtomicU32>,
    settled: Pad<AtomicU32>,
    /// last contents of accounts that the bank has overwritten since, and how many
    late: Mutex<Vec<(Pubkey, Option<AccountSharedData>)>>,
    late_len: Pad<AtomicU32>,
    /// workers whose sums have been added to the bank
    flush_at: Pad<AtomicU32>,
    flushed: Pad<AtomicU32>,

    dead: AtomicBool,
    why: Mutex<Option<Invalid>>,
}

/// A block on its way to the workers. Making it is most of the work, so do that on another thread.
pub struct Next(Box<Block>);
impl Next {
    /// `entries`: all but the last tick. Without `tail` the next block cannot begin before the end of this one.
    pub fn new<'a>(slot: u64, entries: impl Iterator<Item = &'a EntryView<Bytes>>, tail: Option<Tail>) -> Self {
        let (entries, views): (Vec<EntryVerificationData>, Vec<_>) = entries.map(|e| (e.into(), e.transactions.iter().cloned())).unzip();
        Self::with(slot, entries, views.into_iter().flatten().collect(), tail)
    }
    /// for tests: transactions without entries, so without a chain of hashes
    pub fn of_views(slot: u64, views: Vec<View>, tail: Option<Tail>) -> Self {
        Self::with(slot, vec![], views, tail)
    }
    fn with(slot: u64, entries: Vec<EntryVerificationData>, views: Vec<View>, tail: Option<Tail>) -> Self {
        let n = views.len();
        let keys = views
            .iter()
            .map(|v| {
                usize::from(v.num_static_account_keys())
                    + usize::from(v.total_writable_lookup_accounts())
                    + usize::from(v.total_readonly_lookup_accounts())
            })
            .sum::<usize>();
        let zeros = |n: usize| (0..n).map(|_| AtomicU32::new(0)).collect::<Vec<_>>();
        let node = || Node {
            state: BLOCKED.into(),
            lone: false.into(),
            loader: false.into(),
            tied: false.into(),
            ran: false.into(),
            pending: 2.into(),
            succ: NIL.into(),
            hold: NIL.into(),
            cut: 0.into(),
            waiters: NIL.into(),
            next: NIL.into(),
            locks: Cell::new(vec![]),
            seen: Cell::new(vec![]),
            res: Cell::new(None),
            put: Cell::new(vec![]),
        };
        Self(Box::new(Block {
            slot,
            entries,
            views,
            tail,
            keys,
            number: 0,
            serial: 0,
            since: 0,
            tables: 0,
            look: None,
            sysvars: vec![],
            nodes: (0..=n).map(|_| node()).collect(),
            tx: (0..=n).map(|_| Cell::new(None)).collect(),
            parsed: (0..=n).map(|_| 0.into()).collect(),
            kinds: (0..=n).map(|_| 0.into()).collect(),
            way: zeros(n + 1),
            // a lock waits for at most one writer, and a reader for at most one later writer; every account can have a ProgramData account
            edges: (0..4 * keys + 1).map(|_| 0.into()).collect(),
            costs: (0..=n).map(|_| Cell::new(None)).collect(),
            fast: Bits::new(n),
            ready: Bits::new(n),
            cand: Bits::new(n),
            redo: Bits::new(n),
            parked: Bits::new(n),
            stored: Bits::new(n),
            active: Bits::new(n),
            committed: Bits::new(n),
            nonces: Cell::new(vec![]),
            next_v: Pad::default(),
            next_s: Pad::default(),
            signatures: Pad((n as u32).into()),
            left: Pad((n as u32).into()),
            linked: Pad::default(),
            first: Pad(1.into()),
            chain: Pad::default(),
            told: Pad::default(),
            counted: Pad::default(),
            counting: false.into(),
            dirty: (0..keys).map(|_| Dirty { record: 0.into(), before: Cell::new(None) }).collect(),
            dirty_len: Pad::default(),
            dirty_at: Pad::default(),
            last: zeros(keys),
            last_len: Pad::default(),
            last_at: Pad::default(),
            scan_at: Pad::default(),
            sweep_at: Pad::default(),
            settled: Pad::default(),
            late: Mutex::default(),
            late_len: Pad::default(),
            flush_at: Pad::default(),
            flushed: Pad::default(),
            dead: false.into(),
            why: Mutex::default(),
        }))
    }
    pub fn slot(&self) -> u64 {
        self.0.slot
    }
    /// for tests: another end of the block than the real one
    pub fn tail(&mut self) -> &mut Option<Tail> {
        &mut self.0.tail
    }
}

impl Block {
    fn n(&self) -> usize {
        self.views.len()
    }
    fn tx(&self, p: usize) -> &Tx {
        unsafe { self.tx[p].see() }.as_ref().unwrap()
    }
    fn look(&self) -> &Look {
        self.look.as_ref().unwrap()
    }
    fn id(&self, p: usize) -> u32 {
        self.number << SHIFT | p as u32
    }
    /// The block is invalid. Whoever sees `dead` stops; what is committed so far dies with the bank.
    fn fail(&self, e: impl Into<Invalid>) {
        self.why.lock().unwrap().get_or_insert(e.into());
        self.dead.store(true, Release);
    }
    /// every transaction is committed, and every account that they have written has added both of its hashes
    fn is_hashed(&self) -> bool {
        self.left.load(Acquire) == 0 && self.settled.load(Acquire) == 2 * self.dirty_len.load(Acquire)
    }
    /// what the block still waits for: transactions, signatures, chain of hashes, status cache, costs, accounts that are hashed and that have to be, sums
    fn state(&self) -> [u32; 8] {
        let [left, signatures, counted, settled, dirty, flushed] =
            [&self.left, &self.signatures, &self.counted, &self.settled, &self.dirty_len, &self.flushed].map(|x| x.load(Acquire));
        [left, signatures, self.chain.load(Acquire).into(), self.told.load(Acquire).into(), counted, settled, dirty, flushed]
    }
    fn is_done(&self, workers: usize) -> bool {
        self.is_hashed()
            && self.signatures.load(Acquire) == 0
            && self.chain.load(Acquire) == 2
            && self.told.load(Acquire) == 2
            && self.counted.load(Acquire) as usize == self.n()
            && self.flushed.load(Acquire) as usize == workers
    }
}

/// Blocks that share one table of accounts, from a start or a restart to the next one.
struct Line {
    /// number of the line, from 1
    id: u32,
    w: Arc<Wave>,
    spare: Spare,
    o: Options,
    front: Arc<Mutex<Front>>,
    /// the main thread waits for `front`
    wanted: Pad<AtomicBool>,
    /// the transaction that is linked next
    link_at: Pad<AtomicU32>,
    /// the block whose transactions are all committed, so that its bank stores accounts itself
    ending: Pad<AtomicU32>,
    /// the early run of the main thread, 0: none
    main_early: Pad<AtomicU32>,
    acct: Arc<Vec<Acct>>,
    /// kind of transactions << 32 | ticks / 64 that the last ones have taken
    prices: Arc<Vec<AtomicU64>>,
    /// what each worker has to add to the counters and to the hash of the open block
    sums: Vec<Pad<Cell<(Tally, Sums)>>>,
    /// results that each worker has not told the status cache
    status: Vec<Pad<Mutex<Vec<Status>>>>,
    /// held while somebody tells it
    telling: Mutex<()>,
    /// blocks by number; those before `open` are finished, `open` is the one whose bank is there, up to `known` they may run early
    ring: [AtomicPtr<Block>; RING],
    open: Pad<AtomicU32>,
    known: Pad<AtomicU32>,
    /// The block whose bank says what programs are. It moves before the links to programs do: whoever sees new links knows whether his bank is older.
    era: Pad<AtomicU32>,
    /// tests: workers that wait, see `hold`
    holding: Pad<AtomicU32>,
    bank: Mutex<(Arc<Bank>, u32)>,
    results: Arc<dyn Results>,
    /// bytes in results that are not committed; early runs that were given up and are not over yet
    held: Pad<AtomicUsize>,
    lost: Pad<AtomicU32>,
    /// large accounts of a block (its number), and how many of them have pieces that nobody has taken
    large: Mutex<Vec<(u32, Arc<Large>)>>,
    large_open: Pad<AtomicU32>,
    stop: AtomicBool,
    /// A block is freed when every worker has begun something new since it was finished: `clock` is the time, `passed` what a worker has seen.
    clock: Pad<AtomicU32>,
    passed: Vec<Pad<AtomicU32>>,
}

impl Line {
    /// Only for blocks that are not finished, or that were not finished when the caller began its present piece of work.
    fn block(&self, number: u32) -> &Block {
        unsafe { &*self.ring[number as usize % RING].load(Acquire) }
    }
    fn node(&self, i: u32) -> (&Block, &Node) {
        let b = self.block(number(i));
        (b, &b.nodes[place(i)])
    }
    /// Is transaction i committed? The question comes before any other use of an earlier transaction: its block may be gone.
    fn is_closed(&self, i: u32) -> bool {
        number(i) < self.open.load(Acquire) || self.node(i).1.succ.load(Acquire) == CLOSED
    }
    /// the lists of an account under its lock
    fn with<T>(&self, r: u32, f: impl FnOnce(&mut Lists) -> T) -> T {
        self.w.lock(r);
        let lists = unsafe { self.acct[r as usize].lists.get() };
        let t = f(lists);
        self.w.unlock(r, (lists.spec.len() as u32) << 1);
        t
    }
    /// Called at the turn of a transaction: are the versions that its run has read the committed ones? (At any other time a hint.)
    fn same(&self, n: &Node) -> bool {
        let (locks, seen) = unsafe { (n.locks.see(), n.seen.see()) };
        locks.iter().zip(seen).all(|(l, s)| self.w.version(l >> 1).load(Acquire) == s.load(Relaxed))
    }
    /// version of what transaction i would read now: the result of the nearest earlier transaction that writes the account, else the committed one
    fn view(&self, i: u32, r: u32) -> u32 {
        if self.w.gate(r).load(Acquire) == 0 {
            return self.w.version(r).load(Acquire);
        }
        self.with(r, |a| a.spec.iter().rev().find(|e| e.tx < i).map_or_else(|| self.w.version(r).load(Acquire), |e| e.version))
    }
    /// hint: would an early run of i read something else now?
    fn is_stale(&self, i: u32, n: &Node) -> bool {
        let lone = n.lone.load(Relaxed);
        let (locks, seen) = unsafe { (n.locks.see(), n.seen.see()) };
        locks.iter().zip(seen).any(|(l, s)| {
            let r = l >> 1;
            s.load(Relaxed) != if lone { self.w.version(r).load(Acquire) } else { self.view(i, r) }
        })
    }
    /// `version` of an account is what the transactions after i see now, up to the next one that writes it: mark their early results
    fn poke(&self, a: &Lists, i: u32, version: u32) {
        let from = a.lockers.partition_point(|x| x.tx <= i);
        let next = a.spec.get(a.spec.partition_point(|e| e.tx <= i)).map_or(u32::MAX, |e| e.tx);
        let mut at: Option<&Block> = None;
        for x in &a.lockers[from..] {
            if x.tx > next {
                break;
            }
            let b = match at {
                Some(b) if b.number == number(x.tx) => b,
                _ => at.insert(self.block(number(x.tx))),
            };
            let (p, old) = (place(x.tx), |n: &Node| unsafe { n.seen.see() }[usize::from(x.pos)].load(Relaxed) != version);
            let n = &b.nodes[p];
            if b.active.get(p) && !n.lone.load(Relaxed) && old(n) {
                n.cut.store(1, Relaxed);
            }
            if b.stored.get(p) && n.state.load(Acquire) == DONE && old(n) {
                b.redo.set(p);
            }
        }
    }
    /// i is committed, or it has an early result that nobody doubts at the moment
    fn is_quiet(&self, i: u32) -> bool {
        if self.is_closed(i) {
            return true;
        }
        let (b, n) = self.node(i);
        n.state.load(Acquire) & !TURN == DONE && !b.redo.get(place(i))
    }
    /// The last contents that the block has written into an account, for whoever hashes them. None: somebody else has them.
    fn take_own(&self, b: &Block, r: u32) -> Option<(Pubkey, Option<AccountSharedData>)> {
        let own = &self.acct[r as usize].own;
        if own.load(Relaxed) != b.serial {
            return None;
        }
        self.w.current_if(r, || own.compare_exchange(b.serial, 0, AcqRel, Relaxed).is_ok())
    }
    /// The bank is going to store account r itself. It takes the contents of now for the old ones, so they have to be hashed as the last ones of the
    /// transactions.
    fn leaving(&self, r: u32) {
        if self.acct[r as usize].own.load(Acquire) == 0 || self.o.has(LATE_HASH) {
            return;
        }
        let b = self.block(self.open.load(Acquire));
        if let Some(x) = self.take_own(b, r) {
            b.late.lock().unwrap().push(x);
            b.late_len.fetch_add(1, AcqRel);
        }
    }
    /// The bank has stored account r itself: early runs of the next blocks have read something else, unless this was foreseen.
    fn moved(&self, r: u32, version: u32, account: &AccountSharedData) {
        if self.acct[r as usize].line.load(Acquire) != self.id || self.o.has(DEAF) {
            return;
        }
        let start = (self.open.load(Acquire) + 1) << SHIFT;
        let mut old = None;
        self.with(r, |a| match a.spec.binary_search_by_key(&start, |e| e.tx) {
            // The bank changes sysvars more than once on the way to the next block, vote accounts only once.
            Ok(k) if solana_sdk_ids::vote::check_id(account.owner()) => {
                if a.spec[k].version != version {
                    old = Some(std::mem::replace(&mut a.spec[k], Spec { tx: start, version, account: account.clone() }));
                    self.poke(a, start, version);
                }
            }
            Ok(_) => {}
            Err(_) => self.poke(a, start - 1, version),
        });
        drop(old);
    }
    /// a hint: is there a transaction to link, or room for one more block?
    fn is_waiting(&self) -> (bool, bool) {
        let (at, known) = (self.link_at.load(Acquire), self.known.load(Acquire));
        if number(at) <= known {
            let (b, p) = (self.block(number(at)), place(at));
            return (p > b.n() || b.parsed[p].load(Acquire) == READY, false);
        }
        (false, known - self.open.load(Acquire).min(known) < self.o.ahead && known + 1 < LAST)
    }
    /// i has a result that nobody doubts, or is committed: those that waited for it are candidates again. Waiting is only a hint: whoever is
    /// forgotten here runs when its turn comes.
    fn wake(&self, n: &Node) {
        if n.waiters.load(SeqCst) == NIL {
            return;
        }
        let mut i = n.waiters.swap(NIL, SeqCst);
        while i != NIL {
            let (b, n) = self.node(i);
            let next = n.next.load(Relaxed);
            b.parked.clear(place(i));
            b.cand.set(place(i));
            i = next;
        }
    }
    /// i is in no list and belongs to the caller; it waits for q
    fn park(&self, i: u32, q: u32) {
        let (b, n) = self.node(i);
        let of = self.node(q).1;
        b.parked.set(place(i));
        let mut head = of.waiters.load(Relaxed);
        loop {
            n.next.store(head, Relaxed);
            match of.waiters.compare_exchange_weak(head, i, SeqCst, Relaxed) {
                Ok(_) => break,
                Err(h) => head = h,
            }
        }
        // a transaction that reads committed state only is not helped by an early result
        if if n.lone.load(Relaxed) { of.succ.load(SeqCst) == CLOSED } else { self.is_quiet(q) } {
            self.wake(of);
        }
    }
    /// a guess that decides only the order of early work: an earlier transaction that will probably still change something that i reads
    fn wait_for(&self, i: u32, n: &Node) -> Option<u32> {
        let lone = n.lone.load(Relaxed);
        for l in unsafe { n.locks.see() } {
            let a = &self.acct[(l >> 1) as usize];
            if a.first.load(Acquire) >= i {
                continue;
            }
            let found = self.with(l >> 1, |s| {
                let k = s.writers.partition_point(|x| x.tx < i);
                for x in s.writers[..k].iter().rev() {
                    if self.is_closed(x.tx) {
                        return None;
                    }
                    let quiet = self.is_quiet(x.tx);
                    if s.spec.binary_search_by_key(&x.tx, |e| e.tx).is_ok() {
                        return (!quiet || lone).then_some(x.tx);
                    }
                    // a payer always writes, others as often as they did so far
                    if !quiet && (x.pos == 0 || a.wrote.load(Relaxed) * 2 > a.runs.load(Relaxed)) {
                        return Some(x.tx);
                    }
                }
                None
            });
            if found.is_some() {
                return found;
            }
        }
        None
    }
    /// Is an early run of i worth it now? True: the caller has to run it.
    fn claim(&self, i: u32, doubt: bool) -> bool {
        let (b, n) = self.node(i);
        let p = place(i);
        let begin = |from: u8| n.state.compare_exchange(from, CLAIMED, AcqRel, Relaxed).is_ok();
        if b.redo.get(p) {
            let hold = n.hold.load(Relaxed);
            if !doubt && hold != NIL && !self.is_quiet(hold) {
                return false;
            }
            if n.cut.load(Relaxed) != 2 && !self.is_stale(i, n) {
                b.redo.clear(p);
                if self.is_stale(i, n) {
                    b.redo.set(p);
                } else {
                    self.wake(n);
                }
                return false;
            }
        } else if !doubt {
            // never run: whoever takes the bit decides, so it is looked at once per transaction that blocks it
            if !b.cand.clear(p) || n.state.load(Acquire) != BLOCKED {
                return false;
            }
            if let Some(q) = self.wait_for(i, n) {
                self.park(i, q);
                return false;
            }
            return begin(BLOCKED);
        }
        if !doubt && let Some(q) = self.wait_for(i, n) {
            n.hold.store(q, Relaxed);
            return false;
        }
        if b.cand.clear(p) || (doubt && b.parked.clear(p)) { begin(BLOCKED) } else { b.redo.clear(p) && begin(DONE) }
    }
    /// The last predecessor of a transaction is committed: the versions of everything that it can read are final now, because each later writer
    /// waits for it. True: it belongs to the caller. False: the worker that runs it early will finish it.
    fn release(&self, b: &Block, p: usize) -> bool {
        let n = &b.nodes[p];
        match n.state.fetch_or(TURN, AcqRel) {
            BLOCKED | REFUSED => true,
            DONE => {
                b.redo.clear(p);
                true
            }
            CLAIMED | SAVING => false,
            RUNNING => {
                if self.o.has(ANY_VERSION) || self.same(n) {
                    return false;
                }
                let mine = n.state.compare_exchange(RUNNING | TURN, STOLEN, AcqRel, Acquire).is_ok();
                if mine {
                    self.lost.fetch_add(1, AcqRel);
                    n.cut.store(1, Relaxed);
                }
                mine
            }
            s => panic!("state {s}"),
        }
    }
    /// The turn of a transaction has come and it belongs to the caller; let any worker finish it.
    fn offer(&self, b: &Block, p: usize) {
        // an early result is cheap to finish and may free others
        if unsafe { b.nodes[p].res.see() }.is_some() { &b.fast } else { &b.ready }.set(p);
    }
    /// take the member with the longest way behind it, of the first 64 (a block can have thousands that are ready)
    fn top(&self, b: &Block, bits: &Bits, like: u64) -> Option<usize> {
        let from = b.first.load(Relaxed) as usize / 64;
        loop {
            let (mut best, mut same, mut left) = (None, None, 64);
            for (w, x) in bits.0.iter().enumerate().skip(from) {
                let mut v = x.load(Relaxed);
                left -= v.count_ones() as i32;
                while v != 0 {
                    let p = w * 64 + v.trailing_zeros() as usize;
                    v &= v - 1;
                    let x = Some((b.way[p].load(Relaxed), Reverse(p)));
                    best = best.max(x);
                    if like != 0 && b.kinds[p].load(Relaxed) == like {
                        same = same.max(x);
                    }
                }
                if left <= 0 {
                    break;
                }
            }
            let (far, Reverse(mut p)) = best?;
            // among those with nearly the longest way the kind that this worker has run last: its code and data are in the cache
            if let Some((x, Reverse(k))) = same
                && x >= far - far / 4
            {
                p = k;
            }
            if bits.clear(p) {
                return Some(p);
            }
        }
    }
    /// every transaction of the block is linked
    fn ways(&self, b: &Block) {
        for p in (1..=b.n()).rev() {
            let (mut e, mut far) = (b.nodes[p].succ.load(Acquire), 0);
            while e < NIL {
                let x = b.edges[e as usize].load(Relaxed);
                far = far.max(b.way[x as u32 as usize].load(Relaxed));
                e = (x >> 32) as u32;
            }
            let kind = b.kinds[p].load(Relaxed);
            let price = self.prices[(kind >> 52) as usize].load(Relaxed);
            // 4000: about 60 us
            b.way[p].store(far + if price >> 32 == kind & 0xffff_ffff { price as u32 } else { 4000 }, Relaxed);
        }
    }
    fn learn(&self, kind: u64, ticks: u64) {
        let price = &self.prices[(kind >> 52) as usize];
        let (old, t) = (price.load(Relaxed), (ticks >> 6).clamp(1, 1 << 20));
        let new = if old >> 32 == kind & 0xffff_ffff { ((old & 0xffff_ffff) * 3 + t) / 4 } else { t };
        price.store(kind << 32 | new, Relaxed);
    }
    /// `p` has a write lock and is the first one of the block that has written the account
    fn dirty(&self, b: &Block, r: u32, before: Option<(Pubkey, AccountSharedData)>) {
        self.acct[r as usize].own.store(b.serial, Release);
        let d = &b.dirty[b.dirty_len.fetch_add(1, AcqRel) as usize];
        unsafe { *d.before.get() = before };
        d.record.store(r + 1, Release);
    }
}

/// Records of all accounts of a transaction, and what is needed before it can be linked. Returns the time when all of them had a record.
fn prepare(l: &Line, b: &Block, p: usize, bank: &Bank, tx: Tx, hashes: &mut Vec<u64>) -> u64 {
    let keys = tx.account_keys();
    let mut locks = Vec::with_capacity(keys.len() + 8);
    l.w.all(keys.iter(), hashes, &mut locks);
    let known = tsc();
    for (x, r) in locks.iter_mut().enumerate() {
        *r = *r << 1 | u32::from(tx.is_writable(x));
    }
    // Only a loader v3 program makes a transaction read a ProgramData account. A change of what a program is ends the validity of all early
    // results, and only a transaction with a write lock on the program can make one: so a missing lock here costs time and nothing else.
    for x in 0..keys.len() {
        if let Some(data) = l.w.programdata(bank, locks[x] >> 1)
            && !locks.iter().any(|x| x >> 1 == data)
        {
            locks.push(data << 1);
        }
    }
    let n = &b.nodes[p];
    unsafe {
        *n.seen.get() = locks.iter().map(|_| AtomicU32::new(0)).collect();
        *n.locks.get() = locks;
    }
    b.kinds[p].store(kind(&tx), Relaxed);
    unsafe { *b.tx[p].get() = Some(tx) };
    b.parsed[p].store(READY, Release);
    known
}
/// transactions of one kind should cost about the same
fn kind(tx: &Tx) -> u64 {
    let mut h = 0x517C_C1B7_2722_0A95u64;
    for (id, ix) in tx.program_instructions_iter() {
        if solana_sdk_ids::compute_budget::check_id(id) {
            continue;
        }
        let w = u64::from_le_bytes(id.as_ref()[..8].try_into().unwrap()) ^ (ix.data.first().map_or(256, |b| u64::from(*b)) << 3);
        h = (h ^ w).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
    }
    h
}
/// First half of `Bank::load_execute_and_commit_transactions`, without any effect that counts. `gate`: the guard that this thread has; a second one
/// would wait for ever if somebody quiesces the bank in between.
fn stock(bank: &Bank, gate: &TxExecutionGuard, tx: &Tx, set: &Settings, timings: &mut ExecuteTimings) -> LoadAndExecuteTransactionsOutput {
    let batch = bank.prepare_unlocked_batch_from_single_tx(tx);
    let config = TransactionProcessingConfig {
        account_overrides: None,
        log_messages_bytes_limit: LOG_LIMIT,
        limit_to_load_programs: false,
        recording_config: set.recording,
        drop_on_failure: false,
        all_or_nothing: false,
        strict_nonce_size_check: false,
        drop_noop_transactions: false,
        drop_bail_out_transactions: false,
    };
    LOGS_LATER.set(true);
    let out = gate.load_and_execute_transactions(&batch, bank.max_processing_age(), timings, &mut TransactionErrorMetrics::default(), config);
    LOGS_LATER.set(false);
    out
}
/// the accounts that a commit will store (the rule of solana_runtime::account_saver)
fn writes(tx: &Tx, result: &TransactionProcessingResult) -> Writes {
    let keys = tx.account_keys();
    let back = |r: &RollbackAccounts| r.iter().map(|(k, a)| (keys.iter().position(|x| x == k).unwrap() as u32, a.clone())).collect();
    match result {
        Ok(ProcessedTransaction::Executed(e)) if e.execution_details.status.is_ok() => {
            let t = &e.loaded_transaction;
            (0..keys.len())
                .filter(|i| tx.is_writable(*i) && t.touched_flags[*i] && !(tx.is_invoked(*i) && !tx.is_instruction_account(*i)))
                .map(|i| (i as u32, t.accounts[i].1.clone()))
                .collect()
        }
        Ok(ProcessedTransaction::Executed(e)) => back(&e.loaded_transaction.rollback_accounts),
        Ok(ProcessedTransaction::FeesOnly(f)) => back(&f.rollback_accounts),
        Ok(ProcessedTransaction::NoOp(_)) | Err(_) => vec![],
    }
}
fn audit(tx: &Tx, results: &[TransactionProcessingResult], w: &Writes) {
    let none: Option<Vec<solana_transaction::sanitized::SanitizedTransaction>> = None;
    let (want, _) = solana_runtime::account_saver::collect_accounts_to_store(std::slice::from_ref(tx), &none, results);
    assert_eq!(want.len(), w.len(), "write list");
    for ((k, a), (i, b)) in want.into_iter().zip(w) {
        assert!(*k == tx.account_keys()[*i as usize] && a == b, "write list");
    }
}
/// bytes of large accounts that a stored result keeps alive
fn weight(w: &Writes) -> usize {
    w.iter().map(|x| x.1.data().len()).filter(|n| *n >= 1 << 16).sum()
}

// ---- the work of one thread

const WORK: [&str; 13] =
    ["take apart", "signatures", "run", "early run", "commit", "kept", "given up", "stopped", "refused", "hash", "chain and costs", "sums", "link"];
const PARSE: usize = 0;
const SIGN: usize = 1;
const RUN: usize = 2;
const EARLY: usize = 3;
const COMMIT: usize = 4;
const KEPT: usize = 5;
const LOST: usize = 6;
const HALTED: usize = 7;
const NOT_EARLY: usize = 8;
const HASH: usize = 9;
const CHECK: usize = 10;
const FLUSH: usize = 11;
const LINK: usize = 12;
#[derive(Clone, Copy)]
struct Event {
    kind: u8,
    worker: u8,
    tx: u32,
    slot: u64,
    from: u64,
    to: u64,
    /// why a transaction ran at its turn
    why: u32,
}
#[derive(Default)]
struct Counts {
    ticks: [u64; 13],
    number: [u64; 13],
    /// early runs of blocks that were not open
    before: u64,
    /// early runs that began with an older bank while the next one was being opened
    late: u64,
    /// objects of transactions that were made because none was left
    made: u64,
    /// finding something to run: ticks, times
    chosen: (u64, u64),
    /// taking apart: form, hash and addresses; records of the accounts; their contents
    parts: [u64; 3],
    events: Vec<Event>,
    /// steps of a commit: all, those of slow ones
    steps: [[u64; 8]; 2],
    /// for the trace: transactions whose early result was out of date, and the accounts that had changed
    changed: Vec<(u64, u32, Pubkey, u32, u32, u64)>,
}

/// Objects of transactions that some thread has too many of. One thread runs a transaction and often another one commits it and keeps the object, so
/// without this the number of objects would grow as long as the program runs.
type Spare = Arc<Mutex<Vec<Box<Object>>>>;
/// so many objects a thread keeps for itself
const OWN: usize = 64;

/// what a thread keeps from one line to the next one, or from one block to the next one
#[derive(Default)]
struct Kit {
    /// objects of transactions, used again and again
    pool: Vec<Box<Object>>,
    counts: Counts,
    /// version numbers that this thread may give: next one, end
    versions: (u32, u32),
    /// kind of the transaction that ran last
    like: u64,
    /// lookup tables, and the line to which they belong
    tables: (u32, Tables),
}
struct Me<'a> {
    l: &'a Line,
    w: usize,
    /// The main thread opens the next block: it must not be busy with something else when this one is over.
    main: bool,
    /// While a worker has this the bank cannot be quiesced: runs and commits need it. It is given back as soon as somebody asks for quiet or
    /// there is nothing to do. It borrows from `bank`, so it goes first.
    gate: Option<TxExecutionGuard<'static>>,
    /// The newest bank that this worker knows, that of block `at`. Early runs of later blocks read accounts through it: whatever a later bank
    /// stores is in the table before.
    bank: Arc<Bank>,
    at: u32,
    timings: ExecuteTimings,
    counts: Counts,
    random: u64,
    spins: u32,
    /// transactions whose turn has come with the last commit
    mine: Vec<usize>,
    /// see `Kit`
    pool: Vec<Box<Object>>,
    versions: (u32, u32),
    like: u64,
    tables: Tables,
    /// used again and again: hashes of account keys, first writes, candidates
    hashes: Vec<u64>,
    first: Vec<(Pubkey, Option<AccountSharedData>)>,
    list: Vec<u64>,
    why: u32,
}

impl<'a> Me<'a> {
    fn new(l: &'a Line, w: usize, main: bool, kit: Kit) -> Self {
        let (bank, at) = l.bank.lock().unwrap().clone();
        Me {
            l,
            w,
            main,
            gate: None,
            bank,
            at,
            timings: ExecuteTimings::default(),
            counts: kit.counts,
            random: (l.o.seed ^ (w as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)) | 1,
            spins: 0,
            mine: Vec::with_capacity(64),
            pool: kit.pool,
            versions: kit.versions,
            like: kit.like,
            // another line has another list of what was written
            tables: if kit.tables.0 == l.id { kit.tables.1 } else { Tables::default() },
            hashes: vec![],
            first: vec![],
            list: Vec::with_capacity(512),
            why: 0,
        }
    }
    /// an object for a transaction that begins
    fn object(&mut self) -> Box<Object> {
        if self.pool.is_empty() {
            let mut spare = self.l.spare.lock().unwrap();
            let from = spare.len().saturating_sub(OWN / 2);
            self.pool.extend(spare.drain(from..));
        }
        self.pool.pop().unwrap_or_else(|| {
            self.counts.made += 1;
            Default::default()
        })
    }
    /// the object of a transaction that is over
    fn reuse(&mut self, x: Box<Object>) {
        self.pool.push(x);
        if self.pool.len() > OWN {
            self.l.spare.lock().unwrap().extend(self.pool.drain(..OWN / 2));
        }
    }
    fn kit(self) -> Kit {
        Kit { pool: self.pool, counts: self.counts, versions: self.versions, like: self.like, tables: (self.l.id, self.tables) }
    }
    fn note(&mut self, kind: usize, b: &Block, p: usize, from: u64) {
        let to = tsc();
        self.counts.ticks[kind] += to - from;
        self.counts.number[kind] += 1;
        if self.l.o.trace {
            let why = std::mem::take(&mut self.why);
            self.counts.events.push(Event { kind: kind as u8, worker: self.w as u8, tx: b.id(p), slot: b.slot, from, to, why });
        }
    }
    /// for the trace: what is known about a transaction whose turn came without a good early result
    fn reason(&mut self, b: &Block, p: usize, old: Option<&Kept>) -> u32 {
        let (l, n) = (self.l, &b.nodes[p]);
        let mut why = u32::from(n.loader.load(Relaxed)) | u32::from(n.lone.load(Relaxed)) << 1 | u32::from(n.tied.load(Relaxed)) << 2;
        why |= u32::from(b.cand.get(p)) << 3 | u32::from(b.parked.get(p)) << 4;
        if let Some(k) = old {
            why |= 32 | u32::from(!self.is_valid(k)) << 6;
            let (locks, seen) = unsafe { (n.locks.see(), n.seen.see()) };
            if let Some(k) = locks.iter().zip(seen).position(|(l_, s)| l.w.version(l_ >> 1).load(Acquire) != s.load(Relaxed)) {
                why |= 128 | (k as u32) << 16;
            }
            for (x, s) in locks.iter().zip(seen) {
                let now = l.w.version(x >> 1).load(Acquire);
                if now != s.load(Relaxed) {
                    self.counts.changed.push((b.slot, p as u32, l.w.key(x >> 1), s.load(Relaxed), now, tsc()));
                }
            }
        }
        why
    }
    /// tests: anything may take any time
    fn jitter(&mut self) {
        if !self.l.o.has(JITTER) {
            return;
        }
        let x = &mut self.random;
        *x ^= *x << 13;
        *x ^= *x >> 7;
        *x ^= *x << 17;
        match *x >> 61 {
            0 => std::thread::yield_now(),
            1 | 2 => (0..(*x >> 20) % 20_000).for_each(|_| spin_loop()),
            3 => (0..(*x >> 20) % 400).for_each(|_| spin_loop()),
            _ => {}
        }
    }
    /// the first of n new version numbers
    fn version(&mut self, n: usize) -> u32 {
        let (n, all) = (n as u32, &self.l.w.stamps.0);
        if n > 512 {
            return all.fetch_add(n, Relaxed) + 1;
        }
        if self.versions.1 - self.versions.0 < n {
            let from = all.fetch_add(512, Relaxed) + 1;
            self.versions = (from, from + 512);
        }
        let from = self.versions.0;
        self.versions.0 += n;
        from
    }
    /// go on with the newest bank
    fn follow(&mut self) {
        let (bank, at) = self.l.bank.lock().unwrap().clone();
        self.gate = None;
        self.bank = bank;
        self.at = at;
    }
    /// permission to run and to commit; false: the bank is being retired
    fn enter(&mut self) -> bool {
        if self.bank.quiescing() {
            self.gate = None;
            return false;
        }
        if self.gate.is_none() {
            // SAFETY: the guard is dropped before `bank`
            self.gate = self
                .bank
                .try_enter_transaction_execution()
                .map(|gate| unsafe { std::mem::transmute::<TxExecutionGuard<'_>, TxExecutionGuard<'static>>(gate) });
        }
        self.gate.is_some()
    }

    fn work(&mut self) {
        while !self.l.stop.load(Acquire) {
            self.begin();
            let worked = self.step();
            self.over(worked);
        }
        self.gate = None;
    }
    /// between two pieces of work
    fn begin(&mut self) {
        let l = self.l;
        // nothing from before this line is used below it
        l.passed[self.w].store(l.clock.load(Acquire), Release);
        if l.open.load(Acquire) > self.at {
            self.follow();
        }
        if self.gate.is_some() && (self.spins > 64 || self.bank.quiescing()) {
            self.gate = None;
        }
    }
    fn over(&mut self, worked: bool) {
        if worked {
            self.spins = 0;
        } else {
            self.spins += 1;
            (0..self.spins.min(16)).for_each(|_| spin_loop());
        }
    }
    /// one piece of work; false: there is none
    fn step(&mut self) -> bool {
        let l = self.l;
        let b = l.block(self.at);
        if b.dead.load(Relaxed) {
            return false;
        }
        if self.parse(b) {
            return true;
        }
        let a = tsc();
        if let Some(p) = l.top(b, &b.fast, 0).or_else(|| l.top(b, &b.ready, self.like)) {
            self.chosen(a);
            self.turn(b, p);
            return true;
        }
        if self.link() {
            return true;
        }
        // near the end of the block only what takes a few microseconds
        let short = self.main && (b.left.load(Relaxed) as usize) < 2 * l.sums.len();
        // what is left of the open block is all that the next one waits for
        if b.left.load(Acquire) == 0 {
            if self.hash(b, true) || self.sign(b) || self.check(b) || self.flush(b) {
                return true;
            }
        } else {
            let a = tsc();
            if !short && let Some((b, p)) = self.pick(self.at, false) {
                self.chosen(a);
                self.early(b, p);
                return true;
            }
            if self.hash(b, false) || self.check(b) || !short && self.sign(b) {
                return true;
            }
        }
        if short {
            return false;
        }
        let known = l.known.load(Acquire);
        for k in self.at + 1..=known {
            if self.parse(l.block(k)) {
                return true;
            }
        }
        let a = tsc();
        if let Some((b, p)) = self.pick(known, false) {
            self.chosen(a);
            self.early(b, p);
            return true;
        }
        for k in self.at + 1..=known {
            let b = l.block(k);
            if self.sign(b) || self.check(b) {
                return true;
            }
        }
        let a = tsc();
        if !l.o.has(NO_DOUBT) && let Some((b, p)) = self.pick(known, true) {
            self.chosen(a);
            self.early(b, p);
            return true;
        }
        false
    }
    /// the time that it took to find something to run
    fn chosen(&mut self, from: u64) {
        self.counts.chosen.0 += tsc() - from;
        self.counts.chosen.1 += 1;
    }

    /// Find the places of the next transactions among those that have locks in common with them, or give everybody one more block.
    fn link(&mut self) -> bool {
        let l = self.l;
        let (next, room) = l.is_waiting();
        if !next && !(room && self.spins & 15 == 0) || l.wanted.load(Relaxed) {
            return false;
        }
        // tests: the later blocks find out what they depend on when all of the open one is committed
        if l.o.has(HOLD) && number(l.link_at.load(Relaxed)) > self.at && l.block(self.at).left.load(Relaxed) != 0 {
            return false;
        }
        let Ok(mut front) = l.front.try_lock() else { return false };
        let (a, mut n, mut gone) = (tsc(), 0, vec![]);
        while n < 32 && !l.wanted.load(Relaxed) && front.graph.link(l) {
            n += 1;
        }
        let worked = n > 0 || room && front.hand_over(l, &self.bank, &mut gone);
        drop(front);
        // blocks that nobody uses any more
        drop(gone);
        if worked {
            let b = l.block(self.at);
            self.note(LINK, b, 0, a);
        }
        worked
    }
    /// Take a transaction apart: checks of its form, hash, addresses from lookup tables, records of its accounts. Its signature is another
    /// piece of work, as in solana-entry.
    fn parse(&mut self, b: &Block) -> bool {
        if b.next_v.load(Relaxed) & !OPEN >= b.n() as u32 {
            return false;
        }
        let x = b.next_v.fetch_add(1, AcqRel);
        let p = (x & !OPEN) as usize + 1;
        if p > b.n() {
            return false;
        }
        let (l, a, view) = (self.l, tsc(), b.views[p - 1].clone());
        self.jitter();
        let tx = if x & OPEN != 0 {
            if self.at < b.number {
                self.follow();
            }
            match self.bank.verify_transaction_lean(view, HashOnly) {
                Ok(tx) => tx,
                Err(e) => {
                    b.fail(e);
                    return true;
                }
            }
        } else {
            // every lookup table that was written before the block was handed over has to be seen as it is after that
            if self.at < b.since {
                self.follow();
            }
            let tx = self.bank.stream_verify(view, b.slot, &l.w, &mut self.tables);
            if l.open.load(Acquire) > self.at {
                self.tables.undo();
            }
            match tx {
                Some(tx) => tx,
                None => {
                    b.parsed[p].store(LATER, Release);
                    return true;
                }
            }
        };
        let mut hashes = std::mem::take(&mut self.hashes);
        let t0 = tsc();
        let t1 = prepare(l, b, p, &self.bank, tx, &mut hashes);
        self.counts.parts.iter_mut().zip([t0 - a, t1 - t0, tsc() - t1]).for_each(|(x, y)| *x += y);
        self.hashes = hashes;
        self.note(PARSE, b, p, a);
        true
    }
    /// check some signatures
    fn sign(&mut self, b: &Block) -> bool {
        let n = b.n() as u32;
        if b.next_s.load(Relaxed) >= n || !self.l.o.set.signatures {
            return false;
        }
        let from = b.next_s.fetch_add(GROUP, Relaxed);
        if from >= n {
            return false;
        }
        let (a, to) = (tsc(), (from + GROUP).min(n));
        if !are_signed(&b.views[from as usize..to as usize]) {
            b.fail(TransactionError::SignatureFailure);
        }
        self.note(SIGN, b, from as usize + 1, a);
        b.signatures.fetch_sub(to - from, AcqRel);
        true
    }
    /// The status cache has to know what is committed: before a copy of a message has its turn, and at the end of a block.
    fn tell(&self) {
        // Whoever comes second has to wait: the results that somebody else has just taken from the lists are not in the cache yet.
        let _one = (!self.l.o.has(TELL_AT_ONCE)).then(|| self.l.telling.lock().unwrap());
        for list in &self.l.status {
            let list = std::mem::take(&mut *list.lock().unwrap());
            if !list.is_empty() {
                self.bank.wave_statuses(list);
            }
        }
    }
    /// the chain of hashes over the entries, the results for the status cache, and the limits for the costs of a block
    fn check(&mut self, b: &Block) -> bool {
        if b.chain.load(Relaxed) == 0 && b.chain.compare_exchange(0, 1, AcqRel, Relaxed).is_ok() {
            let (a, mut last) = (tsc(), b.look().blockhash());
            for entry in &b.entries {
                if !entry.verify(&last) {
                    b.fail(Invalid::Chain);
                }
                last = entry.hash;
            }
            self.note(CHECK, b, 0, a);
            b.chain.store(2, Release);
            return true;
        }
        if b.number == self.at && b.left.load(Acquire) == 0 && b.told.load(Relaxed) == 0 && b.told.compare_exchange(0, 1, AcqRel, Relaxed).is_ok() {
            let a = tsc();
            self.tell();
            self.note(CHECK, b, 0, a);
            b.told.store(2, Release);
            return true;
        }
        // Costs only grow, so a sum is above a limit at the end if and only if it was in the order of the block.
        let from = b.counted.load(Relaxed) as usize;
        let to = if b.left.load(Acquire) == 0 { b.n() } else { (b.first.load(Acquire) as usize - 1) & !31 };
        if b.number != self.at || from >= to || b.counting.swap(true, Acquire) {
            return false;
        }
        let a = tsc();
        let mut at = b.counted.load(Relaxed) as usize;
        if at < to {
            let mut tracker = self.bank.write_cost_tracker().unwrap();
            while at < to {
                at += 1;
                if let Some(cost) = unsafe { b.costs[at].get() }.take()
                    && let Err(e) = check_block_cost_limits(&mut tracker, b.tx(at), cost)
                {
                    b.fail(e);
                }
            }
        }
        self.note(CHECK, b, at, a);
        b.counted.store(at as u32, Release);
        b.counting.store(false, Release);
        true
    }
    /// Everything is hashed: add what one of the workers has counted to the bank.
    fn flush(&mut self, b: &Block) -> bool {
        let l = self.l;
        if b.flush_at.load(Relaxed) as usize >= l.sums.len() || !b.is_hashed() {
            return false;
        }
        let k = b.flush_at.fetch_add(1, AcqRel) as usize;
        if k >= l.sums.len() {
            return false;
        }
        let a = tsc();
        // SAFETY: nobody adds to these sums any more, and only one thread has this k
        let sums = unsafe { l.sums[k].get() };
        self.bank.wave_tally(&mut sums.0);
        self.bank.wave_hashed(&mut sums.1);
        self.note(FLUSH, b, 0, a);
        b.flushed.fetch_add(1, AcqRel);
        true
    }

    // ---- hashes of accounts

    /// one piece of a large account
    fn piece(&mut self) -> bool {
        let l = self.l;
        if l.large_open.load(Acquire) == 0 {
            return false;
        }
        let Some((number, large)) = l.large.lock().unwrap().iter().find(|x| x.1.is_open()).cloned() else { return false };
        let Some((k, last)) = large.take() else { return false };
        if last {
            l.large_open.fetch_sub(1, AcqRel);
        }
        let (a, b) = (tsc(), l.block(number));
        let hash = large.work(k);
        self.note(HASH, b, 0, a);
        if let Some(hash) = hash {
            if l.o.has(AUDIT) {
                large.check(&hash);
            }
            unsafe { l.sums[self.w].get() }.1.ready(large.new, &hash);
            l.large.lock().unwrap().retain(|x| !Arc::ptr_eq(&x.1, &large));
            b.settled.fetch_add(1, AcqRel);
        }
        true
    }
    /// contents of an account before the first write of the block, or after the last one
    fn add(&mut self, b: &Block, key: Pubkey, account: AccountSharedData, new: bool) {
        let l = self.l;
        if Large::wants(&account) && !l.o.has(WHOLE) {
            l.large.lock().unwrap().push((b.number, Arc::new(Large::new(key, account, new))));
            l.large_open.fetch_add(1, AcqRel);
            return;
        }
        let sums = &mut unsafe { l.sums[self.w].get() }.1;
        if new {
            sums.new(&key, &account);
        } else {
            sums.gone(&key, &account);
        }
        b.settled.fetch_add(1, AcqRel);
    }
    /// The contents that an account has now take the place of the old ones, unless that has happened. No transaction writes it any more, and if the
    /// bank does that, it takes them first.
    fn hash_now(&mut self, b: &Block, r: u32) {
        let Some((key, account)) = self.l.take_own(b, r) else { return };
        self.replace(b, key, account.filter(|_| !(self.l.o.has(BAD_HASH) && r % 100 == 99)));
    }
    fn replace(&mut self, b: &Block, key: Pubkey, account: Option<AccountSharedData>) {
        match account {
            Some(account) => self.add(b, key, account, true),
            None => {
                b.settled.fetch_add(1, AcqRel);
            }
        }
    }
    /// Hash one version of an account that the block has written. `over`: everything is committed.
    fn hash(&mut self, b: &Block, over: bool) -> bool {
        let l = self.l;
        if self.piece() {
            return true;
        }
        let take = |at: &AtomicU32, len: &AtomicU32| {
            let i = at.load(Relaxed);
            (i < len.load(Acquire)).then(|| at.compare_exchange(i, i + 1, AcqRel, Relaxed).ok())
        };
        let a = tsc();
        if b.late_len.load(Acquire) != 0 {
            let late = b.late.lock().unwrap().pop();
            let Some((key, account)) = late else { return false };
            b.late_len.fetch_sub(1, AcqRel);
            self.replace(b, key, account);
        } else if let Some(i) = take(&b.dirty_at, &b.dirty_len) {
            let Some(i) = i else { return true };
            let d = &b.dirty[i as usize];
            while d.record.load(Acquire) == 0 {
                spin_loop();
            }
            match unsafe { d.before.get() }.take() {
                Some((key, account)) => self.add(b, key, account, false),
                None => {
                    b.settled.fetch_add(1, AcqRel);
                }
            }
        } else if let Some(i) = take(&b.last_at, &b.last_len) {
            let Some(i) = i else { return true };
            let r = loop {
                match b.last[i as usize].load(Acquire) {
                    0 => spin_loop(),
                    r => break r - 1,
                }
            };
            self.hash_now(b, r);
        } else if over {
            let Some(i) = take(&b.sweep_at, &b.dirty_len) else { return false };
            let Some(i) = i else { return true };
            self.hash_now(b, b.dirty[i as usize].record.load(Acquire) - 1);
        } else {
            // written while the list of writers was not complete: the last writer has announced nothing
            if b.linked.load(Acquire) as usize != b.n() {
                return false;
            }
            let Some(i) = take(&b.scan_at, &b.dirty_len) else { return false };
            let Some(i) = i else { return true };
            let r = b.dirty[i as usize].record.load(Acquire);
            if r == 0 || l.acct[r as usize - 1].own.load(Relaxed) != b.serial {
                return true;
            }
            let end = (b.number + 1) << SHIFT;
            let is_last = l.with(r - 1, |a| {
                a.writers[..a.writers.partition_point(|x| x.tx < end)].last().is_none_or(|x| l.is_closed(x.tx))
            });
            if !is_last {
                return true;
            }
            self.hash_now(b, r - 1);
        }
        self.note(HASH, b, 0, a);
        true
    }

    // ---- transactions

    /// The transaction belongs to this worker and it is its turn.
    fn turn(&mut self, b: &Block, mut p: usize) {
        let l = self.l;
        if self.at < b.number {
            self.follow();
        }
        loop {
            let n = &b.nodes[p];
            let stored = unsafe { n.res.get().take() }.map(|k| *k);
            if let Some(k) = &stored {
                l.held.fetch_sub(k.held, Relaxed);
                b.stored.clear(p);
            }
            let a = tsc();
            // from the comparison of the versions to the end of the commit nobody can retire the bank
            if !self.enter() {
                return b.fail(TransactionError::CommitCancelled);
            }
            let k = match stored {
                Some(k) if l.o.has(ANY_VERSION) || (l.same(n) && self.is_valid(&k)) => {
                    self.note(KEPT, b, p, a);
                    k
                }
                old => {
                    let why = if l.o.trace { self.reason(b, p, old.as_ref()) } else { 0 };
                    if let Some(k) = old {
                        self.toss(k);
                    }
                    // A run that was given up may still read a program that this transaction changes: all that it depends on is committed. Agave's
                    // loading of programs does not expect that (it could load the program again and again).
                    if n.loader.load(Relaxed) {
                        while l.lost.load(Acquire) != 0 {
                            spin_loop();
                        }
                    }
                    self.jitter();
                    self.like = b.kinds[p].load(Relaxed);
                    let from = tsc();
                    let (how, writes) = self.now(b, p);
                    let took = tsc() - from;
                    self.why = why;
                    self.note(RUN, b, p, from);
                    let versions = self.publish(b, p, &writes);
                    Kept { how, writes, versions, took, held: 0 }
                }
            };
            self.commit(b, p, k);
            if b.dead.load(Relaxed) {
                return;
            }
            // go on with one of the transactions whose turn has come, offer the others
            let Some(k) = (0..self.mine.len()).min_by_key(|k| {
                let p = self.mine[*k];
                (unsafe { b.nodes[p].res.see() }.is_none(), Reverse(b.way[p].load(Relaxed)), p)
            }) else {
                return;
            };
            p = self.mine.swap_remove(k);
            for other in self.mine.drain(..) {
                l.offer(b, other);
            }
        }
    }
    /// what the run knows about programs is still right
    fn is_valid(&self, k: &Kept) -> bool {
        match &k.how {
            How::Flat(ran) => ran.stream_valid(&self.l.w),
            How::Stock(_) => true,
        }
    }
    /// a result that nobody needs
    fn toss(&mut self, k: Kept) {
        if let How::Flat(ran) = k.how {
            self.reuse(ran.drop_result());
        }
    }
    /// run it on the committed state
    fn now(&mut self, b: &Block, p: usize) -> (How, Writes) {
        assert!(!halt::armed());
        let (l, n, tx) = (self.l, &b.nodes[p], b.tx(p));
        if n.tied.load(Relaxed) {
            self.tell();
        }
        let x = self.object();
        let (locks, seen) = unsafe { (n.locks.see(), n.seen.see()) };
        let set = &l.o.set;
        match self.bank.stream_run(&l.w, b.look(), x, tx, locks, seen, |_| None, || true, set.recording, LOG_LIMIT, &mut self.timings) {
            Ok(mut ran) => {
                let writes = std::mem::take(&mut ran.x.store);
                return (How::Flat(ran), writes);
            }
            Err((x, _)) => self.reuse(x),
        }
        let out = stock(&self.bank, self.gate.as_ref().unwrap(), tx, set, &mut self.timings);
        let writes = writes(tx, &out.processing_results[0]);
        (How::Stock(out), writes)
    }
    /// A run is over: versions for what it writes. Later transactions can read it from now on.
    fn publish(&mut self, b: &Block, p: usize, writes: &Writes) -> Vec<u32> {
        let (l, n, i) = (self.l, &b.nodes[p], b.id(p));
        let locks = unsafe { n.locks.see() };
        let new = self.version(writes.len());
        if !n.ran.swap(true, AcqRel) {
            for x in locks.iter().filter(|x| **x & 1 != 0) {
                l.acct[(x >> 1) as usize].runs.fetch_add(1, Relaxed);
            }
            for (x, _) in writes {
                l.acct[(locks[*x as usize] >> 1) as usize].wrote.fetch_add(1, Relaxed);
            }
        }
        // old contents are freed when no lock is held any more
        let mut dead = vec![];
        let versions = writes
            .iter()
            .enumerate()
            .map(|(k, (x, account))| {
                let r = locks[*x as usize] >> 1;
                // only the owner of a transaction changes its entries, so the comparison needs no lock
                let old = if l.w.gate(r).load(Acquire) == 0 {
                    None
                } else {
                    l.with(r, |a| a.spec.binary_search_by_key(&i, |e| e.tx).ok().map(|k| (a.spec[k].version, a.spec[k].account.clone())))
                };
                if let Some((version, old)) = &old
                    && equal(old, account)
                {
                    // the same contents keep their version, so results that were made with them stay right
                    return *version;
                }
                let version = new + k as u32;
                l.with(r, |a| {
                    let e = Spec { tx: i, version, account: account.clone() };
                    match a.spec.binary_search_by_key(&i, |e| e.tx) {
                        Ok(k) => dead.push(std::mem::replace(&mut a.spec[k], e)),
                        Err(k) => a.spec.insert(k, e),
                    }
                    l.poke(a, i, version);
                });
                version
            })
            .collect();
        // what an older run of this transaction has written, and this one has not
        let put = unsafe { n.put.get() };
        for x in put.drain(..) {
            if writes.iter().any(|(y, _)| *y == x) {
                continue;
            }
            let r = locks[x as usize] >> 1;
            l.with(r, |a| {
                if let Ok(k) = a.spec.binary_search_by_key(&i, |e| e.tx) {
                    dead.push(a.spec.remove(k));
                    let version = if k > 0 { a.spec[k - 1].version } else { l.w.version(r).load(Acquire) };
                    l.poke(a, i, version);
                }
            });
        }
        put.extend(writes.iter().map(|x| x.0));
        versions
    }
    fn commit(&mut self, b: &Block, p: usize, k: Kept) {
        let (l, n, i, tx) = (self.l, &b.nodes[p], b.id(p), b.tx(p));
        let Kept { how, writes, versions, took, .. } = k;
        let a = tsc();
        let locks = unsafe { n.locks.see() };
        l.learn(b.kinds[p].load(Relaxed), took);
        if rsflat::on(rsflat::SHADOW) {
            for x in locks {
                l.w.check(&*self.bank, x >> 1);
            }
        }
        self.jitter();
        let t0 = tsc();
        let flat = matches!(how, How::Flat(_));
        let (result, writes) = match how {
            How::Stock(out) => {
                if l.o.has(AUDIT) {
                    audit(tx, &out.processing_results, &writes);
                }
                self.bank.wave_logs(tx, &out.processing_results);
                // the bank takes the contents of now for those before its first write, and hashes the last ones when it is frozen
                for (x, _) in &writes {
                    self.hash_now(b, locks[*x as usize] >> 1);
                }
                let mut results =
                    self.bank.commit_transactions(std::slice::from_ref(tx), out.processing_results, &out.processed_counts, &mut self.timings);
                (results.pop().unwrap(), writes)
            }
            How::Flat(ran) => {
                let tally = &mut unsafe { l.sums[self.w].get() }.0;
                let (result, x, writes) = self.bank.wave_commit(tx, ran, writes, Some(tally));
                l.status[self.w].lock().unwrap().extend(tally.status.take());
                self.reuse(x);
                (result, writes)
            }
        };
        self.jitter();
        // accounts and status cache are stored: now the new versions
        let t1 = tsc();
        let whole = b.linked.load(Acquire) as usize == b.n();
        let mut dead = vec![];
        for ((x, account), version) in writes.iter().zip(&versions) {
            let r = locks[*x as usize] >> 1;
            let is_last = l.with(r, |a| {
                l.w.put(r, account, *version, flat.then_some(&mut self.first));
                if let Ok(k) = a.spec.binary_search_by_key(&i, |e| e.tx) {
                    dead.push(a.spec.remove(k));
                }
                l.poke(a, i, *version);
                a.writers.get(a.writers.partition_point(|x| x.tx <= i)).is_none_or(|x| number(x.tx) != b.number)
            });
            if let Some((key, before)) = self.first.pop() {
                l.dirty(b, r, before.map(|before| (key, before)));
            }
            if is_last && whole && l.acct[r as usize].own.load(Relaxed) == b.serial {
                b.last[b.last_len.fetch_add(1, AcqRel) as usize].store(r + 1, Release);
            }
        }
        let t2 = tsc();
        match &result {
            Ok(done) => {
                let size = done.loaded_account_stats.loaded_accounts_data_size;
                let cost = CostModel::calculate_cost_for_executed_transaction(tx, done.executed_units, size, &self.bank.feature_set);
                unsafe { *b.costs[p].get() = Some(cost.tracked_cost()) };
            }
            Err(e) if l.o.set.strict => b.fail(e.clone()),
            Err(_) => {}
        }
        let t3 = tsc();
        l.results.give(b.slot, p - 1, tx, result, writes);
        self.jitter();
        let t4 = tsc();
        // the turn goes on to those that wait for this one
        b.committed.set(p);
        let mut e = n.succ.swap(CLOSED, AcqRel);
        while e != NIL {
            let x = b.edges[e as usize].load(Relaxed);
            let to = x as u32 as usize;
            e = (x >> 32) as u32;
            if b.nodes[to].pending.fetch_sub(1, AcqRel) == 1 && l.release(b, to) {
                self.mine.push(to);
            }
        }
        l.wake(n);
        let mut first = b.first.load(Relaxed) as usize;
        if first == p || b.committed.get(first.min(b.n())) {
            while first <= b.n() && b.committed.get(first) {
                first += 1;
            }
            b.first.fetch_max(first as u32, Relaxed);
        }
        drop(dead);
        let t5 = tsc();
        let steps = [t1 - t0, t2 - t1, t3 - t2, t4 - t3, t5 - t4, t5 - a, 1, u64::from(!flat)];
        for k in 0..=usize::from(t5 - a > 200_000) {
            self.counts.steps[k].iter_mut().zip(steps).for_each(|(x, y)| *x += y);
        }
        self.note(COMMIT, b, p, a);
        if b.left.fetch_sub(1, SeqCst) == 1 {
            // everybody waits for the main thread now
            let i = l.main_early.load(SeqCst);
            if i != 0 {
                l.node(i).1.cut.store(1, Relaxed);
            }
        }
    }

    /// Only for tests: all workers but one wait with an early run until the next block is being opened, when everything of the open one is committed.
    fn hold(&self) {
        let (l, at) = (self.l, self.at);
        if self.main || l.block(at).left.load(Acquire) != 0 {
            return;
        }
        if (l.holding.fetch_add(1, AcqRel) as usize) + 2 < l.sums.len() {
            (0..40_000_000).take_while(|_| l.era.load(Acquire) <= at && !l.stop.load(Acquire)).for_each(|_| spin_loop());
        }
        l.holding.fetch_sub(1, AcqRel);
    }
    /// The transaction is CLAIMED by this worker.
    fn early(&mut self, b: &Block, p: usize) {
        let (l, n, i) = (self.l, &b.nodes[p], b.id(p));
        if let Some(k) = unsafe { n.res.get().take() } {
            l.held.fetch_sub(k.held, Relaxed);
            b.stored.clear(p);
            self.toss(*k);
        }
        // the status cache of this bank has to know every block that was finished when the transaction was linked
        if l.open.load(Acquire) > self.at {
            self.follow();
        }
        self.jitter();
        if !self.enter() {
            // the open block has no future, and so has this one
            return l.block(self.at).fail(TransactionError::CommitCancelled);
        }
        if l.o.has(HOLD) && p <= 32 {
            self.hold();
        }
        self.like = b.kinds[p].load(Relaxed);
        let (a, lone, tx) = (tsc(), n.lone.load(Relaxed), b.tx(p));
        let x = self.object();
        let (locks, seen) = unsafe { (n.locks.see(), n.seen.see()) };
        // every account together with its version, under the lock of its record
        let newest = |r: u32| {
            let lists = unsafe { l.acct[r as usize].lists.see() };
            if lone { None } else { lists.spec.iter().rev().find(|e| e.tx < i).map(|e| (e.version, e.account.clone())) }
        };
        // What programs are is asked of the bank of this worker, but how long the answer holds is counted by the table. An older bank does not see
        // the programs of its own block and nothing of the block that is open now, and its answer would pass for a new one.
        let (at, mut old, mut late) = (self.at, false, 0);
        let go = || {
            if l.era.load(Acquire) > at {
                late += 1;
                if !l.o.has(OLD_BANK) {
                    old = true;
                    return false;
                }
            }
            let begun = n.state.compare_exchange(CLAIMED, RUNNING, AcqRel, Acquire).is_ok();
            if begun {
                // from now on the run can be stopped; nobody has set the flag for it yet, that needs the bit in `active`
                n.cut.store(0, Relaxed);
                b.active.set(p);
                if self.main && b.number > self.at {
                    l.main_early.store(i, SeqCst);
                    if l.block(self.at).left.load(SeqCst) == 0 {
                        n.cut.store(1, Relaxed);
                    }
                }
                // SAFETY: the block lives until this worker begins something new
                unsafe { halt::on(&n.cut) };
            }
            begun
        };
        let ran = self.bank.stream_run(&l.w, b.look(), x, tx, locks, seen, newest, go, l.o.set.recording, LOG_LIMIT, &mut self.timings);
        let cut = halt::off();
        if self.main {
            l.main_early.store(0, SeqCst);
        }
        self.counts.late += late;
        let mut ran = match ran {
            Ok(ran) => ran,
            Err((x, stock)) => {
                self.reuse(x);
                if old {
                    // nothing has happened yet: once more, with the bank of the open block
                    while l.era.load(Acquire) > self.at {
                        if l.stop.load(Acquire) {
                            return;
                        }
                        spin_loop();
                        self.follow();
                    }
                    return self.early(b, p);
                }
                // its turn came before anything was read, or only the stock path can run it, and that is for transactions whose turn has come
                if !stock || n.state.compare_exchange(CLAIMED, REFUSED, AcqRel, Acquire).is_err() {
                    return self.turn(b, p);
                }
                return self.note(NOT_EARLY, b, p, a);
            }
        };
        let took = tsc() - a;
        self.note(EARLY, b, p, a);
        if l.o.trace && took > 8_000_000 {
            let ids: Vec<String> = tx.program_instructions_iter().map(|x| x.0.to_string()).collect();
            eprintln!("ROW long {} {p} {:.2} ms {} {ids:?}", b.slot, took as f64 / 4199.9e3, b.views[p - 1].signatures()[0]);
        }
        self.counts.before += u64::from(b.number > self.at);
        b.active.clear(p);
        self.jitter();
        let mine = n.state.compare_exchange(RUNNING, SAVING, AcqRel, Acquire).is_ok()
            || n.state.compare_exchange(RUNNING | TURN, SAVING | TURN, AcqRel, Acquire).is_ok();
        // a stopped run says nothing about the transaction, even if its inputs get their old versions back
        if cut || !mine {
            self.reuse(ran.drop_result());
            self.note(if mine { HALTED } else { LOST }, b, p, tsc());
            if !mine {
                l.lost.fetch_sub(1, AcqRel);
                return;
            }
        } else {
            let writes = std::mem::take(&mut ran.x.store);
            let versions = self.publish(b, p, &writes);
            let held = weight(&writes);
            l.held.fetch_add(held, Relaxed);
            unsafe { *n.res.get() = Some(Box::new(Kept { how: How::Flat(ran), writes, versions, took, held })) };
        }
        self.jitter();
        n.cut.store(if cut { 2 } else { 0 }, Relaxed);
        if n.state.compare_exchange(SAVING, DONE, AcqRel, Acquire).is_err() {
            return self.turn(b, p);
        }
        b.stored.set(p);
        // whoever changed an input before DONE was visible did not mark this result
        if cut || l.is_stale(i, n) {
            b.redo.set(p);
        } else {
            l.wake(n);
        }
    }
    /// Early work: the transaction with the longest way behind it, of the first block that has one that is worth it. `doubt`: also those whose
    /// inputs will probably change once more.
    fn pick(&mut self, known: u32, doubt: bool) -> Option<(&'a Block, usize)> {
        let l = self.l;
        if l.held.load(Relaxed) > MAY_HOLD {
            return None;
        }
        let mut room = l.o.window;
        for k in self.at..=known {
            let b = l.block(k);
            let (from, linked) = (b.first.load(Relaxed) as usize, b.linked.load(Acquire) as usize);
            if from > linked {
                continue;
            }
            let to = linked.min(from + room - 1);
            room -= to + 1 - from;
            let word = |w: usize| {
                let mut v = b.cand.0[w].load(Relaxed) | b.redo.0[w].load(Relaxed) | if doubt { b.parked.0[w].load(Relaxed) } else { 0 };
                if w == from / 64 {
                    v &= !0 << (from & 63);
                }
                if w == to / 64 {
                    v &= !0 >> (63 - (to & 63));
                }
                v
            };
            // Mostly the first choice is free: the longest way, or nearly the longest and of the kind that this thread has run last.
            let (mut best, mut same) = ((0, 0), (0, 0));
            for w in from / 64..=to / 64 {
                let mut v = word(w);
                while v != 0 {
                    let p = w * 64 + v.trailing_zeros() as usize;
                    v &= v - 1;
                    let way = b.way[p].load(Relaxed);
                    if way > best.0 {
                        best = (way, p);
                    }
                    if way > same.0 && b.kinds[p].load(Relaxed) == self.like {
                        same = (way, p);
                    }
                }
            }
            let p = if self.like != 0 && same.1 != 0 && same.0 >= best.0 - best.0 / 4 { same.1 } else { best.1 };
            if p != 0 && l.claim(b.id(p), doubt) {
                return Some((b, p));
            }
            let mut list = std::mem::take(&mut self.list);
            list.clear();
            for w in from / 64..=to / 64 {
                let mut v = word(w);
                while v != 0 {
                    let p = w * 64 + v.trailing_zeros() as usize;
                    v &= v - 1;
                    list.push(u64::from(b.way[p].load(Relaxed)) << 32 | u64::from(u32::MAX - p as u32));
                }
            }
            list.sort_unstable_by(|a, b| b.cmp(a));
            let place = |x: &u64| (u32::MAX - *x as u32) as usize;
            if self.like != 0 && list.len() > 1 {
                let far = list[0] >> 32;
                let k = list.partition_point(|x| x >> 32 >= far - far / 4);
                list[..k].sort_by_key(|x| b.kinds[place(x)].load(Relaxed) != self.like);
            }
            let got = list.iter().map(place).find(|p| l.claim(b.id(*p), doubt));
            self.list = list;
            if let Some(p) = got {
                return Some((b, p));
            }
            if room == 0 {
                break;
            }
        }
        None
    }
}

/// All signatures of these transactions. What has no proper form is reported by whoever takes it apart.
fn are_signed(views: &[View]) -> bool {
    if sig8::mode() & 3 == 0 || !sig8::available() {
        return views.iter().filter_map(|v| v.clone().sanitize().ok()).all(|v| solana_perf::sigverify::verify_transaction_view_signatures(&v));
    }
    let mut items = Vec::with_capacity(2 * views.len());
    for v in views {
        let msg = v.message_data();
        for (sig, key) in v.signatures().iter().zip(v.static_account_keys()) {
            items.push(sig8::Item { sig: sig.as_ref().try_into().unwrap(), key: key.as_ref().try_into().unwrap(), msg });
        }
    }
    let mut right = vec![false; items.len()];
    sig8::verify_batch(&items, &mut right);
    right.iter().all(|r| *r)
}

// ---- the main thread

/// who has to wait for whom
#[derive(Default)]
struct Graph {
    last: Vec<Last>,
    /// by place: the transaction that has asked last whether it has to wait for this one
    marks: Vec<u32>,
    /// block of every message that may still be in a block that is not finished
    messages: ahash::AHashMap<Hash, u32>,
    /// vote accounts that transactions have named lately
    votes: Vec<u32>,
    line: u32,
    /// the next transaction to link: number of the block, place
    at: (u32, usize),
    edge: usize,
}
/// last users of an account. `writer` and `readers`: places in `block`; `loader`: the last transaction with a write lock that names a loader
#[derive(Default, Clone)]
struct Last {
    line: u32,
    block: u32,
    writer: u32,
    loader: u32,
    readers: Vec<u32>,
}
impl Graph {
    /// before the first use of an account in a line: nobody else knows its lists yet
    fn touch(&mut self, l: &Line, r: u32) {
        let a = &mut self.last[r as usize];
        if a.line == self.line {
            return;
        }
        (a.line, a.block, a.loader) = (self.line, 0, 0);
        let s = &l.acct[r as usize];
        s.runs.store(0, Relaxed);
        s.wrote.store(0, Relaxed);
        s.own.store(0, Relaxed);
        s.first.store(NIL, Release);
        l.with(r, |s| {
            s.spec.clear();
            s.lockers.clear();
            s.writers.clear();
            l.acct[r as usize].line.store(self.line, Release);
        });
    }
    /// The next transaction finds its place. False: it is not there yet.
    fn link(&mut self, l: &Line) -> bool {
        let (k, p) = self.at;
        if k > l.known.load(Relaxed) {
            return false;
        }
        let b = l.block(k);
        if p > b.n() {
            // every account of this block has its record
            l.w.reserve.0.fetch_sub(2 * b.keys as u32, AcqRel);
            l.ways(b);
            (self.at, self.edge) = ((k + 1, 1), 0);
            l.link_at.store((k + 1) << SHIFT | 1, Release);
            return true;
        }
        if b.parsed[p].load(Acquire) != READY {
            return false;
        }
        let (tx, n, me) = (b.tx(p), &b.nodes[p], b.id(p));
        let open = l.open.load(Relaxed);
        // It may change programs: neither it nor what depends on it directly runs early.
        let loader = tx.account_keys().iter().any(|k| solana_svm::account_loader::PROGRAM_OWNERS.contains(k));
        // The status cache is not among the versions.
        let copy = self.messages.insert(*tx.message_hash(), k).is_some_and(|k| k >= open) && !l.o.has(COPIES);
        let mut free = !copy && !loader;
        n.loader.store(loader, Relaxed);
        let lone = l.o.has(NONCES) && tx.get_durable_nonce(false).is_some();
        n.lone.store(lone, Relaxed);
        for (pos, x) in unsafe { n.locks.see() }.iter().enumerate() {
            let (r, writes) = (x >> 1, x & 1 != 0);
            self.touch(l, r);
            let (a, s) = (&mut self.last[r as usize], &l.acct[r as usize]);
            let fresh = a.block != k;
            if fresh {
                (a.block, a.writer) = (k, 0);
                a.readers.clear();
                // what an account did in older blocks counts half
                s.runs.store(s.runs.load(Relaxed) / 2, Relaxed);
                s.wrote.store(s.wrote.load(Relaxed) / 2, Relaxed);
                if l.w.is_vote(r) && self.votes.len() < VOTES && !self.votes.contains(&r) {
                    self.votes.push(r);
                }
            }
            l.with(r, |s| {
                if fresh {
                    // those of finished blocks
                    let end = open << SHIFT;
                    s.lockers.drain(..s.lockers.partition_point(|x| x.tx < end));
                    s.writers.drain(..s.writers.partition_point(|x| x.tx < end));
                }
                s.lockers.push(Locker { tx: me, pos: pos as u16 });
                if writes {
                    s.writers.push(Locker { tx: me, pos: pos as u16 });
                }
                if fresh || s.writers.len() == 1 {
                    l.acct[r as usize].first.store(s.writers.first().map_or(NIL, |x| x.tx), Release);
                }
            });
            if a.loader != 0 {
                if l.is_closed(a.loader) {
                    a.loader = 0;
                } else {
                    free = false;
                }
            }
            let (marks, edge) = (&mut self.marks, &mut self.edge);
            let mut wait = |q: u32| {
                if q == 0 || q as usize == p || marks[q as usize] == me {
                    return;
                }
                marks[q as usize] = me;
                let before = &b.nodes[q as usize].succ;
                let mut head = before.load(Acquire);
                if head == CLOSED {
                    return;
                }
                n.pending.fetch_add(1, Relaxed);
                let e = *edge;
                *edge += 1;
                loop {
                    b.edges[e].store(p as u64 | u64::from(head) << 32, Relaxed);
                    match before.compare_exchange_weak(head, e as u32, AcqRel, Acquire) {
                        Ok(_) => return,
                        Err(CLOSED) => {
                            n.pending.fetch_sub(1, Relaxed);
                            return;
                        }
                        Err(h) => head = h,
                    }
                }
            };
            if writes {
                if a.readers.is_empty() {
                    wait(a.writer);
                } else {
                    a.readers.drain(..).for_each(wait);
                }
                a.writer = p as u32;
                if loader {
                    a.loader = me;
                }
            } else {
                wait(a.writer);
                a.readers.push(p as u32);
            }
        }
        n.tied.store(!free, Relaxed);
        b.linked.store(p as u32, Release);
        self.at.1 += 1;
        l.link_at.store(me + 1, Release);
        let gone = if open == k { 2 } else { 1 };
        if n.pending.fetch_sub(gone, AcqRel) == gone {
            if l.release(b, p) {
                l.offer(b, p);
            }
        } else if free && lone && open != k {
            unsafe { b.nonces.get() }.push(p as u32);
        } else if free {
            b.cand.set(p);
        }
        true
    }
}

/// Who has to wait for whom, and the blocks that are not in the line yet. One thread at a time works with this.
struct Front {
    graph: Graph,
    /// more blocks, in the order of the chain; it never waits
    more: Box<dyn FnMut() -> Option<Next> + Send>,
    queue: VecDeque<Next>,
    serial: u32,
    /// finished blocks, and the time after which nobody uses them any more
    old: VecDeque<(u32, u32)>,
    /// blocks that were handed over before their turn
    early: u64,
}
impl Front {
    /// the next block of the chain is in the queue
    fn fetch(&mut self) -> bool {
        if self.queue.is_empty() {
            self.queue.extend((self.more)());
        }
        !self.queue.is_empty()
    }
    /// Is there a record for every account that this block could name, and for those that banks store themselves?
    fn has_room(l: &Line, next: &Block) -> bool {
        l.w.records() as usize + l.w.reserve.0.load(Acquire) as usize + 2 * next.keys + MARGIN <= l.w.room as usize
    }
    /// The first block of the queue gets its place in the line. `look` is what its transactions see, `votes` what the end of the block before will
    /// store. `open`: its bank is there.
    fn insert(&mut self, l: &Line, bank: &Bank, look: Look, votes: Vec<(u32, AccountSharedData)>, open: bool) {
        let mut b = self.queue.pop_front().unwrap().0;
        self.serial += 1;
        b.number = l.known.load(Relaxed) + 1;
        b.serial = self.serial;
        b.since = l.open.load(Relaxed);
        b.tables = l.w.table_writes();
        if !l.o.set.signatures {
            b.signatures.store(0, Relaxed);
        }
        if self.graph.marks.len() <= b.n() {
            self.graph.marks.resize(b.n() + 1, 0);
        }
        l.w.reserve.0.fetch_add(2 * b.keys as u32, AcqRel);
        if open {
            b.next_v.store(OPEN, Relaxed);
        } else if !l.o.has(NO_SYSVARS) {
            let sysvars = look.accounts.iter().filter_map(|(key, account)| Some((l.w.known(bank, key)?, account.clone())));
            for (r, account) in sysvars.chain(votes) {
                self.graph.touch(l, r);
                let version = l.w.stamps.0.fetch_add(1, Relaxed) + 1;
                l.w.expect(r, version, account.clone());
                l.with(r, |a| a.spec.push(Spec { tx: b.number << SHIFT, version, account }));
                b.sysvars.push((r, version));
            }
        }
        b.look = Some(look);
        let number = b.number;
        let slot = &l.ring[number as usize % RING];
        assert!(slot.load(Relaxed).is_null());
        slot.store(Box::into_raw(b), Release);
        l.known.store(number, Release);
    }
    /// Give the workers a block before its turn, if there is one and everything that its transactions can see is known. `bank`: one of this line.
    fn hand_over(&mut self, l: &Line, bank: &Bank, gone: &mut Vec<Box<Block>>) -> bool {
        let (open, known) = (l.open.load(Relaxed), l.known.load(Relaxed));
        if known < open || known - open >= l.o.ahead || known + 1 >= LAST {
            return false;
        }
        self.free(l, gone);
        if !l.ring[(known + 1) as usize % RING].load(Relaxed).is_null() || !self.fetch() {
            return false;
        }
        let (before, next) = (l.block(known), &self.queue[0].0);
        let Some(tail) = &before.tail else { return false };
        if next.n() >= PLACES || !Self::has_room(l, next) {
            return false;
        }
        let Some(look) = bank.stream_guess(before.look(), tail, next.slot) else { return false };
        let votes = self.votes(l, bank, before, tail);
        self.insert(l, bank, look, votes, false);
        self.early += 1;
        true
    }
    /// What the end of block `before` will store in the vote accounts that transactions name.
    fn votes(&mut self, l: &Line, bank: &Bank, before: &Block, tail: &Tail) -> Vec<(u32, AccountSharedData)> {
        let Some(footer) = &tail.footer else { return vec![] };
        let last = &self.graph.last;
        self.graph.votes.retain(|r| last[*r as usize].block + FOLLOWED > before.number);
        // if that end has begun nobody knows which of these contents are old
        if self.graph.votes.is_empty() || l.o.has(NO_VOTES) || l.ending.load(Acquire) == before.number {
            return vec![];
        }
        let end = (before.number + 1) << SHIFT;
        let newest = |r: u32| {
            let early = l.with(r, |a| a.spec.iter().rev().find(|e| e.tx < end).map(|e| e.account.clone()));
            Some((r, (l.w.key(r), early.or_else(|| l.w.current(r).1)?)))
        };
        let (records, old): (Vec<u32>, Vec<_>) = self.graph.votes.iter().filter_map(|r| newest(*r)).unzip();
        let new = bank.stream_votes(before.slot, footer, None, &old);
        records.into_iter().zip(new).filter_map(|(r, account)| Some((r, account?))).collect()
    }
    /// Block k is finished: it is freed when no worker can use it any more.
    fn retire(&mut self, l: &Line, k: u32) {
        let now = l.clock.fetch_add(1, AcqRel) + 1;
        self.old.push_back((now, k));
        if self.graph.messages.len() > 1 << 16 {
            self.graph.messages.retain(|_, block| *block > k);
        }
    }
    fn free(&mut self, l: &Line, gone: &mut Vec<Box<Block>>) {
        while let Some((time, k)) = self.old.front() {
            if l.passed.iter().any(|p| p.load(Acquire).wrapping_sub(*time) > u32::MAX / 2) {
                return;
            }
            let b = l.ring[*k as usize % RING].swap(null_mut(), AcqRel);
            // SAFETY: made by `insert`; every worker has begun something new since the block was finished
            gone.push(unsafe { Box::from_raw(b) });
            self.old.pop_front();
        }
    }
}

/// what the workers wait for
#[derive(Clone)]
enum Job {
    Line(Arc<Line>),
    /// run these without a commit: code and memory of every worker are warm
    Warm(Arc<(Arc<Bank>, Vec<View>)>),
}
struct Shared {
    job: Mutex<(u64, Option<Job>, bool)>,
    wake: Condvar,
    idle: Pad<AtomicUsize>,
    counts: Mutex<Vec<Counts>>,
}
/// processors of n workers, and of the main thread
fn layout(n: usize) -> (Vec<usize>, usize) {
    if let Ok(s) = std::env::var("RSX_STREAM_CPUS") {
        let (work, main) = s.split_once('/').expect("RSX_STREAM_CPUS=0,2,4/16");
        let work: Vec<usize> = work.split(',').filter(|c| !c.is_empty()).map(|c| c.parse().unwrap()).collect();
        assert!(work.len() >= n, "RSX_STREAM_CPUS: too few");
        return (work[..n].to_vec(), main.parse().unwrap());
    }
    // every second logical processor: one thread per core
    assert!(n < 16);
    ((0..n).map(|i| 2 * i).collect(), 2 * n)
}
fn pin(cpu: usize) {
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_SET(cpu, &mut set);
        assert_eq!(libc::sched_setaffinity(0, size_of_val(&set), &set), 0, "no processor {cpu}");
    }
}
fn worker(shared: &Shared, w: usize, cpu: usize, set: Settings) {
    pin(cpu);
    (set.ready)();
    let (mut seen, mut kit) = (0, Kit::default());
    loop {
        let job = {
            let mut g = shared.job.lock().unwrap();
            while g.0 == seen && !g.2 {
                g = shared.wake.wait(g).unwrap();
            }
            if g.2 {
                return;
            }
            seen = g.0;
            g.1.clone().unwrap()
        };
        match job {
            Job::Line(line) => {
                let mut me = Me::new(&line, w, false, std::mem::take(&mut kit));
                me.work();
                kit = me.kit();
                shared.counts.lock().unwrap().push(std::mem::take(&mut kit.counts));
                // the next line may have a table with other numbers
                kit.versions = (0, 0);
            }
            Job::Warm(job) => {
                let mut timings = ExecuteTimings::default();
                for v in &job.1 {
                    let (Ok(tx), Some(gate)) = (job.0.verify_transaction(v.clone(), HashOnly), job.0.try_enter_transaction_execution()) else { continue };
                    std::hint::black_box(stock(&job.0, &gate, &tx, &set, &mut timings));
                }
            }
        }
        shared.idle.fetch_add(1, AcqRel);
    }
}

#[derive(Default)]
struct Report {
    blocks: u64,
    plain: u64,
    /// blocks behind a block that has changed a program
    programs: u64,
    /// why a line has ended, and how often
    ends: std::collections::BTreeMap<&'static str, u64>,
    /// ticks of the main thread: until the block is open, until everything is committed, in `settle`
    open: u64,
    wait: u64,
    settle: u64,
    /// `run` called, block open, everything committed, `settle` called, over
    times: Vec<(u64, [u64; 5])>,
}

pub struct Stream {
    o: Options,
    results: Arc<dyn Results>,
    front: Arc<Mutex<Front>>,
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    main: usize,
    pinned: bool,
    line: Option<Arc<Line>>,
    /// `run` is over and `settle` is not
    loose: bool,
    acct: Arc<Vec<Acct>>,
    prices: Arc<Vec<AtomicU64>>,
    /// `Wave::program_writes` when the last block was opened
    programs: u32,
    kit: Kit,
    spare: Spare,
    report: Report,
}

impl Stream {
    /// `threads`: how many work, this one included.
    pub fn start(threads: usize, set: Settings, results: Arc<dyn Results>, more: Box<dyn FnMut() -> Option<Next> + Send>) -> Self {
        assert!([rsflat::TABLE, rsflat::CONTEXT, rsflat::COMMIT].iter().all(|b| rsflat::on(*b)), "needs RSX_FLAT 1, 2 and 4");
        if let Some(x) = solana_program_runtime::solana_sbpf::prof::single_thread_only() {
            panic!("{x} counts in plain statics: one thread only");
        }
        assert!(threads > 0);
        let o = Options {
            bits: env("RSX_STREAM", 1) & if cfg!(feature = "mistakes") { !0 } else { !MISTAKES },
            ahead: env("RSX_STREAM_AHEAD", 3).min(RING as u64 - 3) as u32,
            window: env("RSX_STREAM_WIN", 2048).max(1) as usize,
            restart: env("RSX_STREAM_RESTART", 0) as u32,
            bytes: env("RSX_STREAM_MB", MOST_MB) << 20,
            seed: env("RSX_STREAM_SEED", 1).wrapping_mul(0x2545_F491_4F6C_DD1D),
            trace: std::env::var_os("RSX_STREAM_TRACE").is_some(),
            set,
        };
        if o.has(AUDIT) {
            super::large::selftest();
        }
        let shared = Arc::new(Shared { job: Mutex::new((0, None, false)), wake: Condvar::new(), idle: Pad::default(), counts: Mutex::default() });
        let (cpus, main) = layout(threads - usize::from(!o.has(IDLE_MAIN)));
        let threads = cpus
            .into_iter()
            .enumerate()
            .map(|(w, cpu)| {
                let shared = shared.clone();
                let work = move || {
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| worker(&shared, w, cpu, set))).is_err() {
                        // the others would wait for ever, and nothing that was computed can be trusted
                        eprintln!("a worker has failed");
                        std::process::abort();
                    }
                };
                std::thread::Builder::new().name(format!("worker{w:02}")).stack_size(16 << 20).spawn(work).unwrap()
            })
            .collect();
        let size = 1 << 18;
        let graph = Graph { last: vec![Last::default(); size], ..Default::default() };
        Self {
            o,
            results,
            front: Arc::new(Mutex::new(Front { graph, more, queue: VecDeque::new(), serial: 0, old: VecDeque::new(), early: 0 })),
            shared,
            threads,
            main,
            pinned: false,
            line: None,
            loose: false,
            acct: accounts(size),
            prices: Arc::new((0..4096).map(|_| 0.into()).collect()),
            programs: 0,
            kit: Kit::default(),
            spare: Spare::default(),
            report: Report::default(),
        }
    }
    /// Before the clock starts, only for tests with warm programs.
    pub fn warm(&mut self, bank: &Arc<Bank>, views: Vec<View>) {
        self.give(Job::Warm(Arc::new((bank.clone(), views))));
        self.wait_idle();
    }
    fn give(&mut self, job: Job) {
        self.shared.idle.store(0, Release);
        let mut g = self.shared.job.lock().unwrap();
        g.0 += 1;
        g.1 = Some(job);
        self.shared.wake.notify_all();
    }
    fn wait_idle(&mut self) {
        while self.shared.idle.load(Acquire) < self.threads.len() {
            spin_loop();
        }
        self.shared.job.lock().unwrap().1 = None;
    }

    /// All transactions of the next block, on its bank: executed and committed. The caller then does the footer and calls `settle`, does the last tick
    /// and the freeze, and calls again with a child of this bank. Err: the block is invalid, and its bank is good for nothing any more.
    pub fn run(&mut self, bank: &Arc<Bank>) -> Result<(), Invalid> {
        assert!(!self.loose, "`settle` comes before the next block");
        if !std::mem::replace(&mut self.pinned, true) {
            pin(self.main);
            (self.o.set.ready)();
        }
        let start = tsc();
        if self.line.is_some()
            && let Err(why) = self.open(bank)
        {
            self.end(bank, why);
        }
        if self.line.is_none() && !self.begin(bank) {
            return self.plain(bank);
        }
        let l = self.line.clone().unwrap();
        let b = l.block(l.open.load(Relaxed));
        assert_eq!(b.slot, bank.slot(), "blocks and banks are not in the same order");
        let opened = tsc();
        let mut hold = if self.o.has(HOLD) { 2_000_000 } else { 0 };
        let over = || {
            let at = number(l.link_at.load(Acquire));
            if b.left.load(Acquire) != 0 || at <= b.number {
                return false;
            }
            if hold != 0 && at <= l.known.load(Relaxed) {
                hold -= 1;
                return false;
            }
            true
        };
        if !self.help(&l, over) {
            return Err(self.invalid(bank, l));
        }
        l.ending.store(b.number, Release);
        let committed = tsc();
        self.loose = true;
        self.report.blocks += 1;
        self.report.open += opened - start;
        self.report.wait += committed - opened;
        self.report.times.push((bank.slot(), [start, opened, committed, 0, 0]));
        if self.o.has(AT_ONCE) { self.settle(bank) } else { Ok(()) }
    }
    /// The rest of the block of the last `run`: hashes of the accounts that it has written, signatures, costs, counters. The bank may store accounts
    /// itself before this, but it must not be frozen.
    pub fn settle(&mut self, bank: &Bank) -> Result<(), Invalid> {
        if !std::mem::replace(&mut self.loose, false) {
            return Ok(());
        }
        let from = tsc();
        let l = self.line.clone().unwrap();
        let b = l.block(l.open.load(Relaxed));
        if !self.help(&l, || b.is_done(l.sums.len())) {
            return Err(self.invalid(bank, l));
        }
        let to = tsc();
        self.report.settle += to - from;
        if let Some(t) = self.report.times.last_mut() {
            (t.1[3], t.1[4]) = (from, to);
        }
        Ok(())
    }
    /// The main thread works like the others until `over`. False: the open block is not valid.
    fn help(&mut self, l: &Line, mut over: impl FnMut() -> bool) -> bool {
        let b = l.block(l.open.load(Relaxed));
        let mut me = Me::new(l, l.sums.len() - 1, true, std::mem::take(&mut self.kit));
        let (mut still, mut seen) = (0u32, [0; 8]);
        let valid = loop {
            if b.dead.load(Acquire) {
                break false;
            }
            if over() {
                break true;
            }
            me.begin();
            let worked = if l.o.has(IDLE_MAIN) { me.link() } else { me.step() };
            me.over(worked);
            still = if worked { 0 } else { still + 1 };
            if still > 0 && still.is_multiple_of(1 << 20) {
                let now = b.state();
                if now != seen {
                    (seen, still) = (now, 0);
                }
                // counted in turns of this loop, not in time: somebody may have stopped the whole process
                assert!(still < 1 << 29, "slot {}: nothing moves any more, {now:?} of {} transactions", b.slot, b.n());
            }
        };
        me.gate = None;
        // until it comes back this thread uses nothing that could be freed
        l.passed[me.w].store(l.clock.load(Acquire).wrapping_add(1 << 30), Release);
        self.kit = me.kit();
        valid
    }
    /// The block of this bank was refused after `run`: the bank is good for nothing any more, and all blocks that were given so far go.
    pub fn refuse(&mut self, bank: &Bank) {
        if self.line.is_some() {
            bank.stream_drop();
            self.end(bank, "refused block");
        }
        let mut front = self.front.lock().unwrap();
        front.queue.clear();
        while (front.more)().is_some() {}
    }
    fn invalid(&mut self, bank: &Bank, l: Arc<Line>) -> Invalid {
        let e = l.block(l.open.load(Relaxed)).why.lock().unwrap().take().unwrap();
        drop(l);
        bank.stream_drop();
        self.end(bank, "invalid block");
        self.front.lock().unwrap().queue.clear();
        e
    }

    /// A new line begins with this bank. False: only the stock path may run it, one transaction after the other.
    fn begin(&mut self, bank: &Arc<Bank>) -> bool {
        let front = self.front.clone();
        let mut front = front.lock().unwrap();
        assert!(front.fetch(), "the block of slot {} was not given", bank.slot());
        let next = &front.queue[0].0;
        if next.n() >= PLACES {
            return false;
        }
        let Some(w) = bank.stream_start((4 * next.keys + 2 * MARGIN).max(1 << 17)) else { return false };
        let room = w.room as usize;
        if room > self.acct.len() {
            self.acct = accounts(room);
            front.graph.last = vec![Last::default(); room];
        }
        let g = &mut front.graph;
        g.line += 1;
        g.at = (1, 1);
        g.edge = 0;
        g.messages.clear();
        g.marks.clear();
        g.votes.clear();
        let id = g.line;
        self.programs = w.program_writes();
        self.kit.versions = (0, 0);
        // the last one is the main thread
        let workers = self.threads.len() + 1;
        let mut line = Line {
            id,
            w,
            spare: self.spare.clone(),
            o: self.o,
            front: self.front.clone(),
            wanted: Pad::default(),
            link_at: Pad((1 << SHIFT | 1).into()),
            ending: Pad::default(),
            main_early: Pad::default(),
            acct: self.acct.clone(),
            prices: self.prices.clone(),
            sums: (0..workers).map(|_| Pad(Cell::new(Default::default()))).collect(),
            status: (0..workers).map(|_| Pad::default()).collect(),
            telling: Mutex::default(),
            ring: std::array::from_fn(|_| AtomicPtr::new(null_mut())),
            open: Pad(1.into()),
            known: Pad(0.into()),
            era: Pad(1.into()),
            holding: Pad::default(),
            bank: Mutex::new((bank.clone(), 1)),
            results: self.results.clone(),
            held: Pad::default(),
            lost: Pad::default(),
            large: Mutex::default(),
            large_open: Pad::default(),
            stop: false.into(),
            clock: Pad::default(),
            passed: (0..workers).map(|_| Pad::default()).collect(),
        };
        line.o.seed = self.o.seed.wrapping_add(u64::from(id));
        front.insert(&line, bank, bank.stream_look(), vec![], true);
        drop(front);
        let line = Arc::new(line);
        let watcher = Arc::downgrade(&line);
        line.w.watch(Box::new(move |r, after| {
            if let Some(l) = watcher.upgrade()
                && !l.stop.load(Acquire)
            {
                match after {
                    None => l.leaving(r),
                    Some((version, account)) => l.moved(r, version, account),
                }
            }
        }));
        self.line = Some(line.clone());
        self.give(Job::Line(line));
        true
    }

    /// The bank of the next block is there. Err: the line cannot go on.
    fn open(&mut self, bank: &Arc<Bank>) -> Result<(), &'static str> {
        let l = self.line.clone().unwrap();
        l.wanted.store(true, Release);
        let front = self.front.clone();
        let (mut front, mut gone) = (front.lock().unwrap(), vec![]);
        l.wanted.store(false, Release);
        let opened = self.open_on(&l, &mut front, bank, &mut gone);
        drop(front);
        drop(gone);
        opened
    }
    fn open_on(&mut self, l: &Arc<Line>, front: &mut Front, bank: &Arc<Bank>, gone: &mut Vec<Box<Block>>) -> Result<(), &'static str> {
        let k = l.open.load(Relaxed) + 1;
        if k >= LAST {
            return Err("numbers");
        }
        if self.o.restart != 0 && k > self.o.restart {
            return Err("forced");
        }
        if !bank.stream_has(&l.w) {
            return Err("another chain of banks");
        }
        if l.w.stamps.0.load(Relaxed) > u32::MAX - (1 << 28) {
            return Err("versions");
        }
        if l.w.bytes() > self.o.bytes {
            return Err("memory");
        }
        let early = k <= l.known.load(Relaxed);
        if !early {
            assert!(front.fetch(), "the block of slot {} was not given", bank.slot());
            front.free(l, gone);
            let next = &front.queue[0].0;
            if next.n() >= PLACES || !Front::has_room(l, next) || !l.ring[k as usize % RING].load(Relaxed).is_null() {
                return Err("room");
            }
        }
        let Some(moved) = bank.stream_open(&l.w) else { return Err("table") };
        l.era.store(k, Release);
        if moved {
            // the table has noted the change: from here on nothing but this number says that the links are old, whatever happens to the line
            l.w.new_programs();
        }
        if early && !self.o.has(ANY_LOOK) && !bank.stream_same(l.block(k).look()) {
            return Err("look");
        }
        // The programs that the last block has changed get their effect with this one: from here on no earlier run and no link to a program is valid.
        if l.w.program_writes() != self.programs && !self.o.has(OLD_PROGRAMS) {
            l.w.new_programs();
            self.report.programs += 1;
        }
        if self.o.has(JITTER) {
            (0..u64::from(k).wrapping_mul(self.o.seed) >> 20 & 0x1fff).for_each(|_| spin_loop());
        }
        self.programs = l.w.program_writes();
        if !early {
            let look = bank.stream_look();
            {
                // whoever sees the block finds its bank, and the other way round
                let mut now = l.bank.lock().unwrap();
                front.insert(l, bank, look, vec![], true);
                *now = (bank.clone(), k);
            }
            l.open.store(k, Release);
            front.retire(l, k - 1);
            return Ok(());
        }
        let b = l.block(k);
        *l.bank.lock().unwrap() = (bank.clone(), k);
        // from here on whoever takes a transaction apart asks this bank; those that have begun before have to finish
        let taken = ((b.next_v.fetch_or(OPEN, AcqRel) & !OPEN) as usize).min(b.n());
        for p in 1..=taken {
            while b.parsed[p].load(Acquire) == 0 {
                spin_loop();
            }
        }
        let mut hashes = vec![];
        let tables = if self.o.has(OLD_ADDRESSES) { vec![] } else { l.w.tables_since(b.tables) };
        for p in 1..=taken {
            if b.parsed[p].load(Relaxed) == LATER {
                match bank.verify_transaction_lean(b.views[p - 1].clone(), HashOnly) {
                    Ok(tx) => _ = prepare(l, b, p, bank, tx, &mut hashes),
                    Err(e) => b.fail(e),
                }
            } else if !tables.is_empty()
                && b.tx(p).message_address_table_lookups().any(|x| tables.contains(x.account_key))
                && !bank.stream_same_addresses(b.tx(p))
            {
                return Err("addresses");
            }
        }
        l.open.store(k, Release);
        // what the sysvars would be has served: the bank has stored what they are
        for (r, version) in &b.sysvars {
            let start = k << SHIFT;
            l.with(*r, |a| {
                a.spec.retain(|e| e.tx != start);
                let real = l.w.version(*r).load(Acquire);
                if real != *version {
                    l.poke(a, start, real);
                }
            });
        }
        l.w.forget(&b.sysvars);
        for p in unsafe { b.nonces.get() }.drain(..) {
            b.cand.set(p as usize);
        }
        for p in 1..=b.linked.load(Relaxed) as usize {
            if b.nodes[p].pending.fetch_sub(1, AcqRel) == 1 && l.release(b, p) {
                l.offer(b, p);
            }
        }
        front.retire(l, k - 1);
        Ok(())
    }
    /// The line ends: nothing that was done for blocks that are not open is used. They go back into the queue.
    fn end(&mut self, bank: &Bank, why: &'static str) {
        *self.report.ends.entry(why).or_default() += 1;
        let l = self.line.take().unwrap();
        l.stop.store(true, Release);
        self.wait_idle();
        self.loose = false;
        let front = self.front.clone();
        let mut front = front.lock().unwrap();
        front.old.clear();
        let open = l.open.load(Relaxed);
        let mut l = Arc::into_inner(l).expect("somebody still uses the line");
        let mut back: Vec<Box<Block>> = vec![];
        for b in &mut l.ring {
            let b = std::mem::replace(b.get_mut(), null_mut());
            if b.is_null() {
                continue;
            }
            // SAFETY: made by `insert`, and no worker is left
            let b = unsafe { Box::from_raw(b) };
            if b.number > open {
                // their early results leave the table
                for n in &b.nodes {
                    for x in unsafe { n.locks.see() } {
                        l.w.gate(x >> 1).store(0, Relaxed);
                    }
                }
                for (r, _) in &b.sysvars {
                    l.w.gate(*r).store(0, Relaxed);
                }
                back.push(b);
            }
        }
        back.sort_by_key(|b| Reverse(b.number));
        for b in back {
            front.queue.push_front(Next::with(b.slot, b.entries, b.views, b.tail));
        }
        bank.stream_end(l.w, self.o.bytes);
    }
    /// One transaction after the other on this thread, for banks with observers and for monstrous blocks.
    fn plain(&mut self, bank: &Arc<Bank>) -> Result<(), Invalid> {
        self.report.plain += 1;
        let b = self.front.lock().unwrap().queue.pop_front().unwrap().0;
        assert_eq!(b.slot, bank.slot(), "blocks and banks are not in the same order");
        let mut last = bank.last_blockhash();
        for entry in &b.entries {
            if !entry.verify(&last) {
                return Err(Invalid::Chain);
            }
            last = entry.hash;
        }
        let mut timings = ExecuteTimings::default();
        for (index, view) in b.views.into_iter().enumerate() {
            let tx = bank.verify_transaction(view, if self.o.set.signatures { FullVerification } else { HashOnly })?;
            let batch = bank.prepare_unlocked_batch_from_single_tx(&tx);
            let mut stored = vec![];
            let (mut results, _) = bank.load_execute_and_commit_transactions_with_pre_commit_callback(
                &batch,
                self.o.set.recording,
                &mut timings,
                LOG_LIMIT,
                |results| {
                    if self.o.set.strict
                        && let Err(e) = &results[0]
                    {
                        return Err(e.clone());
                    }
                    stored = writes(&tx, &results[0]);
                    Ok(())
                },
            )?;
            let result = results.pop().unwrap();
            if let Ok(done) = &result {
                let size = done.loaded_account_stats.loaded_accounts_data_size;
                let cost = CostModel::calculate_cost_for_executed_transaction(&tx, done.executed_units, size, &bank.feature_set).tracked_cost();
                check_block_cost_limits(&mut bank.write_cost_tracker().unwrap(), &tx, cost)?;
            }
            self.results.give(b.slot, index, &tx, result, stored);
        }
        Ok(())
    }
    /// For somebody who watches a long run: how often a line has ended so far, records and megabytes of account data in the table.
    pub fn state(&self) -> (u64, u32, u64) {
        let (records, bytes) = self.line.as_ref().map_or((0, 0), |l| (l.w.records(), l.w.bytes()));
        (self.report.ends.values().sum(), records, bytes >> 20)
    }
    /// After the last block, whose bank is `bank`.
    pub fn finish(mut self, bank: &Bank) -> Value {
        if self.line.is_some() {
            self.end(bank, "the end");
        }
        {
            self.shared.job.lock().unwrap().2 = true;
            self.shared.wake.notify_all();
        }
        for t in self.threads.drain(..) {
            t.join().unwrap();
        }
        let mut counts = std::mem::take(&mut *self.shared.counts.lock().unwrap());
        counts.push(std::mem::take(&mut self.kit.counts));
        let r = &self.report;
        if let Ok(file) = std::env::var("RSX_STREAM_TRACE") {
            use std::io::Write;
            let mut f = std::io::BufWriter::new(std::fs::File::create(file).unwrap());
            for (slot, t) in &r.times {
                writeln!(f, "{slot} main {} {} {} {} {}", t[0], t[1], t[2], t[3], t[4]).unwrap();
            }
            for (slot, p, key, old, new, at) in counts.iter().flat_map(|c| &c.changed) {
                writeln!(f, "{slot} changed {p} {key} {old} {new} {at}").unwrap();
            }
            for e in counts.iter().flat_map(|c| &c.events) {
                writeln!(f, "{} {} {} {} {} {} {}", e.slot, e.worker, e.kind, place(e.tx), e.from, e.to, e.why).unwrap();
            }
        }
        let sum = |f: &dyn Fn(&Counts) -> u64| counts.iter().map(f).sum::<u64>();
        // the time stamp counter of this machine: 4.2 GHz; ticks are reported as they are
        let work: serde_json::Map<String, Value> =
            WORK.iter().enumerate().map(|(k, name)| ((*name).into(), json!([sum(&|c| c.ticks[k]), sum(&|c| c.number[k])]))).collect();
        let early = self.front.lock().unwrap().early;
        json!({"workers": counts.len(), "objects_made": sum(&|c| c.made), "blocks": r.blocks, "blocks_handed_over_early": early, "blocks_on_the_stock_path": r.plain, "ends": r.ends, "new_programs": r.programs,
            "steps": (0..2).map(|k| (0..8).map(|x| sum(&|c| c.steps[k][x])).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "early_runs_of_later_blocks": sum(&|c| c.before), "early_runs_on_an_older_bank": sum(&|c| c.late), "work_ticks_and_number": work,
            "ticks_to_choose_and_number": [sum(&|c| c.chosen.0), sum(&|c| c.chosen.1)],
            "ticks_to_take_apart": [sum(&|c| c.parts[0]), sum(&|c| c.parts[1]), sum(&|c| c.parts[2])],
            "main_ticks_until_open": r.open, "main_ticks_until_committed": r.wait,
            "main_ticks_in_settle": r.settle})
    }
}
