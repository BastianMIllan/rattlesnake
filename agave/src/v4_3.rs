// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What is particular to Agave 4.3.2: the features, and how a transaction is made.

use {
    solana_account::AccountSharedData,
    solana_instruction_error::InstructionError,
    solana_program_runtime::execution_budget::SVMTransactionExecutionBudget,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_sbpf::vm::Config,
    solana_svm_feature_set::SVMFeatureSet,
    solana_transaction_context::transaction::TransactionContext,
};

/// Default features, that is none, plus SIMD-0219's virtual address space adjustments, which turn
/// off the stack frame gaps and the aligned memory mapping.
pub fn features() -> SVMFeatureSet {
    SVMFeatureSet { virtual_address_space_adjustments: true, ..SVMFeatureSet::default() }
}

/// The settings that only this version of `solana-sbpf` has.
pub fn check(config: &Config) {
    assert!(config.enable_instruction_meter);
    assert!(config.enable_address_translation);
}

/// A transaction with these accounts and one instruction. In this version the units are the
/// `InvokeContext`'s.
pub fn transaction(
    accounts: Vec<(Pubkey, AccountSharedData)>,
    budget: &SVMTransactionExecutionBudget,
    _units: u64,
) -> TransactionContext<'static> {
    TransactionContext::new(
        accounts,
        Rent::default(),
        budget.max_instruction_stack_depth,
        budget.max_instruction_trace_length,
        1,
    )
}

/// Enters the next instruction.
pub fn push(context: &mut TransactionContext, _: &SVMFeatureSet) -> Result<(), InstructionError> {
    context.push()
}
