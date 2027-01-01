// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The new call when the program knows its accounts beforehand: the list is made at compile time, as the text of SIMD-0670 suggests, and the accounts aren't even read
#![no_std]
pinocchio::no_allocator!();
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
#[repr(C)]
struct CpiInstruction { program_id: *const u8, accounts: *const u32, accounts_len: u64, data: *const u8, data_len: u64 }
#[inline(always)]
unsafe fn sol_invoke_signed_v2(ix: *const CpiInstruction, seeds: *const u8, n: u64) -> u64 { let f: extern "C" fn(*const CpiInstruction, *const u8, u64) -> u64 = core::mem::transmute(HASH as usize); f(ix, seeds, n) }
const HASH: u32 = 0xa2437f44;
/// account 1, 2, 3, ...; every second one writable, none signs
static LIST: [u32; 64] = { let mut l = [0u32; 64]; let mut i = 0; while i < 64 { l[i] = (i as u32 + 1) | ((i as u32 % 2) << 16); i += 1; } l };
#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *const u8) -> u64 {
    let n = *(input as *const u64) - 1; // the first account is the program to call; its address starts at byte 16
    sol_invoke_signed_v2(&CpiInstruction { program_id: input.add(16), accounts: LIST.as_ptr(), accounts_len: n, data: input, data_len: 0 }, 8 as *const u8, 0)
}
