//! THROWAWAY prototype support (unproved) for the "sysc" study: host helpers that a program calls while it runs.
//! Environment variable RSX_SYSC (decimal bit mask); unset or 0 = base behaviour.
#![allow(static_mut_refs, missing_docs, clippy::all)]
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// rows of the native code: after a replaced region only its row and its index pages are rewritten (needs AVX2)
pub const ROWSINC: u32 = 1;
/// a region replaced by an identical one is not a change; the lookup cache survives a replacement
pub const SAMEREG: u32 = 2;
/// first write to an account, and other single loads and stores the native code hands over, without an interpreter
pub const FIRSTW: u32 = 4;
/// memo of whole program address derivations (solana-syscalls)
pub const PDAMEMO: u32 = 8;
/// secp256k1 recovery with k256 (solana-syscalls)
pub const SECP: u32 = 16;
/// check every row rebuild against the base build, and every memo hit against the stock derivation (slow)
pub const VERIFY: u32 = 1 << 20;
/// negative controls: each breaks one change on purpose
pub const BRK_FIRSTW: u32 = 1 << 24;
pub const BRK_ROWS: u32 = 1 << 25;
pub const BRK_PDA: u32 = 1 << 26;
pub const BRK_SAME: u32 = 1 << 27;
/// measurement aid (harness artefact, class c): glibc malloc keeps freed memory
pub const MALLOPT: u32 = 1 << 28;
/// statistics (slow)
pub const COUNT: u32 = 1 << 21;
/// page faults in the statistics (slower)
pub const FAULTS: u32 = 1 << 22;
const UNSET: u32 = 1 << 31;

static OPT: AtomicU32 = AtomicU32::new(UNSET);
#[cold]
#[inline(never)]
fn init() -> u32 {
    let v = std::env::var("RSX_SYSC").ok().map_or(0, |s| s.parse::<u32>().expect("RSX_SYSC")) & !UNSET;
    if v & ROWSINC != 0 { assert!(std::is_x86_feature_detected!("avx2"), "RSX_SYSC bit 1 needs AVX2"); }
    if v & MALLOPT != 0 {
        // measurement aid, not a change: glibc keeps freed memory instead of returning it (as jemalloc's retained extents do),
        // so that large account copies do not fault in fresh pages in one run and not in the next
        unsafe {
            libc::mallopt(libc::M_MMAP_THRESHOLD, 32 << 20);
            libc::mallopt(libc::M_TRIM_THRESHOLD, i32::MAX);
        }
    }
    OPT.store(v, Relaxed);
    v
}
#[inline(always)]
pub fn opts() -> u32 {
    let v = OPT.load(Relaxed);
    if v & UNSET != 0 { init() } else { v }
}
#[inline(always)]
pub fn on(bit: u32) -> bool { opts() & bit != 0 }

/// counters: 0..32 handler calls by log2 of the region length after it, 32..64 their cycles, 64..96 their page faults,
/// 112.. replaced regions (all, identical, same length, other length, empty on one side), 120.. kinds of handed-over accesses
pub static mut N: [u64; 160] = [0; 160];
#[inline(always)]
pub fn count(i: usize, n: u64) { if on(COUNT) { unsafe { N[i] += n; } } }
#[inline(always)]
pub fn tsc() -> u64 { if on(COUNT) { unsafe { std::arch::x86_64::_rdtsc() } } else { 0 } }
static mut FLT: u64 = 0;
fn faults() -> u64 {
    unsafe { let mut u: libc::rusage = std::mem::zeroed(); libc::getrusage(1, &mut u); u.ru_minflt as u64 }
}
/// after a call of the access violation handler that started at t0
#[inline(always)]
pub fn handled(region: &crate::memory_region::MemoryRegion, t0: u64) {
    if !on(COUNT) { return; }
    let t = tsc().wrapping_sub(t0);
    let k = (64 - (region.len() as u64).leading_zeros() as usize).min(31);
    count(k, 1);
    count(32 + k, t);
    if on(FAULTS) { unsafe { let f = faults(); count(64 + k, f.wrapping_sub(FLT)); FLT = faults(); } }
}
/// a region is replaced
#[inline(always)]
pub fn replaced(old: &crate::memory_region::MemoryRegion, new: &crate::memory_region::MemoryRegion) {
    if !on(COUNT) { return; }
    count(112, 1);
    count(if old == new { 113 } else if old.len() == new.len() { 114 } else if old.is_empty() || new.is_empty() { 116 } else { 115 }, 1);
}
pub fn report() -> String { format!("{{\"opts\":{},\"n\":{:?}}}", opts(), unsafe { &N[..] }) }
