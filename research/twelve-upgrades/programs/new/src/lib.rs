// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The same with `sol_invoke_signed_v2` of SIMD-0670: four bytes for each account
#![no_std]
pinocchio::no_allocator!();
use {core::mem::MaybeUninit, pinocchio::{AccountView, Address, ProgramResult}};
pinocchio::program_entrypoint!(run, 65);
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
#[repr(C)]
struct CpiInstruction { program_id: *const Address, accounts: *const u32, accounts_len: u64, data: *const u8, data_len: u64 }
#[inline(always)]
unsafe fn sol_invoke_signed_v2(ix: *const CpiInstruction, seeds: *const u8, n: u64) -> u64 { let f: extern "C" fn(*const CpiInstruction, *const u8, u64) -> u64 = core::mem::transmute(HASH as usize); f(ix, seeds, n) }
const HASH: u32 = 0xa2437f44;
#[inline(always)]
fn run(_: &Address, accounts: &mut [AccountView], data: &[u8]) -> ProgramResult {
    let (callee, rest) = accounts.split_first().unwrap();
    let mut list = [const { MaybeUninit::<u32>::uninit() }; 64];
    let n = rest.len().min(64);
    for i in 0..n { unsafe { let a = &*rest.get_unchecked(i).account_ptr(); list.get_unchecked_mut(i).write((i as u32 + 1) | (a.is_writable as u32) << 16 | (a.is_signer as u32) << 24); } }
    unsafe { sol_invoke_signed_v2(&CpiInstruction { program_id: callee.address(), accounts: list.as_ptr() as *const u32, accounts_len: n as u64, data: data.as_ptr(), data_len: data.len() as u64 }, 8 as *const u8, 0); }
    Ok(())
}
