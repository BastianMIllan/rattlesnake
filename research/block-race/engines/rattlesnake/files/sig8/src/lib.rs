//! sig8: Ed25519 signature checks of many transactions at once, one INDEPENDENT signature per vector
//! lane (8 lanes in zmm, 4 in ymm), each lane giving exactly the verdict of the stock
//! `solana_signature::Signature::verify` (solana-signature 3.6.0 -> solana-ed25519 0.2.4 verify_dalek):
//!   accept <=> A decompresses, A not of small order, S < L, R not of small order, R decompresses,
//!              compress([S]B - [k]A) == R bytes,   k = SHA-512(R || A || M) mod L.
//! Here R is never decompressed: see `eng` and note.md for why comparing the compressed R' with the
//! 32 bytes and testing R' for small order is the same predicate.
//! Run-time switch RSX_SIG8 (decimal bit mask; unset or 0 = stock everywhere):
//!   1 = check the signatures of each entry at once,  2 = of each slot at once (harness),
//!   4 = pretend the CPU lacks the features (forces the stock path; for the fallback test),
//!   8 = a lone signature (group of one, or the last one of a group) goes over four lanes with
//!       half-size scalars (`eng::verify_h4`) instead of one lane of a 4-lane vector.
pub mod eng;
pub mod fe;
pub mod pt;
pub mod scalar;
pub mod simd;

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;

pub struct Item<'a> {
    pub sig: &'a [u8; 64],
    pub key: &'a [u8; 32],
    pub msg: &'a [u8],
}

/// RSX_SIG8 as read once
pub fn mode() -> u32 {
    static M: OnceLock<u32> = OnceLock::new();
    *M.get_or_init(|| std::env::var("RSX_SIG8").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

/// CPU has everything the vector code uses (and the switch does not forbid it)
pub fn available() -> bool {
    static A: OnceLock<bool> = OnceLock::new();
    *A.get_or_init(|| {
        mode() & 4 == 0
            && std::is_x86_feature_detected!("avx512f")
            && std::is_x86_feature_detected!("avx512vl")
            && std::is_x86_feature_detected!("avx512dq")
            && std::is_x86_feature_detected!("avx512bw")
            && std::is_x86_feature_detected!("avx512ifma")
    })
}

/// Build the shared tables now (outside any timed region). Requires `available()`.
pub fn init() {
    if available() {
        eng::btab();
        eng::b128();
    }
}

static SPLIT: AtomicU64 = AtomicU64::new(2);
/// whether lone signatures take the split path (initially from RSX_SIG8 bit 8)
pub fn split() -> bool {
    match SPLIT.load(Relaxed) {
        2 => {
            let on = mode() & 8 != 0;
            SPLIT.store(on as u64, Relaxed);
            on
        }
        v => v == 1,
    }
}
pub fn set_split(on: bool) {
    SPLIT.store(on as u64, Relaxed);
}

/// lane accounting: one-lane vectors of 8 and of 4 lanes, lanes carrying a signature in them,
/// split checks (one signature over the 4 lanes of a ymm) and split attempts that fell back
pub static VEC8: AtomicU64 = AtomicU64::new(0);
pub static VEC4: AtomicU64 = AtomicU64::new(0);
pub static USED: AtomicU64 = AtomicU64::new(0);
pub static CALLS: AtomicU64 = AtomicU64::new(0);
pub static SPLITS: AtomicU64 = AtomicU64::new(0);
pub static SPLIT_FALLBACK: AtomicU64 = AtomicU64::new(0);

pub fn report() -> String {
    let (v8, v4, u) = (VEC8.load(Relaxed), VEC4.load(Relaxed), USED.load(Relaxed));
    let lanes = 8 * v8 + 4 * v4;
    format!(
        "{{\"calls\":{},\"vec8\":{},\"vec4\":{},\"lanes\":{},\"used\":{},\"wasted\":{},\"wasted_share\":{:.4},\"splits\":{},\"split_fallback\":{}}}",
        CALLS.load(Relaxed),
        v8,
        v4,
        lanes,
        u,
        lanes - u,
        if lanes > 0 { (lanes - u) as f64 / lanes as f64 } else { 0.0 },
        SPLITS.load(Relaxed),
        SPLIT_FALLBACK.load(Relaxed)
    )
}

unsafe fn run<S: simd::Simd>(items: &[Item], out: &mut [bool]) {
    let mut p = [std::mem::MaybeUninit::<scalar::Prep>::uninit(); 8];
    for (l, it) in items.iter().enumerate() {
        p[l].write(scalar::prep(it.sig, it.key, it.msg));
    }
    // free lanes repeat lane 0 (their verdicts are dropped)
    for l in items.len()..S::LANES {
        p[l].write(p[0].assume_init());
    }
    let p: &[scalar::Prep] = std::slice::from_raw_parts(p.as_ptr() as *const scalar::Prep, S::LANES);
    let m = eng::verify_vec::<S>(p);
    for (l, o) in out.iter_mut().enumerate() {
        *o = (m >> l) & 1 == 1;
    }
}

/// Check every item; out[i] = stock verdict of items[i]. Requires `available()` (asserted).
/// Groups of 8; a group of 4 or fewer goes into a 4-lane vector.
pub fn verify_batch(items: &[Item], out: &mut [bool]) {
    verify_batch_with(items, out, split())
}

/// as verify_batch, with the split path for lone signatures chosen by the caller
pub fn verify_batch_with(items: &[Item], out: &mut [bool], split: bool) {
    assert!(available() && items.len() == out.len());
    CALLS.fetch_add(1, Relaxed);
    let mut i = 0;
    while i < items.len() {
        let n = (items.len() - i).min(8);
        if n == 1 && split {
            let it = &items[i];
            if let Some(p4) = scalar::prep4(it.sig, it.key, it.msg) {
                out[i] = unsafe { eng::verify_h4::<simd::Y>(&[p4]) } & 1 == 1;
                SPLITS.fetch_add(1, Relaxed);
                i += 1;
                continue;
            }
            SPLIT_FALLBACK.fetch_add(1, Relaxed);
        }
        unsafe {
            if n > 4 {
                run::<simd::Z>(&items[i..i + n], &mut out[i..i + n]);
                VEC8.fetch_add(1, Relaxed);
            } else {
                run::<simd::Y>(&items[i..i + n], &mut out[i..i + n]);
                VEC4.fetch_add(1, Relaxed);
            }
        }
        USED.fetch_add(n as u64, Relaxed);
        i += n;
    }
}

thread_local! {
    static NEXT: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Hand the verdict of the next signature check on this thread to solana-perf (harness side).
pub fn set_next(v: Option<bool>) {
    NEXT.with(|c| c.set(v));
}

/// Take the handed-over verdict, if any (solana-perf side).
pub fn take_next() -> Option<bool> {
    NEXT.with(|c| c.take())
}
