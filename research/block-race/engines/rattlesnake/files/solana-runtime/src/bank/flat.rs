//! prototype "flat": the bank side of the slot table (solana-svm/src/flat.rs): which batches may take
//! the fast path, and the hook that keeps the table in step with every store of this bank.
use {
    super::*,
    solana_accounts_db::storable_accounts::StorableAccounts,
    solana_instruction_error::InstructionError,
    solana_svm::{
        account_loader::CheckedTransactionDetails,
        flat::{Table, Tx},
        transaction_execution_result::TransactionExecutionDetails,
    },
    std::any::Any,
};

pub(super) type FastKeys = HashSet<Pubkey, solana_pubkey::PubkeyHasherBuilder>;
pub(super) fn fast_keys(keys: &Arc<ReservedAccountKeys>) -> Arc<(Arc<ReservedAccountKeys>, FastKeys)> {
    Arc::new((keys.clone(), keys.active.iter().copied().collect()))
}

/// environment of the last transaction, brought up to date for the next one
struct Env {
    feature_set: Arc<FeatureSet>,
    env: TransactionProcessingEnvironment,
}

/// as in do_load_execute_and_commit_transactions_with_pre_commit_callback
fn flat_config<'a>(
    recording_config: ExecutionRecordingConfig,
    log_messages_bytes_limit: Option<usize>,
) -> TransactionProcessingConfig<'a> {
    TransactionProcessingConfig {
        account_overrides: None,
        log_messages_bytes_limit,
        limit_to_load_programs: false,
        recording_config,
        drop_on_failure: false,
        all_or_nothing: false,
        strict_nonce_size_check: false,
        drop_noop_transactions: false,
        drop_bail_out_transactions: false,
    }
}

/// as in do_load_and_execute_transactions
fn flat_counts(tx: &impl TransactionWithMeta, result: &TransactionProcessingResult) -> ProcessedTransactionCounts {
    let mut counts = ProcessedTransactionCounts::default();
    if let Ok(processed) = result {
        counts.signature_count = tx.signature_details().num_transaction_signatures();
        counts.processed_transactions_count = 1;
        counts.processed_non_vote_transactions_count = u64::from(!tx.is_simple_vote_transaction());
        counts.processed_with_successful_result_count = u64::from(processed.status().is_ok());
    }
    counts
}

impl Bank {
    /// Bit COMMIT: `commit_transactions` for one executed transaction, with the accounts from the context
    /// and everything known about their state before from the table.
    fn flat_commit(
        &self,
        tx: &impl TransactionWithMeta,
        x: &mut Tx,
        details: TransactionExecutionDetails,
        checked: &CheckedTransactionDetails,
    ) -> CommittedTransaction {
        assert!(
            !self.freeze_started(),
            "commit_transactions() working on a bank that is already frozen or is undergoing \
             freezing!"
        );
        let mut _t = rsflat::tnow();
        let success = details.status.is_ok();
        let has_nonce = x.nonce.is_some();
        self.increment_transaction_count(1);
        if !tx.is_simple_vote_transaction() {
            self.increment_non_vote_transaction_count_since_restart(1);
        }
        self.increment_signature_count(tx.signature_details().num_transaction_signatures());
        if !success {
            self.transaction_error_count.fetch_add(1, Relaxed);
        }
        self.is_delta.store(true, Relaxed);
        self.transaction_entries_count.fetch_add(1, Relaxed);
        self.transactions_per_entry_max.fetch_max(1, Relaxed);

        let fee_payer_post_balance = x.collect(tx, success);
        rsflat::count(1, x.store.len() as u64);
        let mut stats = BankHashStats::default();
        for (_, account) in &x.store {
            stats.update(account);
        }
        self.bank_hash_stats.accumulate(&stats);
        rsflat::lap(57, &mut _t);

        let bank_id = self.bank_id();
        let mut lock = self.transaction_processor.flat.lock().unwrap();
        match lock.as_mut() {
            Some(t) if t.version == x.version && t.in_step(bank_id.into()) => {
                self.flat_enqueue(t, x);
                rsflat::lap(64, &mut _t);
                let accounts = x.store.iter().map(|(i, account)| {
                    let rec = &t.recs[x.idx[*i as usize] as usize];
                    (&rec.key, account, rec.present())
                });
                self.rc.accounts.accounts_db.flat_store(self.slot(), bank_id, accounts);
                if t.only_we_stored() {
                    for (i, account) in &x.store {
                        t.set(x.idx[*i as usize], account);
                    }
                }
            }
            _ => {
                // the table was dropped while the transaction ran
                drop(lock);
                rsflat::event(44);
                let accounts: Vec<_> =
                    x.store.iter().map(|(i, account)| (x.parts.accounts.key(*i as usize), account)).collect();
                let to_store = (self.slot(), accounts.as_slice());
                self.enqueue_on_chain_accounts_lt_hash_updates(&to_store);
                self.flat_store(to_store, None);
                lock = self.transaction_processor.flat.lock().unwrap();
            }
        }
        drop(lock);
        rsflat::lap(58, &mut _t);

        if success {
            x.find_stakes();
            if !x.stakes.is_empty() {
                let new_warmup_cooldown_rate_epoch = self.new_warmup_cooldown_rate_epoch();
                let in_epoch_rewards_period = self.in_epoch_rewards_period();
                let remove_inactive_stakes = self.feature_set.snapshot().remove_inactive_stakes;
                for i in &x.stakes {
                    let i = *i as usize;
                    self.stakes_cache.check_and_store(
                        x.parts.accounts.key(i),
                        &x.parts.accounts.account(i),
                        new_warmup_cooldown_rate_epoch,
                        in_epoch_rewards_period,
                        remove_inactive_stakes,
                    );
                }
            }
        }
        if let Some(deltas) = &details.accounts_deltas {
            self.update_accounts_data_size_delta_on_chain(
                deltas.accounts_resize_delta.saturating_sub_unsigned(deltas.accounts_uninitialized_size),
            );
        }
        rsflat::lap(59, &mut _t);

        {
            let mut status_cache = self.status_cache.write().unwrap();
            // nonce transactions are protected from replay by the nonce
            if rsflat::on(rsflat::STATUS) {
                let keys = [
                    (!has_nonce).then(|| tx.message_hash().as_ref()),
                    self.store_transaction_signatures_in_status_cache.then(|| tx.signature().as_ref()),
                ];
                status_cache.flat_insert(tx.recent_blockhash(), keys, self.slot(), details.status.clone());
            } else {
                if !has_nonce {
                    status_cache.insert(tx.recent_blockhash(), tx.message_hash(), self.slot(), details.status.clone());
                }
                if self.store_transaction_signatures_in_status_cache {
                    status_cache.insert(tx.recent_blockhash(), tx.signature(), self.slot(), details.status.clone());
                }
            }
        }
        let fee_details = checked.flat_fee_details();
        self.collector_fee_details.write().unwrap().accumulate(&fee_details);
        rsflat::lap(60, &mut _t);

        CommittedTransaction {
            status: details.status,
            log_messages: details.log_messages,
            inner_instructions: details.inner_instructions,
            return_data: details.return_data,
            executed_units: details.executed_units,
            fee_details,
            loaded_account_stats: TransactionLoadedAccountsStats {
                loaded_accounts_count: x.parts.accounts.len(),
                loaded_accounts_data_size: x.size,
            },
            fee_payer_post_balance: Some(fee_payer_post_balance),
        }
    }

    /// `tx` runs after `distance` - 1 others: fetch what it needs. No effect but on the caches and on the accounts the table knows
    pub fn flat_look(&self, tx: &impl TransactionWithMeta, distance: usize) {
        let mut lock = self.transaction_processor.flat.lock().unwrap();
        let Some(t) = lock.as_mut() else { return };
        if t.in_step(self.bank_id().into()) {
            self.transaction_processor.flat_look(t, self, tx, distance);
        }
    }

    fn flat_env(&self, old: Option<Box<dyn Any + Send + Sync>>) -> Box<Env> {
        let (blockhash, blockhash_lamports_per_signature) = self.last_blockhash_and_lamports_per_signature();
        let execution = &self.transaction_processor.program_runtime_environment;
        let deployment = self.transaction_processor.deployment_env_override().unwrap_or(execution);
        if let Some(mut old) = old.and_then(|old| old.downcast::<Env>().ok()) {
            let env = &mut old.env;
            // the old value holds these Arcs, so an equal address is an unchanged object
            if Arc::ptr_eq(&old.feature_set, &self.feature_set)
                && env.program_runtime_environments.get_env_for_execution() == execution
                && env.program_runtime_environments.get_env_for_deployment() == deployment
            {
                env.blockhash = blockhash;
                env.blockhash_lamports_per_signature = blockhash_lamports_per_signature;
                env.alpenglow_migration_succeeded = self.is_alpenglow();
                env.epoch_total_stake = self.get_current_epoch_total_stake();
                env.rent = self.rent_collector.rent.clone();
                return old;
            }
        }
        Box::new(Env {
            feature_set: self.feature_set.clone(),
            env: TransactionProcessingEnvironment {
                blockhash,
                blockhash_lamports_per_signature,
                alpenglow_migration_succeeded: self.is_alpenglow(),
                epoch_total_stake: self.get_current_epoch_total_stake(),
                feature_set: self.feature_set.runtime_features(),
                program_runtime_environments: ProgramRuntimeEnvironments::new(execution.clone(), deployment.clone()),
                rent: self.rent_collector.rent.clone(),
            },
        })
    }

    /// Fast path for a batch of one transaction. None: nothing has happened, the stock path must do it.
    /// The caller holds the execution guard and has no callback between execution and commit.
    pub(super) fn flat_batch(
        &self,
        batch: &TransactionBatch<impl TransactionWithMeta>,
        recording_config: ExecutionRecordingConfig,
        timings: &mut ExecuteTimings,
        log_messages_bytes_limit: Option<usize>,
    ) -> Option<Vec<TransactionCommitResult>> {
        let mut _t = rsflat::tnow();
        let txs = batch.sanitized_transactions();
        let [tx] = txs else { return None };
        let accounts_db = &self.rc.accounts.accounts_db;
        solana_program_runtime::solana_sbpf::step::phase(3);
        if !matches!(batch.lock_results()[..], [Ok(())])
            || recording_config.enable_transaction_balance_recording
            || self.transaction_debug_keys.is_some()
            || accounts_db.has_accounts_update_notifier()
            || !accounts_db.account_indexes.is_empty()
            || self.transaction_log_collector_config.read().unwrap().filter != TransactionLogCollectorFilter::None
        {
            return None;
        }
        let mut checked = self.check_transactions_before_execution(
            txs,
            batch.lock_results(),
            self.max_processing_age(),
            &mut TransactionErrorMetrics::default(),
        );
        let Some(Ok(checked)) = checked.pop() else { return None };
        rsflat::lap(50, &mut _t);

        let processor = &self.transaction_processor;
        let mut lock = processor.flat.lock().unwrap();
        let t: &mut Table = lock.get_or_insert_with(solana_svm::flat::first);
        t.for_features(&self.feature_set);
        if !t.sync(self.bank_id().into()) {
            return None;
        }
        let mut x: Box<Tx> = t.pool.pop().unwrap_or_default();
        let env = self.flat_env(x.ext.take());
        rsflat::lap(62, &mut _t);
        if rsflat::on(rsflat::CONTEXT) {
            if !processor.flat_fill(t, &mut x, self, tx, &checked, &env.env) {
                rsflat::event(41);
                x.finish();
                x.ext = Some(env);
                t.pool.push(x);
                return None;
            }
            drop(lock);
            rsflat::event(40);
            solana_program_runtime::solana_sbpf::step::phase(4);
            let details = processor.flat_run(
                &mut x,
                self,
                tx,
                &checked,
                &env.env,
                &flat_config(recording_config, log_messages_bytes_limit),
                timings,
            );
            _t = rsflat::tnow();
            solana_program_runtime::solana_sbpf::step::phase(5);
            let bailed_out =
                matches!(details.status, Err(TransactionError::InstructionError(_, InstructionError::BailOut)));
            let result = if bailed_out {
                Err(TransactionError::BailOut)
            } else if rsflat::on(rsflat::COMMIT) {
                Ok(self.flat_commit(tx, &mut x, details, &checked))
            } else {
                let result = Ok(x.executed(details, &checked));
                let counts = flat_counts(tx, &result);
                self.commit_transactions(txs, vec![result], &counts, timings).pop().unwrap()
            };
            _t = rsflat::tnow();
            x.finish();
            x.ext = Some(env);
            if let Some(t) = processor.flat.lock().unwrap().as_mut() {
                t.learn(&mut x);
                t.pool.push(x);
            }
            rsflat::lap(63, &mut _t);
            return Some(vec![result]);
        }
        let loaded = processor.flat_load(t, &mut x, self, tx, &checked, &env.env);
        let Some(loaded) = loaded else {
            rsflat::event(41);
            x.ext = Some(env);
            t.pool.push(x);
            return None;
        };
        drop(lock);
        rsflat::event(40);
        _t = rsflat::tnow();
        let result = processor.flat_execute(
            &mut x,
            self,
            tx,
            loaded,
            &env.env,
            &flat_config(recording_config, log_messages_bytes_limit),
            timings,
        );
        rsflat::lap(16, &mut _t);
        x.ext = Some(env);
        {
            let mut lock = processor.flat.lock().unwrap();
            if let Some(t) = lock.as_mut() {
                t.learn(&mut x);
                t.pool.push(x);
            }
        }
        let counts = flat_counts(tx, &result);
        rsflat::lap(63, &mut _t);
        Some(self.commit_transactions(txs, vec![result], &counts, timings))
    }

    /// Every store of this bank passes here, so that the table has the new accounts right after.
    pub(super) fn flat_store<'a>(
        &self,
        accounts: impl StorableAccounts<'a>,
        transactions: Option<&'a [&'a SanitizedTransaction]>,
    ) {
        let bank_id = self.bank_id();
        let mut lock = None;
        if rsflat::on(rsflat::TABLE) && !accounts.is_empty() {
            let mut table = self.transaction_processor.flat.lock().unwrap();
            // if the table is behind already it will be dropped at the next use
            if let Some(t) = table.as_mut()
                && t.in_step(bank_id.into())
            {
                t.changing.clear();
                for i in 0..accounts.len() {
                    if let Some(r) = t.find(accounts.pubkey(i)) {
                        let account = accounts.account(i, |account| account.take_account());
                        t.changing.push((r, account));
                    }
                }
                lock = Some(table);
            }
        }
        self.rc.accounts.store_accounts(accounts, bank_id, transactions, &self.ancestors);
        if let Some(t) = lock.as_mut().and_then(|table| table.as_mut()) {
            t.stored();
        }
    }
}
