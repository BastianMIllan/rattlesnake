// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Agave on several cores: its published unified scheduler with its own threads (solana-unified-scheduler-pool), fed as the replay of a validator
//! feeds it. The code for that is private in solana-ledger (`confirm_slot_entries` in blockstore_processor.rs), so it is repeated here step by step:
//! the transactions of a batch of entries are hashed on four threads and handed to the scheduler; then the chain of hashes and the signatures are
//! checked by a pool of other threads, while the transactions already run; at the end of the block the replay waits for all verdicts.

use {
    crate::{
        clock,
        engine::{Engine, execute},
        judge::Sink,
    },
    agave_worker_pool::{WorkerPool, WorkerPoolConfig},
    bytes::Bytes,
    crossbeam_channel::{Receiver, Sender, bounded},
    rayon::ThreadPool,
    solana_cost_model::transaction_cost::TrackedCost,
    solana_entry::entry::{
        EntryType, EntryVerificationData, EntryView, UnverifiedSignatures, entry_views_to_verification_data, validate_and_hash_transactions,
    },
    solana_hash::Hash,
    solana_runtime::installed_scheduler_pool::{BankWithScheduler, InstalledSchedulerPoolArc, SchedulingContext},
    solana_svm_timings::ExecuteTimings,
    solana_transaction::TransactionVerificationMode::HashOnly,
    solana_transaction_error::TransactionResult,
    solana_unified_scheduler_logic::Task,
    solana_unified_scheduler_pool::{DefaultSchedulerPool, HandlerContext, PooledScheduler, SchedulerPool, TaskHandler},
    std::{
        any::Any,
        num::NonZeroUsize,
        ops::Range,
        sync::{
            Arc, OnceLock,
            atomic::{AtomicU64, Ordering::Relaxed},
        },
    },
};

/// The scheduler makes its handlers itself and passes nothing of ours to them.
static SINK: OnceLock<Sink> = OnceLock::new();
/// `clock::now` at the last commit
static LAST: AtomicU64 = AtomicU64::new(0);

/// Agave's `DefaultTaskHandler`, but the receipt goes to the judge.
#[derive(Debug)]
struct Judged;

impl TaskHandler for Judged {
    fn handle(timings: &mut ExecuteTimings, context: &SchedulingContext, task: &Task, _: &HandlerContext) -> TransactionResult<TrackedCost> {
        let result = execute(context.bank(), task.transaction(), task.task_id() as usize, SINK.get().unwrap(), timings);
        LAST.fetch_max(clock::now(), Relaxed);
        result
    }
}

/// So many threads hash transactions (`transaction_hash_verify_thread_pool`).
const HASHERS: usize = 4;
/// So many batches of entries a block can have (`MAX_FEC_SETS_PER_SLOT`), and two things are checked in each of them.
const CHECKS: usize = 2 * 1024;

/// What is checked while the transactions already run.
enum Check {
    /// the entries of a batch and the hash in front of them
    Chain(Vec<EntryVerificationData>, Hash),
    Signatures(UnverifiedSignatures<Bytes>),
}

impl Check {
    fn len(&self) -> usize {
        match self {
            Self::Chain(entries, _) => entries.len(),
            Self::Signatures(list) => list.len(),
        }
    }
    fn is_right(&self, i: usize) -> bool {
        match self {
            Self::Chain(entries, start) => entries[i].verify(if i == 0 { start } else { &entries[i - 1].hash }),
            Self::Signatures(list) => list.verify_signatures(i),
        }
    }
    fn verdict(&self, range: Range<usize>) -> Result<(), &'static str> {
        match (range.into_iter().all(|i| self.is_right(i)), self) {
            (true, _) => Ok(()),
            (false, Self::Chain(..)) => Err("the chain of hashes is broken"),
            (false, Self::Signatures(_)) => Err("signatures: SignatureFailure"),
        }
    }
}

type Verdict = (Arc<Check>, Result<(), &'static str>);

pub struct Pool {
    schedulers: InstalledSchedulerPoolArc,
    hashers: ThreadPool,
    checkers: WorkerPool<(Arc<Check>, Range<usize>)>,
    verdicts: Receiver<Verdict>,
    /// so many verdicts are still missing
    open: usize,
    /// of the block so far: number of transactions, hash of the last entry
    count: usize,
    last: Option<Hash>,
    in_batches: bool,
}

impl Pool {
    /// `threads` execute transactions; `checks` check signatures and the chain of hashes.
    /// Without a `sink`: with Agave's own handler. It keeps no receipts, so only the bank hashes are compared.
    pub fn new(threads: usize, checks: usize, sink: Option<Sink>, in_batches: bool) -> Self {
        #[cfg(feature = "jemalloc")]
        let arenas = Some(Arc::new(agave_jemalloc::group::ArenaGroup::new(threads, 16 << 20, 64 << 20).expect("arenas")));
        #[cfg(not(feature = "jemalloc"))]
        let arenas = None;
        let limit = crate::engine::LOG_LIMIT;
        let schedulers: InstalledSchedulerPoolArc = match sink {
            None => DefaultSchedulerPool::new(Some(threads), limit, None, None, None, arenas),
            Some(sink) => {
                SINK.set(sink).ok().unwrap();
                SchedulerPool::<PooledScheduler<Judged>, Judged>::new(Some(threads), limit, None, None, None, arenas)
            }
        };
        let number = NonZeroUsize::new(checks).expect("--checks=0");
        let room = NonZeroUsize::new(CHECKS * checks).unwrap();
        let (send, verdicts): (Sender<Verdict>, _) = bounded(room.get());
        let config = WorkerPoolConfig { job_queue_capacity: room, ..WorkerPoolConfig::new("check", number) };
        let checkers = WorkerPool::spawn(config, move |_| {
            let send = send.clone();
            move |(check, range): (Arc<Check>, Range<usize>)| {
                let verdict = check.verdict(range);
                let _ = send.send((check, verdict));
            }
        })
        .expect("threads for signatures");
        let hashers = rayon::ThreadPoolBuilder::new().num_threads(HASHERS).thread_name(|i| format!("hash{i}")).build().unwrap();
        Self { schedulers, hashers, checkers, verdicts, open: 0, count: 0, last: None, in_batches }
    }
    pub fn schedulers(&self) -> InstalledSchedulerPoolArc {
        self.schedulers.clone()
    }
    /// Every checker gets the same share of the work.
    fn check(&mut self, check: Check) {
        let n = check.len();
        let shares = self.checkers.num_workers().min(n);
        let check = Arc::new(check);
        let mut begin = 0;
        for i in 0..shares {
            let end = begin + n / shares + usize::from(i < n % shares);
            self.checkers.send((check.clone(), begin..end));
            begin = end;
        }
        self.open += shares;
    }
}

impl Engine for Pool {
    fn first_bank(&mut self, bank: BankWithScheduler) -> BankWithScheduler {
        let bank = bank.clone_without_scheduler();
        let scheduler = self.schedulers.take_scheduler(SchedulingContext::new(bank.clone()));
        BankWithScheduler::new(bank, scheduler)
    }
    fn in_batches(&self) -> bool {
        self.in_batches
    }
    fn run(&mut self, bank: &BankWithScheduler, entries: Vec<EntryView<Bytes>>, _: Option<Box<dyn Any + Send>>) -> Result<(), String> {
        let start = self.last.unwrap_or_else(|| bank.last_blockhash());
        self.last = Some(entries.last().map_or(start, |e| e.hash));
        let chain = entry_views_to_verification_data(&entries);
        let count = entries.iter().map(|e| e.transactions.len()).sum();
        let checked = validate_and_hash_transactions(entries, count, &self.hashers, |view| bank.verify_transaction(view, HashOnly))
            .map_err(|e| format!("a transaction is not valid: {e:?}"))?;
        for entry in checked.entries {
            let EntryType::Transactions(transactions) = entry else { continue };
            for tx in &transactions {
                // does it name too many accounts, or one of them twice?
                bank.prepare_unlocked_batch_from_single_tx(tx).lock_results()[0].clone().map_err(|e| format!("a transaction is not valid: {e:?}"))?;
            }
            let first = self.count;
            self.count += transactions.len();
            let tasks = transactions.into_iter().enumerate().map(|(i, tx)| (tx, (first + i) as u128));
            bank.schedule_transaction_executions(tasks).map_err(|e| format!("a transaction cannot be executed: {e:?}"))?;
        }
        self.check(Check::Chain(chain, start));
        self.check(Check::Signatures(checked.unverified_signatures));
        while let Ok((_, verdict)) = self.verdicts.try_recv() {
            self.open -= 1;
            verdict?;
        }
        Ok(())
    }
    fn last_commit(&self) -> Option<u64> {
        Some(LAST.load(Relaxed))
    }
    fn finish(&mut self, _: &BankWithScheduler) -> Result<(), String> {
        (self.count, self.last) = (0, None);
        for _ in 0..std::mem::take(&mut self.open) {
            self.verdicts.recv().expect("a checker has stopped").1?;
        }
        Ok(())
    }
}
