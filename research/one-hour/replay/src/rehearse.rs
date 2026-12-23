// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! --rehearse: the same blocks are replayed once before the clock starts, and of that replay only the programs are kept, loaded and compiled, as a
//! validator has them that has been running for a while. The way is the same for every compiler, also for one that compiles a function when it is
//! called for the first time; --warm does nothing for such a compiler.

use {
    crate::{agave, clock::{self, Laps}, engine::Engine, reader::Reader, replay, start, verify, window::Window},
    crossbeam_channel::bounded,
    solana_program_runtime::{
        loaded_programs::ProgramRuntimeEnvironment,
        program_cache_entry::{ProgramCacheEntry, ProgramCacheEntryType},
    },
    solana_pubkey::Pubkey,
    solana_runtime::{bank::Bank, bank_forks::BankForks, installed_scheduler_pool::BankWithScheduler},
    solana_svm::transaction_processor::TransactionBatchProcessor,
    solana_svm_timings::ExecuteTimings,
    std::{path::Path, sync::Arc, time::Duration},
};

pub struct Known {
    /// the programs belong to these system calls and limits; the cache compares the address
    environment: ProgramRuntimeEnvironment,
    programs: Vec<(Pubkey, Arc<ProgramCacheEntry>)>,
}

/// The first replay: Agave's own scheduler and handler. Every bank hash is compared, the receipts are not.
pub fn run(window: &Arc<Window>, files: &Path, threads: usize, checks: usize) -> Known {
    let start = start::load(window, files, None, |_, _| {});
    let mut engine = agave::Pool::new(threads, checks, None, true);
    start.forks.write().unwrap().install_scheduler_pool(engine.schedulers());
    let migration = start.forks.read().unwrap().migration_status();
    let (go, wait) = bounded(1);
    let reader = Reader::start(window.clone(), wait, None, None, #[cfg(feature = "refuse")] None);
    go.send(()).unwrap();
    let mut steps = Laps::new(&["", "", "", "", "", ""]);
    let mut timings = ExecuteTimings::default();
    let mut parent = start.parent;
    let mut first = Some(engine.first_bank(BankWithScheduler::new_without_scheduler(start.first)));
    for row in window.blocks() {
        let block = reader.next().expect("a block").unwrap();
        let bank = first.take().unwrap_or_else(|| {
            let mut leader = *parent.leader();
            (leader.id, leader.vote_address) = (row.leader, row.leader_vote);
            let bank = Bank::new_from_parent(parent.clone(), leader, row.slot);
            start.forks.write().unwrap().insert(bank)
        });
        replay(&bank, &parent, block, row, window.shred_version(), &migration, &mut engine, &mut steps, &mut timings).unwrap();
        verify(&bank, &parent, row).unwrap();
        parent = bank.clone_without_scheduler();
    }
    let_them_finish();
    let processor = parent.get_transaction_processor();
    let slot = window.blocks().next().unwrap().slot;
    let kept = |entry: &ProgramCacheEntry| {
        // what was deployed on the way does not exist yet when the clock starts
        entry.deployment_slot < slot
            && matches!(entry.program, ProgramCacheEntryType::Loaded(_) | ProgramCacheEntryType::FailedVerification(_) | ProgramCacheEntryType::Closed)
    };
    let mut programs = processor.global_program_cache.read().unwrap().get_flattened_entries_for_tests();
    programs.retain(|(_, entry)| kept(entry));
    Known { environment: processor.program_runtime_environment.clone(), programs }
}

/// An engine may compile behind the replay, in threads of its own. They get the time to finish: until this process has had nothing to do for a fifth
/// of a second (less than 5 % of one processor), at most 90 seconds.
fn let_them_finish() {
    let begin = clock::now();
    let since = || (clock::now() - begin) as f64 / 1e9;
    let mut before = clock::processor();
    while since() < 90.0 {
        std::thread::sleep(Duration::from_millis(200));
        let now = clock::processor();
        if now - before < 10_000_000 {
            eprintln!("the engine had nothing left to do {:.1} s after the rehearsal", since());
            return;
        }
        before = now;
    }
    eprintln!("the engine was still at work {:.0} s after the rehearsal", since());
}

impl Known {
    /// The first bank of the second replay gets them, before anybody else has seen this bank.
    pub fn give(self, bank: &mut Bank) {
        let processor = bank.get_transaction_processor();
        assert!(**processor.program_runtime_environment == **self.environment, "other system calls or limits");
        // the field of the bank is private. The first `size_of::<Bank>()` bytes from its address on are ours alone here
        let at = std::ptr::from_ref(processor) as usize - std::ptr::from_ref(bank) as usize;
        assert!(at + size_of::<TransactionBatchProcessor<BankForks>>() <= size_of::<Bank>());
        unsafe {
            let processor = std::ptr::from_mut(bank).cast::<u8>().add(at).cast::<TransactionBatchProcessor<BankForks>>();
            (*processor).program_runtime_environment = self.environment.clone();
        }
        let mut cache = bank.get_transaction_processor().global_program_cache.write().unwrap();
        let count = self.programs.len();
        for (key, entry) in self.programs {
            cache.assign_program(&self.environment, key, bank.parent_slot(), entry);
        }
        eprintln!("{count} programs are known before the clock starts");
    }
}
