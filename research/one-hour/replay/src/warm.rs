// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! --warm: every program that exists at the start is loaded, verified and compiled before the clock starts. Only for a control: how much time does
//! everything else take? Nothing but the program cache is filled, and by the same call for every contestant.

use {
    solana_pubkey::Pubkey,
    solana_runtime::{bank::Bank, installed_scheduler_pool::BankWithScheduler},
};

pub fn load(bank: &BankWithScheduler, programs: &[Pubkey]) {
    let bank: &Bank = bank;
    let processor = bank.get_transaction_processor();
    let environment = processor.program_runtime_environment_for_epoch(bank.epoch());
    let mut count = 0;
    for key in programs {
        let Some(entry) = bank.load_program(key, bank.epoch()) else { continue };
        processor.global_program_cache.write().unwrap().assign_program(&environment, *key, bank.parent_slot(), entry);
        count += 1;
    }
    eprintln!("{count} programs are ready before the clock starts");
}
