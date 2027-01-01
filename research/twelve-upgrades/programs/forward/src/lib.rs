// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Hands all accounts behind the first one to the first one, with the call that exists today, through Pinocchio. The two lists that this call needs don't fit on the stack
//! with 64 accounts, so they lie on the heap (its start, without an allocator: that costs nothing)
#![no_std]
pinocchio::no_allocator!();
use pinocchio::{cpi::{invoke_unchecked, CpiAccount}, instruction::{InstructionAccount, InstructionView}, AccountView, Address, ProgramResult};
pinocchio::program_entrypoint!(run, 65);
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
#[inline(always)]
fn run(_: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let (callee, rest) = accounts.split_first().unwrap();
    let n = rest.len().min(64);
    let (metas, infos) = (0x3_0000_0000u64 as *mut InstructionAccount, 0x3_0000_1000u64 as *mut CpiAccount);
    unsafe {
        for i in 0..n { let a = rest.get_unchecked(i); metas.add(i).write(InstructionAccount::from(a)); infos.add(i).write(CpiAccount::from(a)); }
        invoke_unchecked(&InstructionView { program_id: callee.address(), accounts: core::slice::from_raw_parts(metas, n), data }, core::slice::from_raw_parts(infos, n));
    }
    Ok(())
}
