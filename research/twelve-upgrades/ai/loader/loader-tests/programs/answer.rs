// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! A program that returns the number ANSWER, and is as large as SIZE says. Built by build.sh.
#![no_std]
#![no_main]

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}

const fn number(text: &str) -> usize {
    let (text, mut n, mut i) = (text.as_bytes(), 0, 0);
    while i < text.len() {
        n = 10 * n + (text[i] - 48) as usize;
        i += 1;
    }
    n
}
const SIZE: usize = number(env!("SIZE"));
const ANSWER: u64 = number(env!("ANSWER")) as u64;

#[no_mangle]
pub static BALLAST: [u8; SIZE] = [0xA5; SIZE];

#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
    // reads the ballast, so that the linker keeps it
    let at = *(input as *const u64) as usize % SIZE;
    ANSWER + (core::ptr::read_volatile(&BALLAST[at]) != 0xA5) as u64
}
