// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! A program that calls programs. Its data is a list of levels, four bytes each: how often it calls, which of its accounts it calls, what it does before and after (flags), how much it computes.
//! The program it calls gets the same accounts and the rest of the list.
//! Flags: 1 looks whether heap and stack start empty, and writes into them; 2 writes the first byte of the first account; 4 stops with an error after its calls; 8 stops with an error if a call
//! fails to come back; 16 hands out return data: the smallest level that got it wrong; 32 writes far down the heap
#![no_std]
pinocchio::no_allocator!();
use pinocchio::{cpi::{invoke_unchecked, set_return_data, CpiAccount}, error::ProgramError, instruction::{InstructionAccount, InstructionView}, AccountView, Address, ProgramResult};
pinocchio::program_entrypoint!(run, 100);
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
const HEAP: u64 = 0x3_0000_0000;
#[inline(always)]
fn run(_: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    if data.len() < 4 { return Ok(()); }
    let (times, which, flags, work) = (data[0], data[1] as usize, data[2], data[3]);
    unsafe {
        if flags & 1 != 0 {
            for at in [24000u64, 30000, 32760] { let p = (HEAP + at) as *mut u64; if p.read_volatile() != 0 { return Err(ProgramError::Custom(900)); } p.write_volatile(0x1111_1111_1111_1111 * (1 + data.len() as u64)); }
            let mut s = core::mem::MaybeUninit::<[u64; 64]>::uninit(); let p = s.as_mut_ptr() as *mut u64; for i in 0..64 { p.add(i).write_volatile(data.len() as u64 + i as u64); }
        }
        if flags & 32 != 0 { ((HEAP + 20000) as *mut u64).write_volatile(7); }
        if flags & 2 != 0 && !accounts.is_empty() && accounts[0].data_len() > 0 { let p = accounts[0].data_mut_ptr(); p.write_volatile(p.read_volatile().wrapping_add(1)); }
        let mut x = work as u64; for i in 0..work as u64 * 8 { core::ptr::write_volatile(&mut x, x.wrapping_mul(31) ^ i); }
        if which < accounts.len() {
            let n = accounts.len().min(64); let (metas, infos) = (HEAP as *mut InstructionAccount, (HEAP + 0x1000) as *mut CpiAccount);
            for i in 0..n { let a = accounts.get_unchecked(i); metas.add(i).write(InstructionAccount::from(a)); infos.add(i).write(CpiAccount::from(a)); }
            for _ in 0..times { invoke_unchecked(&InstructionView { program_id: accounts[which].address(), accounts: core::slice::from_raw_parts(metas, n), data: &data[4..] }, core::slice::from_raw_parts(infos, n)); }
        }
        if flags & 1 != 0 && ((HEAP + 30000) as *const u64).read_volatile() != 0x1111_1111_1111_1111 * (1 + data.len() as u64) { return Err(ProgramError::Custom(901)); }
    }
    if flags & 16 != 0 { set_return_data(&data[..data.len().min(40)]); }
    if flags & 4 != 0 { return Err(ProgramError::Custom(77)); }
    Ok(())
}
