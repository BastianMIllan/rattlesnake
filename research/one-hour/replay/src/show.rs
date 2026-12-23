// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Lines for humans while the replay runs. The replay only adds to a few counters; the printing is done by other threads.

use {
    crate::{clock, engine::Columns, window::Window},
    serde_json::{Value, json},
    solana_runtime::bank::Bank,
    std::{
        collections::BTreeMap,
        fs,
        io::{IsTerminal, Write},
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        },
        time::Duration,
    },
};

#[derive(Default)]
pub struct Progress {
    /// clock::now() when the clock started, 0 before
    pub start: AtomicU64,
    /// 0 while it runs
    pub end: AtomicU64,
    pub blocks: AtomicU64,
    pub transactions: AtomicU64,
    /// the last finished slot
    pub slot: AtomicU64,
    pub wrong: AtomicBool,
}

impl Progress {
    fn seconds(&self) -> f64 {
        let end = match self.end.load(Relaxed) {
            0 => clock::now(),
            end => end,
        };
        (end - self.start.load(Relaxed)) as f64 / 1e9
    }
    /// Prints one line per second (on a terminal: always the same line) until the clock stops.
    pub fn show(self: &Arc<Self>, window: Arc<Window>) -> std::thread::JoinHandle<()> {
        let this = self.clone();
        let total = window.blocks().count();
        let line = move || {
            let slot = this.slot.load(Relaxed);
            let chain = if slot == 0 { 0 } else { window.row(slot).time - window.start.time };
            let (blocks, seconds) = (this.blocks.load(Relaxed), this.seconds());
            let mut out = std::io::stdout().lock();
            let (begin, end) = if out.is_terminal() { ("\r", "") } else { ("", "\n") };
            let _ = write!(
                out,
                "{begin}{:5.1} % done | {blocks} of {total} blocks | {} transactions | {}:{:02} minutes of Solana in {seconds:.1} s | {} {end}",
                100.0 * blocks as f64 / total as f64,
                this.transactions.load(Relaxed),
                chain / 60,
                chain % 60,
                if this.wrong.load(Relaxed) { "SOMETHING IS WRONG" } else { "all hashes right so far" },
            );
            let _ = out.flush();
            this.end.load(Relaxed) != 0
        };
        std::thread::spawn(move || {
            while !line() {
                std::thread::sleep(Duration::from_secs(1));
            }
            println!();
        })
    }
}

/// Memory of this process in MB: now, at most.
pub fn memory() -> (u64, u64) {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let value = |name| status.lines().find_map(|l| l.strip_prefix(name)?.trim().split(' ').next()?.parse::<u64>().ok()).unwrap_or(0) / 1024;
    (value("VmRSS:"), value("VmHWM:"))
}

/// What Agave's program cache counts. It starts from zero with every new bank, so the numbers are added up here.
#[derive(Default)]
pub struct Programs([u64; 7]);

impl Programs {
    /// for the first time or after a change; loaded again because the cache had thrown it out; ...
    const NAMES: [&str; 7] = ["loaded", "loaded_again", "thrown_out", "loaded_twice", "outdated", "found", "not_found"];

    pub fn add(&mut self, bank: &Bank) {
        let cache = bank.get_transaction_processor().global_program_cache.read().unwrap();
        let (s, n) = (&cache.stats, |x: &AtomicU64| x.load(Relaxed));
        let outdated = n(&s.prunes_orphan) + n(&s.prunes_stale);
        let block = [n(&s.insertions), n(&s.reloads), s.evictions.values().sum(), n(&s.replacements), outdated, n(&s.hits), n(&s.misses)];
        self.0.iter_mut().zip(block).for_each(|(sum, n)| *sum += n);
    }
    pub fn json(&self) -> Value {
        json!(Self::NAMES.into_iter().zip(self.0).collect::<BTreeMap<_, _>>())
    }
}

/// A row of numbers after every so many blocks.
pub struct Table {
    every: u64,
    progress: Arc<Progress>,
    columns: Option<Columns>,
    blocks: u64,
    last: f64,
}

impl Table {
    pub fn new(every: u64, progress: Arc<Progress>, columns: Option<Columns>) -> Self {
        let more = columns.as_ref().map_or(String::new(), |c| format!("{} | ", c.0));
        println!(
            "ROW blocks | seconds | ms per block | memory MB | account files, MB | write cache slots, MB | compiled programs | machine code of Fang, MB | \
             {more}blocks that wait for the cleaning"
        );
        println!("ROW 0 | before the clock starts | | {}", memory().0);
        Self { every, progress, columns, blocks: 0, last: 0.0 }
    }
    pub fn block(&mut self, bank: &Bank) {
        self.blocks += 1;
        if self.blocks % self.every != 0 {
            return;
        }
        let seconds = self.progress.seconds();
        let db = &bank.rc.accounts.accounts_db;
        let (files, _) = db.get_storages(..);
        let programs = bank.get_transaction_processor().global_program_cache.read().unwrap().get_flattened_entries().len();
        #[cfg(feature = "fang")]
        let code = crate::fang::code_mb();
        #[cfg(not(feature = "fang"))]
        let code = 0;
        let more = self.columns.as_ref().map_or(String::new(), |c| format!("{} | ", c.1()));
        println!(
            "ROW {} | {seconds:.2} | {:.3} | {} | {}, {} | {}, {} | {} | {} | {more}{}",
            self.blocks,
            (seconds - self.last) * 1000.0 / self.every as f64,
            memory().0,
            files.len(),
            files.iter().map(|f| f.num_stored_bytes()).sum::<u64>() >> 20,
            db.accounts_cache.num_slots(),
            db.accounts_cache.size() >> 20,
            programs,
            code,
            self.progress.blocks.load(Relaxed) - self.blocks,
        );
        self.last = seconds;
    }
}
