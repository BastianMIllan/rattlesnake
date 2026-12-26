// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The Solana VM that we proved in Rattle, as a Solana program.
//!
//! Its input is a job: another Solana program, as the loader leaves it, with its registers and its memory. It runs the job
//! with `vm::run_table`, writes the job's memory back to where it came from, and logs what the job's program logged. Its last
//! line is five numbers: 0x5afe, the compute units that it counted for the job, the job's result, the fault that stopped it
//! (0: none, it ended), and the slot where it stopped times 256 plus the calls that were open. A fault that has an address
//! and a length gets a line before that: 0xfa17, address, length.
//!
//! The job is the data of the instruction if that has no accounts, else the data of its first account. All numbers have 8
//! bytes, little-endian, and bytes are filled up to a multiple of 8:
//!
//!     version 3 or not | address of the code | compute units | first instruction | r1 | r2 | r10
//!     how many functions | key and first instruction of each, by key
//!     how many system calls | key of each
//!     length of the code | the code
//!     how many regions | for each: address, writable or not, length, length of the bytes given, those bytes (the rest is 0)

use std::alloc::{GlobalAlloc, Layout};
use vm::{Entry, Fault, Func, Outcome, Region, Table};

/// Memory is only ever handed out. The first 8 bytes of the heap say where the free part begins. Past the end of the heap a
/// store is an access violation, which ends the program.
struct Heap;
const HEAP: u64 = 0x3_0000_0000;

unsafe impl GlobalAlloc for Heap {
    #[inline]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let free = HEAP as *mut u64;
        let from = if *free == 0 { HEAP + 8 } else { *free };
        let at = (from + l.align() as u64 - 1) & !(l.align() as u64 - 1);
        *free = at + l.size() as u64;
        at as *mut u8
    }
    /// Solana starts a program with a heap of zeros.
    #[inline]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        self.alloc(l)
    }
    #[inline]
    unsafe fn dealloc(&self, _: *mut u8, _: Layout) {}
}

#[global_allocator]
static ALLOCATOR: Heap = Heap;

#[cfg(not(target_feature = "static-syscalls"))]
extern "C" {
    fn sol_log_64_(a: u64, b: u64, c: u64, d: u64, e: u64);
    fn sol_log_(text: *const u8, len: u64);
    fn sol_log_pubkey(key: *const u8);
}

/// In version 3 a system call is a call of its number, which is the hash of its name.
#[cfg(target_feature = "static-syscalls")]
mod numbered {
    pub unsafe fn sol_log_64_(a: u64, b: u64, c: u64, d: u64, e: u64) {
        core::mem::transmute::<usize, extern "C" fn(u64, u64, u64, u64, u64)>(0x5c2a_3178)(a, b, c, d, e)
    }
    pub unsafe fn sol_log_(text: *const u8, len: u64) {
        core::mem::transmute::<usize, extern "C" fn(*const u8, u64)>(0x2075_59bd)(text, len)
    }
    pub unsafe fn sol_log_pubkey(key: *const u8) {
        core::mem::transmute::<usize, extern "C" fn(*const u8)>(0x7ef0_88ca)(key)
    }
}
#[cfg(target_feature = "static-syscalls")]
use numbered::*;

/// A fault's number, address and length.
fn number(fault: Fault) -> (u64, u64, u64) {
    let store = |yes: bool| yes as u64;
    match fault {
        Fault::ExceededMaxInstructions => (1, 0, 0),
        Fault::ExecutionOverrun => (2, 0, 0),
        Fault::DivideByZero => (3, 0, 0),
        Fault::InvalidInstruction => (4, 0, 0),
        Fault::UnsupportedInstruction => (5, 0, 0),
        Fault::CallDepthExceeded => (6, 0, 0),
        Fault::CallOutsideTextSegment => (7, 0, 0),
        Fault::Aborted => (8, 0, 0),
        Fault::Panicked => (9, 0, 0),
        Fault::InvalidString => (10, 0, 0),
        Fault::CopyOverlapping => (11, 0, 0),
        Fault::TooManySlices => (12, 0, 0),
        Fault::BudgetExceeded => (13, 0, 0),
        Fault::UnalignedPointer => (14, 0, 0),
        Fault::InvalidLength => (15, 0, 0),
        Fault::AccessViolation(yes, at, len) => (16 + store(yes), at, len),
        Fault::SyscallAccessViolation(yes, at, len) => (18 + store(yes), at, len),
        Fault::NotModeled(call) => (20, call, 0),
    }
}

struct Job(*const u64);

impl Job {
    unsafe fn word(&mut self) -> u64 {
        let x = *self.0;
        self.0 = self.0.add(1);
        x
    }
    unsafe fn bytes(&mut self, n: usize) -> &'static [u8] {
        let all = core::slice::from_raw_parts(self.0 as *const u8, n);
        self.0 = self.0.add(n.div_ceil(8));
        all
    }
}

/// # Safety
/// `input` is what Solana hands to a program.
#[no_mangle]
pub unsafe extern "C" fn entrypoint(input: *const u8) -> u64 {
    // no account: their number and the length of the data come before the data. Else the number, and the account's flags,
    // key, owner, lamports and length
    let mut job = Job(input.add(if *(input as *const u64) == 0 { 16 } else { 96 }) as *const u64);
    let (v3, text, budget, entry) = (job.word() != 0, job.word(), job.word(), job.word());
    let mut regs = [0u64; 11];
    regs[1] = job.word();
    regs[2] = job.word();
    regs[10] = job.word();
    let n = job.word() as usize;
    let mut funcs = Vec::with_capacity(n);
    for _ in 0..n {
        let key = job.word();
        funcs.push(Func { key, pc: job.word() });
    }
    let n = job.word() as usize;
    let calls = core::slice::from_raw_parts(job.0, n);
    job.0 = job.0.add(n);
    let n = job.word() as usize;
    let code = job.bytes(n);
    let n = job.word() as usize;
    let (mut mem, mut from) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for _ in 0..n {
        let (start, writable, len, given) = (job.word(), job.word() != 0, job.word() as usize, job.word() as usize);
        let mut bytes = vec![0u8; len];
        let first = job.bytes(given);
        bytes[..given].copy_from_slice(first);
        from.push((first.as_ptr() as *mut u8, if writable { given } else { 0 }));
        mem.push(Region { start, bytes, writable });
    }
    let (result, fault, state) = match vm::run_table(v3, code, text, &Table::new(funcs), calls, budget, entry, regs, mem) {
        Outcome::Exited(r0, s) => (r0, (0, 0, 0), s),
        Outcome::Faulted(why, s) => (u64::MAX, number(why), s),
        Outcome::Running(s) => (u64::MAX, (21, 0, 0), s),
    };
    for (region, (at, given)) in state.mem.iter().zip(&from) {
        core::ptr::copy_nonoverlapping(region.bytes.as_ptr(), *at, *given);
    }
    for line in &state.log {
        match line {
            Entry::LogText(text) => sol_log_(text.as_ptr(), text.len() as u64),
            Entry::LogWords(a, b, c, d, e) => sol_log_64_(*a, *b, *c, *d, *e),
            Entry::LogKey(key) => sol_log_pubkey(key.as_ptr()),
            // Solana has no call that logs these two for somebody else
            Entry::LogUnits(left) => sol_log_64_(0xc057, *left, 0, 0, 0),
            Entry::LogSlices(asked) => sol_log_64_(0x511c, *asked, 0, 0, 0),
        }
    }
    if fault.0 >= 16 {
        sol_log_64_(0xfa17, fault.1, fault.2, 0, 0);
    }
    sol_log_64_(0x5afe, state.used, result, fault.0, state.pc * 256 + state.frames.len() as u64);
    result
}
