// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What a contestant may bring along: the way in which the transactions of a block are checked and executed. The rest of the replay is the same
//! code for all.

use {
    crate::{
        judge::{Receipt, Sink},
        reader::Block,
    },
    bytes::Bytes,
    crossbeam_channel::{Receiver, TryRecvError},
    serde_json::Value,
    solana_cost_model::{cost_model::CostModel, transaction_cost::TrackedCost},
    solana_entry::entry::EntryView,
    solana_runtime::{bank::Bank, installed_scheduler_pool::BankWithScheduler},
    solana_svm::transaction_processor::ExecutionRecordingConfig,
    solana_svm_timings::ExecuteTimings,
    solana_transaction_error::{TransactionError, TransactionResult},
    std::{any::Any, time::Duration},
};

pub use solana_runtime_transaction::runtime_transaction::ReplayTransaction;

/// Called by the reader as soon as a block is taken apart, long before its turn. The result comes back with the block.
pub type Look = Box<dyn Fn(&Block) -> Option<Box<dyn Any + Send>> + Send>;

/// More columns for the table of `--rows`: their heads, and a function that says what stands in them now (both with ` | ` between two columns). The
/// thread that prints the table calls it, beside the replay.
pub type Columns = (&'static str, Box<dyn Fn() -> String + Send>);

pub trait Engine {
    fn look(&self) -> Option<Look> {
        None
    }
    /// The bank of the first block exists before the clock starts.
    fn first_bank(&mut self, bank: BankWithScheduler) -> BankWithScheduler {
        bank
    }
    /// Does `run` want every batch of entries as soon as its turn has come, or the entries of the whole block at once?
    fn in_batches(&self) -> bool {
        false
    }
    /// Checks the chain of hashes over the entries of a block (all but its last tick) and checks and executes their transactions.
    /// May return earlier; then the bank must have a scheduler, for which the footer waits.
    fn run(&mut self, bank: &BankWithScheduler, entries: Vec<EntryView<Bytes>>, prepared: Option<Box<dyn Any + Send>>) -> Result<(), String>;
    /// If `run` returns earlier: when the last transaction was committed (`clock::now`). Only for the table of times.
    fn last_commit(&self) -> Option<u64> {
        None
    }
    /// Called behind the footer of the block. Returns when all checks are done.
    fn finish(&mut self, _: &BankWithScheduler) -> Result<(), String> {
        Ok(())
    }
    fn columns(&self) -> Option<Columns> {
        None
    }
    /// This bank was refused after `run`, and with it all blocks that `look` has seen and that have had no bank yet.
    #[cfg(feature = "refuse")]
    fn refused(&mut self, _: &BankWithScheduler) {}
    /// after the last block
    fn report(&mut self) -> Value {
        Value::Null
    }
}

/// The next thing from another thread, or None when there will be no more. It looks once per millisecond instead of sleeping until it is woken:
/// waking a thread costs the sender a system call, and the sender is on the clock.
pub fn fetch<T>(from: &Receiver<T>) -> Option<T> {
    loop {
        match from.try_recv() {
            Ok(x) => return Some(x),
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(1)),
            Err(TryRecvError::Disconnected) => return None,
        }
    }
}

/// Agave's limit for the log of one transaction.
pub const LOG_LIMIT: Option<usize> = Some(10_000);

/// What is recorded beside the changes of accounts. `everything` is what the judge needs; a validator that only votes records nothing.
pub fn recording(everything: bool) -> ExecutionRecordingConfig {
    ExecutionRecordingConfig {
        enable_cpi_recording: everything,
        enable_log_recording: everything,
        enable_return_data_recording: everything,
        enable_transaction_balance_recording: false,
    }
}

/// Executes and commits one transaction, as `execute_batch` of solana-runtime does, and hands the receipt to the judge.
pub fn execute(bank: &Bank, tx: &ReplayTransaction, index: usize, sink: &Sink, timings: &mut ExecuteTimings) -> TransactionResult<TrackedCost> {
    let batch = bank.prepare_unlocked_batch_from_single_tx(tx);
    let (mut results, _) = bank.load_execute_and_commit_transactions_with_pre_commit_callback(
        &batch,
        recording(sink.everything),
        timings,
        LOG_LIMIT,
        // a transaction that cannot even be charged makes the block invalid
        |results| results.iter().find_map(|r| r.as_ref().err()).map_or(Ok(()), |e| Err(e.clone())),
    )?;
    let result = results.pop().ok_or(TransactionError::CommitCancelled)?;
    let done = result.as_ref().map_err(Clone::clone)?;
    let cost =
        CostModel::calculate_cost_for_executed_transaction(tx, done.executed_units, done.loaded_account_stats.loaded_accounts_data_size, &bank.feature_set)
            .tracked_cost();
    sink.give(Receipt::new(bank.slot(), index, result, tx));
    Ok(cost)
}
