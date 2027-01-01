// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Logs how many accounts it got
#![no_std]
pinocchio::no_allocator!();
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *const u64) -> u64 { pinocchio::syscalls::sol_log_64_(*input, 0, 0, 0, 0); 0 }
