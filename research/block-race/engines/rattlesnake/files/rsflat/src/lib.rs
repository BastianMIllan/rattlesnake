//! prototype "flat": run-time switch, phase timers, counters and the store generation that the
//! patched crates share. RSX_FLAT (decimal bit mask) selects the parts; unset or 0 = stock paths.
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::{Relaxed, SeqCst}};

/// one slot table per bank: account loads, program filter and cache, per-batch objects
pub const TABLE: u32 = 1;
/// transaction context filled from the table, compact checks after execution (needs TABLE)
pub const CONTEXT: u32 = 2;
/// commit straight from the context (needs CONTEXT)
pub const COMMIT: u32 = 4;
/// the table of a frozen bank goes to its first child (needs TABLE)
pub const INHERIT: u32 = 8;
/// quick test for duplicate account keys, faster hasher for the set of reserved keys
pub const KEYS: u32 = 16;
/// status cache: one visit per transaction, faster hasher for the key slices
pub const STATUS: u32 = 32;
/// phase timers and counters
pub const TIMERS: u32 = 1 << 20;
/// compare every table record with the bank before it is used (slow, for tests)
pub const SHADOW: u32 = 1 << 21;
/// negative control: leave out one table update on purpose
pub const BREAK: u32 = 1 << 22;

static OPT: AtomicU32 = AtomicU32::new(u32::MAX);
#[inline(always)]
pub fn bits() -> u32 {
    let v = OPT.load(Relaxed);
    if v == u32::MAX { init() } else { v }
}
#[inline(always)]
pub fn on(bit: u32) -> bool {
    bits() & bit != 0
}
#[cold]
fn init() -> u32 {
    let v: u32 = std::env::var("RSX_FLAT").ok().map_or(0, |s| s.parse().expect("RSX_FLAT"));
    assert!(v != u32::MAX);
    OPT.store(v, Relaxed);
    v
}
/// tests only: change the switches inside one process
pub fn set(v: u32) {
    OPT.store(v, SeqCst);
}

// ---- phase timers
pub const NLAP: usize = 96;
pub static TC: [AtomicU64; NLAP] = [const { AtomicU64::new(0) }; NLAP];
pub static TK: [AtomicU64; NLAP] = [const { AtomicU64::new(0) }; NLAP];
#[inline(always)]
fn tsc() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}
#[inline(always)]
pub fn tnow() -> u64 {
    if on(TIMERS) { tsc() } else { 0 }
}
#[inline(always)]
pub fn lap(i: usize, t: &mut u64) {
    if on(TIMERS) {
        let n = tsc();
        TC[i].store(TC[i].load(Relaxed).wrapping_add(n.wrapping_sub(*t)), Relaxed);
        TK[i].store(TK[i].load(Relaxed) + 1, Relaxed);
        *t = tsc();
    }
}
#[inline(always)]
pub fn lap_if(yes: bool, i: usize, t: &mut u64) {
    if yes {
        lap(i, t)
    }
}
// ---- counters, always on where the event is rare, otherwise only with TIMERS
pub const NCNT: usize = 48;
pub static CNT: [AtomicU64; NCNT] = [const { AtomicU64::new(0) }; NCNT];
#[inline(always)]
pub fn count(i: usize, n: u64) {
    if on(TIMERS) {
        CNT[i].store(CNT[i].load(Relaxed) + n, Relaxed);
    }
}
#[cold]
#[inline(never)]
pub fn event(i: usize) {
    CNT[i].fetch_add(1, Relaxed);
}
pub fn report() -> String {
    let v = |a: &[AtomicU64]| a.iter().map(|c| c.load(Relaxed)).collect::<Vec<_>>();
    format!("{{\"bits\":{},\"cyc\":{:?},\"n\":{:?},\"cnt\":{:?}}}", bits(), v(&TC), v(&TK), v(&CNT))
}

// ---- store generation: moves at the start and at the end of every write of accounts for a bank.
// Low 16 bits: writes that are running now, above: finished writes. One counter per bank number modulo
// 256; two banks on one counter only cause extra refills.
pub const DONE: u64 = 1 << 16;
pub static GEN: [AtomicU64; 256] = [const { AtomicU64::new(0) }; 256];
#[inline(always)]
pub fn generation(bank_id: u64) -> u64 {
    GEN[(bank_id & 255) as usize].load(SeqCst)
}
pub struct StoreGuard(u64);
impl StoreGuard {
    #[inline(always)]
    pub fn new(bank_id: u64) -> Self {
        GEN[(bank_id & 255) as usize].fetch_add(1, SeqCst);
        StoreGuard(bank_id)
    }
}
impl Drop for StoreGuard {
    #[inline(always)]
    fn drop(&mut self) {
        GEN[(self.0 & 255) as usize].fetch_add(DONE - 1, SeqCst);
    }
}
/// writes that name no bank move every counter
#[cold]
pub fn all_banks() {
    for g in &GEN {
        g.fetch_add(DONE, SeqCst);
    }
}

/// One-sided test, no false "true": equal keys set the same bit, so if every key finds its bit clear
/// then all keys are different. On false the caller has to run the exact test.
#[inline]
pub fn all_different<'a>(keys: impl Iterator<Item = &'a [u8; 32]>) -> bool {
    let mut seen = [0u64; 128];
    for key in keys {
        let w = |i: usize| u64::from_le_bytes(key[i..i + 8].try_into().unwrap());
        let h = (w(0) ^ w(20).rotate_left(32)).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 51;
        let (word, bit) = (h as usize >> 6, 1u64 << (h & 63));
        if seen[word] & bit != 0 {
            return false;
        }
        seen[word] |= bit;
    }
    true
}
#[test]
fn different() {
    let mut x = 1u64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut passed = 0;
    for round in 0..200_000 {
        let n = 1 + next() as usize % 64;
        let mut keys: Vec<[u8; 32]> = (0..n).map(|_| std::array::from_fn(|i| if round % 3 == 0 && i < 24 { 7 } else { next() as u8 })).collect();
        if round % 2 == 0 && n > 1 {
            let (a, b) = (next() as usize % n, next() as usize % n);
            keys[a] = keys[b];
        }
        let exact = (0..n).all(|i| (0..i).all(|j| keys[i] != keys[j]));
        let quick = all_different(keys.iter());
        assert!(!quick || exact);
        passed += usize::from(quick && exact);
    }
    assert!(passed > 50_000, "{passed}");
}
