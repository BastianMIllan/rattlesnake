// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What a validator does behind the replay, on threads of its own: blocks become final, their banks are dropped, the changed accounts go from the
//! write cache into files, old versions are cleaned and files with holes are rewritten.
//!
//! These are the calls of Agave's `AccountsBackgroundService` in the same order, with one difference: a validator looks at the clock on the wall
//! (clean after 60 seconds, shrink after 1 second), this program at the clock of the chain. So every contestant does the same work per block, and
//! a fast replay cannot skip it.

use {
    crate::{
        clock,
        engine::{Columns, fetch},
        show::{Progress, Table},
        window::Window,
    },
    crossbeam_channel::{Receiver, Sender, bounded},
    solana_runtime::{
        accounts_background_service::ROOTED_SLOTS_TO_KEEP_IN_CACHE, bank::Bank, bank_forks::BankForks, installed_scheduler_pool::BankWithScheduler,
    },
    std::{
        sync::{
            Arc, Mutex, RwLock,
            atomic::{AtomicU64, Ordering::Relaxed},
        },
        thread::{Builder, JoinHandle},
    },
};

/// Seconds of the chain between two rounds of cleaning, and between two looks for files with holes; the numbers are Agave's.
pub const CLEAN: i64 = 60;
const SHRINK: i64 = 1;
/// So many blocks may wait before the replay has to wait for them.
const BEHIND: usize = 256;

pub struct House {
    forks: Arc<RwLock<BankForks>>,
    turn: Arc<Mutex<()>>,
    send: Option<Sender<(Arc<Bank>, Arc<Bank>)>>,
    threads: Vec<JoinHandle<()>>,
    /// nanoseconds of work: making blocks final, looking after the accounts
    pub busy: Arc<[AtomicU64; 2]>,
}

impl House {
    /// `clean`: seconds of the chain between two rounds of cleaning. `every`: print a row of numbers after so many blocks, with the `columns` of the engine.
    pub fn start(
        window: Arc<Window>, forks: Arc<RwLock<BankForks>>, progress: Arc<Progress>, clean: i64, every: Option<u64>, columns: Option<Columns>,
    ) -> Self {
        let (send, frozen) = bounded(BEHIND);
        let (send_root, roots) = bounded(BEHIND);
        let busy: Arc<[AtomicU64; 2]> = Arc::default();
        let (time0, time1) = (busy.clone(), busy.clone());
        let turn: Arc<Mutex<()>> = Arc::default();
        let (forks1, turn1) = (forks.clone(), turn.clone());
        let table = every.map(|n| Table::new(n, progress, columns));
        let threads = vec![
            Builder::new().name("finality".into()).spawn(move || finality(frozen, send_root, &forks1, &turn1, &time0[0])).unwrap(),
            Builder::new().name("accounts".into()).spawn(move || accounts(roots, &window, clean, table, &time1[1])).unwrap(),
        ];
        Self { forks, turn, send: Some(send), threads, busy }
    }
    /// Makes the bank of the next block and adds it to the forks. No block becomes final meanwhile (`turn`), and the forks are not locked while the bank
    /// is made: that needs the program cache, and a thread that has just loaded a program holds the cache while it asks the forks.
    pub fn insert(&self, make: impl FnOnce() -> Bank) -> BankWithScheduler {
        let _turn = self.turn.lock().unwrap();
        let bank = make();
        self.forks.write().unwrap().insert(bank)
    }
    /// Takes the bank of a refused block away; no transaction runs any more.
    #[cfg(feature = "refuse")]
    pub fn remove(&self, slot: u64) {
        let _turn = self.turn.lock().unwrap();
        self.forks.write().unwrap().clear_bank(slot, false);
    }
    /// The bank hash of this block is right: the block is final. Nobody needs the bank of its parent any more.
    pub fn is_final(&self, bank: Arc<Bank>, parent: Arc<Bank>) {
        self.send.as_ref().unwrap().send((bank, parent)).expect("the housekeeping has stopped");
    }
    /// Waits until everything is done for all blocks.
    pub fn finish(&mut self) {
        self.send = None;
        for t in self.threads.drain(..) {
            t.join().expect("the housekeeping has failed");
        }
    }
}

/// Every block becomes the root as soon as its hash is right. The bank of its parent is dropped here.
fn finality(frozen: Receiver<(Arc<Bank>, Arc<Bank>)>, roots: Sender<Arc<Bank>>, forks: &RwLock<BankForks>, turn: &Mutex<()>, busy: &AtomicU64) {
    while let Some((bank, parent)) = fetch(&frozen) {
        let t = clock::now();
        // A waiting writer goes before a new reader, and a thread with the program cache in its hands may want to read the forks. So while this one holds
        // the forks and waits for the cache, nobody may wait for writing.
        let my_turn = turn.lock().unwrap();
        forks.read().unwrap().root_program_cache(bank.slot());
        let old = forks.write().unwrap().set_root(bank.slot(), None, None);
        drop(my_turn);
        drop((old, parent));
        busy.fetch_add(clock::now() - t, Relaxed);
        roots.send(bank).expect("the housekeeping has stopped");
    }
}

/// The loop of `AccountsBackgroundService`. The rows of numbers are printed here, because nobody may list the files while they are shrunk.
fn accounts(roots: Receiver<Arc<Bank>>, window: &Window, every: i64, mut table: Option<Table>, busy: &AtomicU64) {
    let (mut cleaned, mut shrunk) = (window.start.time, window.start.time);
    for bank in roots {
        let t = clock::now();
        let time = window.row(bank.slot()).time;
        let db = &bank.rc.accounts.accounts_db;
        // the times are whole seconds
        let clean = time - cleaned >= every;
        let up_to = bank.slot().saturating_sub(ROOTED_SLOTS_TO_KEEP_IN_CACHE + 1);
        db.flush_accounts_cache(clean, Some(up_to));
        if clean {
            db.clean_accounts(up_to);
            cleaned = time;
        }
        if clean || time - shrunk >= SHRINK {
            if clean {
                db.shrink_ancient_slots(bank.epoch_schedule());
            }
            bank.shrink_candidate_slots();
            shrunk = time;
        }
        busy.fetch_add(clock::now() - t, Relaxed);
        if let Some(table) = &mut table {
            table.block(&bank);
        }
    }
}
