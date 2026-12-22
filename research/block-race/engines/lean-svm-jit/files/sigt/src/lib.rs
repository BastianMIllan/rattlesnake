//! THROWAWAY: cycles spent in signature checks
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
static CYC: AtomicU64 = AtomicU64::new(0);
static N: AtomicU64 = AtomicU64::new(0);
#[inline(always)]
pub fn time<T>(f: impl FnOnce() -> T) -> T {
    let t = unsafe { std::arch::x86_64::_rdtsc() };
    let r = f();
    CYC.fetch_add(unsafe { std::arch::x86_64::_rdtsc() } - t, Relaxed);
    N.fetch_add(1, Relaxed);
    r
}
/// between the two passes of the harness (RS_TWICE)
pub fn again() { CYC.store(0, Relaxed); N.store(0, Relaxed); }
pub fn report() -> String { format!("{{\"cycles\":{},\"calls\":{}}}", CYC.load(Relaxed), N.load(Relaxed)) }
