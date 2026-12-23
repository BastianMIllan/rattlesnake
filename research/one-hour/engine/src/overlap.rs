// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Fang on several cores with the transactions of several blocks at once (feature "overlap"). The reader hands every block to the scheduler as soon as
//! it is taken apart; the scheduler (`stream`) runs its transactions early and commits them when the bank of the block is there.

#[path = "large.rs"]
pub mod large;
#[path = "stream.rs"]
pub mod stream;
#[path = "sample.rs"]
mod sample;

use {
    crate::{
        engine::{Columns, Engine, Look, ReplayTransaction, recording},
        judge::{Receipt, Sink},
        reader::Block,
    },
    bytes::Bytes,
    crossbeam_channel::{Receiver, Sender, unbounded},
    serde_json::Value,
    solana_entry::{
        block_component::{ParsedBlockComponent, VersionedBlockFooter, VersionedBlockMarker},
        entry::EntryView,
    },
    solana_runtime::{
        bank::{Bank, flat::wave::Tail},
        installed_scheduler_pool::BankWithScheduler,
    },
    solana_svm::transaction_commit_result::TransactionCommitResult,
    std::{
        any::Any,
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering::Relaxed},
        },
    },
    stream::{Next, Results, Settings, Stream, Writes},
};

/// Every receipt goes to the judge as soon as its transaction is committed.
struct Judged(Sink);
impl Results for Judged {
    fn give(&self, slot: u64, index: usize, tx: &ReplayTransaction, result: TransactionCommitResult, _: Writes) {
        self.0.give(Receipt::new(slot, index, result, tx));
    }
}

pub struct Overlap {
    stream: Option<Stream>,
    send: Sender<Next>,
    last: Option<Arc<Bank>>,
    /// for the table of a long run, see `Stream::state`
    state: Arc<[AtomicU64; 3]>,
    #[cfg(feature = "later")]
    programs: crate::later::Programs,
}

impl Overlap {
    pub fn new(threads: usize, sink: Sink) -> Self {
        crate::fang::share_table();
        // the store of programs has to be there before the first program is loaded
        #[cfg(feature = "later")]
        let programs = crate::later::Programs::start();
        let (send, blocks): (_, Receiver<Next>) = unbounded();
        let ready = || {
            solana_program_runtime::cross::ready();
            sample::start();
        };
        let settings = Settings { recording: recording(sink.everything), signatures: true, strict: true, ready };
        let stream = Stream::start(threads, settings, Arc::new(Judged(sink)), Box::new(move || blocks.try_recv().ok()));
        Self {
            stream: Some(stream),
            send,
            last: None,
            state: Arc::default(),
            #[cfg(feature = "later")]
            programs,
        }
    }
}

/// A block as the scheduler wants it: all entries but the last tick, and what its end says about the next block.
pub fn next(block: &Block) -> Next {
    let (mut entries, mut last, mut footer) = (vec![], None, None);
    for part in &block.parts {
        match &part.content {
            ParsedBlockComponent::EntryBatch(batch) => {
                // the last batch is the tick behind the footer
                if footer.is_none() {
                    entries.extend(batch);
                } else {
                    last = batch.last().map(|e| e.hash);
                }
            }
            ParsedBlockComponent::BlockMarker(VersionedBlockMarker::V1(marker)) => {
                if let Some(VersionedBlockFooter::V1(f)) = marker.as_block_footer() {
                    footer = Some(Arc::new(f.clone()));
                }
            }
        }
    }
    let tail = footer.zip(last).and_then(|(footer, blockhash)| {
        let nanos = footer.block_producer_time_nanos.try_into().ok()?;
        Some(Tail { slot: block.slot, bank_hash: footer.bank_hash, nanos, blockhash, footer: Some(footer) })
    });
    Next::new(block.slot, entries.into_iter(), tail)
}

impl Engine for Overlap {
    fn look(&self) -> Option<Look> {
        let send = self.send.clone();
        #[cfg(feature = "later")]
        let programs = crate::later::look();
        Some(Box::new(move |block| {
            #[cfg(feature = "later")]
            if let Some(look) = &programs {
                look(block);
            }
            let _ = send.send(next(block));
            None
        }))
    }
    #[cfg(feature = "later")]
    fn first_bank(&mut self, bank: BankWithScheduler) -> BankWithScheduler {
        self.programs.follow(&bank);
        bank
    }
    fn run(&mut self, bank: &BankWithScheduler, _: Vec<EntryView<Bytes>>, _: Option<Box<dyn Any + Send>>) -> Result<(), String> {
        let bank = bank.clone_without_scheduler();
        #[cfg(feature = "later")]
        self.programs.follow(&bank);
        self.stream.as_mut().unwrap().run(&bank).map_err(|e| format!("the block is not valid: {e}"))?;
        self.last = Some(bank);
        let (ends, records, mb) = self.stream.as_ref().unwrap().state();
        self.state.iter().zip([ends, records.into(), mb]).for_each(|(to, x)| to.store(x, Relaxed));
        Ok(())
    }
    fn columns(&self) -> Option<Columns> {
        let state = self.state.clone();
        let now = move || state.iter().map(|x| x.load(Relaxed).to_string()).collect::<Vec<_>>().join(" | ");
        Some(("new starts | accounts in the table | their MB", Box::new(now)))
    }
    fn finish(&mut self, bank: &BankWithScheduler) -> Result<(), String> {
        self.stream.as_mut().unwrap().settle(bank).map_err(|e| format!("the block is not valid: {e}"))
    }
    #[cfg(feature = "refuse")]
    fn refused(&mut self, bank: &BankWithScheduler) {
        self.stream.as_mut().unwrap().refuse(&bank.clone_without_scheduler());
    }
    fn report(&mut self) -> Value {
        let report = match (self.stream.take(), &self.last) {
            (Some(stream), Some(bank)) => stream.finish(bank),
            _ => Value::Null,
        };
        sample::write();
        #[cfg(feature = "later")]
        let report = match report {
            Value::Object(mut all) => {
                all.insert("later".into(), self.programs.report());
                Value::Object(all)
            }
            other => other,
        };
        report
    }
}
