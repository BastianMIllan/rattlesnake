// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! One transaction after the other on the thread of the replay.

use {
    crate::{
        engine::{Engine, execute},
        judge::Sink,
    },
    bytes::Bytes,
    solana_entry::entry::{EntryView, entry_views_to_verification_data},
    solana_runtime::{installed_scheduler_pool::BankWithScheduler, transaction_execution::check_block_cost_limits},
    solana_svm_timings::ExecuteTimings,
    solana_transaction::TransactionVerificationMode::FullVerification,
    std::any::Any,
};

/// So many transactions are checked before the first of them runs.
const CHUNK: usize = 16;

pub struct Serial {
    sink: Sink,
    #[cfg(feature = "later")]
    programs: crate::later::Programs,
}

impl Serial {
    pub fn new(sink: Sink) -> Self {
        Self {
            sink,
            #[cfg(feature = "later")]
            programs: crate::later::Programs::start(),
        }
    }
}

impl Engine for Serial {
    #[cfg(feature = "later")]
    fn look(&self) -> Option<crate::engine::Look> {
        crate::later::look()
    }
    #[cfg(feature = "later")]
    fn first_bank(&mut self, bank: BankWithScheduler) -> BankWithScheduler {
        self.programs.follow(&bank);
        bank
    }
    #[cfg(feature = "later")]
    fn report(&mut self) -> serde_json::Value {
        serde_json::json!({"later": self.programs.report()})
    }
    fn run(&mut self, bank: &BankWithScheduler, entries: Vec<EntryView<Bytes>>, _: Option<Box<dyn Any + Send>>) -> Result<(), String> {
        #[cfg(feature = "later")]
        self.programs.follow(bank);
        let mut last = bank.last_blockhash();
        for entry in entry_views_to_verification_data(&entries) {
            if !entry.verify(&last) {
                return Err("the chain of hashes is broken".into());
            }
            last = entry.hash;
        }
        let mut timings = ExecuteTimings::default();
        let mut index = 0;
        let mut views = entries.into_iter().flat_map(|e| e.transactions);
        loop {
            let chunk: Vec<_> = views.by_ref().take(CHUNK).collect();
            if chunk.is_empty() {
                return Ok(());
            }
            #[cfg(feature = "fang")]
            let mut signatures = crate::fang::Signatures::check(&chunk);
            let mut checked = Vec::with_capacity(CHUNK);
            for view in chunk {
                #[cfg(feature = "fang")]
                signatures.next();
                checked.push(bank.verify_transaction(view, FullVerification));
            }
            #[cfg(feature = "fang")]
            signatures.end();
            for tx in checked {
                let done = tx.and_then(|tx| {
                    let cost = execute(bank, &tx, index, &self.sink, &mut timings)?;
                    check_block_cost_limits(&mut bank.write_cost_tracker().unwrap(), &tx, cost)
                });
                done.map_err(|e| format!("transaction {index}: {e:?}"))?;
                index += 1;
            }
        }
    }
}
