//! THROWAWAY prototype support (unproved) for the "cross" study: entering and leaving a program.
//! Everything is off unless RSX_CROSS (a decimal bit mask) is set, then the stock code runs.
#![allow(static_mut_refs, missing_docs, clippy::all)]

/// log lines around a call in one buffer, base58 text of a program id remembered
pub const LOG: u32 = 1;
/// remember where the instructions sysvar is instead of searching the account keys at each push
pub const SYSVAR: u32 = 2;
/// leave the caller's memory region alone after a CPI when it would be replaced by an equal one
pub const REGION: u32 = 4;
/// lean way into and out of a program, one reused frame per depth
pub const ENTER: u32 = 8;
/// lean system call for the usual shape of a CPI
pub const CPI: u32 = 32;
/// clear the pooled stack and heap when they are used next instead of when they are given back
pub const CLEAR: u32 = 64;
/// start addresses of the reused buffers differ inside a page
pub const COLOR: u32 = 128;
/// read before clearing, lines that are zero already are not written
pub const SCRUB: u32 = 256;
/// the same, only for the heap
pub const SCRUB_HEAP: u32 = 512;
/// the deduplication maps of all instructions of a transaction stand in one array
pub const FLAT: u32 = 1024;
/// fetch the data headers of all accounts of a call ahead
pub const AHEAD: u32 = 2048;
/// clear only the written start and end of the heap
pub const HEAPW: u32 = 4096;
/// clear with 64 byte stores instead of memset
pub const WIDE: u32 = 8192;
/// compare the lean CPI plan with the stock steps at every call (slow)
pub const CHECK: u32 = 1 << 20;
/// counters
pub const COUNT: u32 = 1 << 21;

pub static mut BITS: u32 = 0;
/// negative controls: break one thing on purpose, the checks have to notice
pub static mut BREAK: u64 = 0;
/// address of the loader's entry point as it stands in the builtin programs, 0 = unknown
pub static mut LOADER: usize = 0;
pub static mut C: [u64; 64] = [0; 64];

#[inline(always)]
pub fn on(bit: u32) -> bool {
    unsafe { BITS & bit != 0 }
}
/// is this negative control active
#[inline(always)]
pub fn broken(n: u64) -> bool {
    unsafe { BREAK == n }
}
#[inline(always)]
pub fn count(i: usize) {
    unsafe {
        if BITS & COUNT != 0 {
            C[i] += 1;
        }
    }
}
/// a first write copied an account of `n` bytes: 20.. calls and 30.. bytes for up to 256, 1 K, 4 K, 16 K, 64 K, 256 K, 1 M and more
#[cold]
pub fn copied(n: usize) {
    let k = [256, 1024, 4096, 16384, 65536, 262144, 1 << 20].iter().position(|x| n <= *x).unwrap_or(7);
    unsafe {
        C[20 + k] += 1;
        C[30 + k] += n as u64;
    }
}
fn num(name: &str) -> u64 {
    std::env::var(name).ok().map(|s| s.parse().expect("number")).unwrap_or(0)
}
pub fn init(loader: usize) {
    unsafe {
        BITS = num("RSX_CROSS") as u32;
        BREAK = num("RSX_CROSS_BREAK");
        LOADER = loader;
    }
}
pub fn report() -> String {
    unsafe { format!("{{\"cross\":{},\"break\":{},\"count\":{:?}}}", BITS, BREAK, C) }
}
