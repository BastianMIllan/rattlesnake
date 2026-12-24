#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""pending.py AGAVE FOLDER : features of Agave that are off when a test cluster begins and wait for the next change of epoch, all at once.
Writes FOLDER/pending.yaml (their accounts, for solana-genesis --primordial-accounts-file) and prints the options for solana-genesis."""
import re, sys
NAMES = """reduce_slot_time_to_350ms reduce_slot_time_to_300ms reduce_slot_time_to_250ms reduce_slot_time_to_200ms
set_lamports_per_byte_to_6333 set_lamports_per_byte_to_5080 set_lamports_per_byte_to_2575 set_lamports_per_byte_to_1322 set_lamports_per_byte_to_696
virtual_address_space_adjustments account_data_direct_mapping mask_out_rent_epoch_in_vm_serialization provide_instruction_data_offset_in_vm_r2 direct_account_pointers_in_program_input pass_input_metadata_in_vm_r3_r5
raise_block_limits_to_100m raise_account_cu_limit raise_cpi_nesting_limit_to_8 increase_cpi_account_info_limit limit_instruction_accounts static_instruction_limit
create_account_allow_prefund poseidon_enforce_padding fix_alt_bn128_pairing_length_check alt_bn128_little_endian enable_alt_bn128_g2_syscalls enable_bls12_381_syscall enable_sha512_syscall secp256r1_syscall_enabled
remove_simple_vote_from_cost_model relax_post_exec_min_balance_check define_ltds_fee_only_semantics relax_fee_payer_constraint early_instruction_trace_overflow_detection
loader_v3_minimum_extend_program_size loader_v3_set_program_data_to_elf_length unbound_loader_v3_instruction_data loader_v3_allow_prefunded_programdata loader_v3_remove_extend_program loaderv3_programdata_size_floor
single_program_runtime_environment invoke_signed_v2 remove_inactive_stakes double_disinflation_rate remove_runtime_float_ops increase_tx_v1_account_lock_limit enable_tx_v1""".split()
text = open(sys.argv[1] + '/feature-set/src/lib.rs').read()
ids = {}
for name in NAMES:
    m = re.search(r'pub mod %s \{(?:(?!pub mod ).)*?declare_id!\(\s*"(\w+)"' % name, text, re.S)
    if m: ids[name] = m[1]
    else: print('not found:', name, file=sys.stderr)
with open(sys.argv[2] + '/pending.yaml', 'w') as f:
    for name, i in ids.items():
        f.write('"%s":\n  balance: 1000000000\n  owner: "Feature111111111111111111111111111111111111"\n  data: "AAAAAAAAAAAA"\n  executable: false\n' % i)
print(' '.join('--deactivate-feature ' + i for i in ids.values()))
