// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What is particular to Agave 4.5.1: the features of mainnet, and how a transaction is made.

use {
    solana_account::AccountSharedData,
    solana_instruction_error::InstructionError,
    solana_program_runtime::execution_budget::SVMTransactionExecutionBudget,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_sbpf::{ebpf, vm::Config},
    solana_svm_feature_set::SVMFeatureSet,
    solana_transaction_context::{
        DropOnBailOut,
        transaction::{ComputeMeter, TransactionContext},
    },
};

/// The features of mainnet on 21 December 2026, in slot 484198638: those of the bank that
/// `research/block-race` replays. Every field is written out, so that a new one does not compile
/// before somebody looks up its state.
pub fn features() -> SVMFeatureSet {
    SVMFeatureSet {
        // The virtual machine: SIMD-0219 turns off the stack frame gaps and the aligned mapping.
        virtual_address_space_adjustments: true,
        account_data_direct_mapping: true,
        disable_sbpf_v0_execution: false,
        reenable_sbpf_v0_execution: false,
        disable_sbpf_v0_v1_v2_deployment: true,
        deplete_cu_meter_on_vm_failure: true,
        raise_cpi_nesting_limit_to_8: false,
        direct_account_pointers_in_program_input: true,
        pass_input_metadata_in_vm_r3_r5: false,
        early_instruction_trace_overflow_detection: false,
        // The syscalls that the loader registers.
        blake3_syscall_enabled: false,
        disable_fees_sysvar: true,
        enable_alt_bn128_compression_syscall: true,
        enable_alt_bn128_syscall: true,
        enable_big_mod_exp_syscall: false,
        enable_get_epoch_stake_syscall: true,
        enable_poseidon_syscall: true,
        enable_sha512_syscall: true,
        get_sysvar_syscall_enabled: true,
        last_restart_slot_sysvar: true,
        remaining_compute_units_syscall_enabled: false,
        secp256r1_syscall_enabled: false,
        invoke_signed_v2: false,
        // Inside of syscalls that the specification does not model.
        simplify_alt_bn128_syscall_error_codes: true,
        fix_alt_bn128_multiplication_input_length: true,
        fix_alt_bn128_pairing_length_check: true,
        alt_bn128_little_endian: true,
        enable_alt_bn128_g2_syscalls: true,
        poseidon_enforce_padding: true,
        increase_cpi_account_info_limit: true,
        // Around the virtual machine: loaders, builtin programs, fees.
        move_precompile_verification_to_svm: true,
        enable_bpf_loader_set_authority_checked_ix: true,
        remove_bpf_loader_incorrect_program_id: true,
        move_stake_and_move_lamports_ixs: true,
        deprecate_legacy_vote_ixs: false,
        formalize_loaded_transaction_data_size: true,
        disable_zk_elgamal_proof_program: true,
        reenable_zk_elgamal_proof_program: true,
        create_account_allow_prefund: true,
        bls_pubkey_management_in_vote_account: true,
        custom_commission_collector: true,
        block_revenue_sharing: false,
        vote_account_initialize_v2: false,
        relax_post_exec_min_balance_check: true,
        relax_fee_payer_constraint: false,
        loader_v3_set_program_data_to_elf_length: true,
        unbound_loader_v3_instruction_data: false,
        loader_v3_allow_prefunded_programdata: false,
        loader_v3_remove_extend_program: false,
        loaderv3_programdata_size_floor: true,
    }
}

/// The settings that only this version of `solana-sbpf` has.
pub fn check(config: &Config) {
    assert!(!config.reject_unregistered_static_syscalls);
    assert_eq!(config.aligned_region_size as u64, ebpf::MM_REGION_SIZE);
}

/// A transaction with these accounts and one instruction, which may use `units`.
pub fn transaction(
    accounts: Vec<(Pubkey, AccountSharedData)>,
    budget: &SVMTransactionExecutionBudget,
    units: u64,
) -> TransactionContext<'static> {
    TransactionContext::new_with_feature_flags(
        accounts,
        Rent::default(),
        budget.max_instruction_stack_depth,
        budget.max_instruction_trace_length,
        1,
        ComputeMeter::new(units),
        DropOnBailOut::Disabled,
    )
}

/// Enters the next instruction.
pub fn push(
    context: &mut TransactionContext,
    features: &SVMFeatureSet,
) -> Result<(), InstructionError> {
    context.push(features.early_instruction_trace_overflow_detection)
}
