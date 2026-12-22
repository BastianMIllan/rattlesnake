//! THROWAWAY prototype support (unproved) for the "vm-setup" study: option bits, statistics.
//! Everything is off unless RS_SETUP is set, then the stock code runs.
#![allow(static_mut_refs, missing_docs, clippy::all)]

/// map only the used part of the stack, clear only that part
pub const LAZY_STACK: u32 = 1;
/// map only the used ends of the heap, clear only those
pub const LAZY_HEAP: u32 = 2;
/// no interpreter call frames for compiled programs
pub const NO_FRAMES: u32 = 4;
/// reuse the vectors of the memory mapping, share the violation handler, compute error ranges on error
pub const POOL: u32 = 8;
/// build each log line once, cached base58 of the program id
pub const LOGS: u32 = 16;
/// time stamp counter instead of clock_gettime
pub const TICKS: u32 = 32;
/// one pass serialization for direct mapping
pub const SERIAL: u32 = 64;
/// no throw-away memory context for the loader call
pub const NO_DUMMY: u32 = 128;

/// lazy heap only where the heap is larger than the default 32 KiB
pub const BIG_HEAP: u32 = 256;
/// start with the sizes that the same program needed before (a hint, results do not depend on it)
pub const HINT: u32 = 512;

pub static mut BITS: u32 = 0;
/// verify after every call that the returned buffers are all zero
pub static mut CHECK: bool = false;
pub static mut COUNT: bool = false;
/// negative controls for the checks: 1 = do not record stores through map, 2 = do not record frame pointers
pub static mut BREAK: u64 = 0;
/// first mapped bytes of the stack
pub static mut STACK0: u64 = 32768;
/// first mapped bytes of the heap, low end
pub static mut HEAP0: u64 = 64;
/// growth factor of the mapped part, 1 = only what the access needs
pub static mut GROW: u64 = 2;
pub static mut C: [u64; 32] = [0; 32];

#[inline(always)]
pub fn on(bit: u32) -> bool {
    unsafe { BITS & bit != 0 }
}
#[inline(always)]
pub fn count(i: usize, n: u64) {
    unsafe {
        if COUNT {
            C[i] += n;
        }
    }
}
fn num(name: &str) -> Option<u64> {
    std::env::var(name).ok().map(|s| s.parse().expect("number"))
}
pub fn init() {
    unsafe {
        BITS = num("RS_SETUP").unwrap_or(0) as u32;
        CHECK = num("RS_CHECK").unwrap_or(0) != 0;
        BREAK = num("RS_BREAK").unwrap_or(0);
        COUNT = num("RS_COUNT").unwrap_or(0) != 0;
        if let Some(n) = num("RS_STACK0") {
            assert!(n >= 4096 && n % 4096 == 0 && n <= 262144);
            STACK0 = n;
        }
        if let Some(n) = num("RS_GROW") {
            GROW = n;
        }
        if let Some(n) = num("RS_HEAP0") {
            HEAP0 = n;
        }
    }
}
pub fn report() -> String {
    unsafe { format!("{{\"setup\":{},\"count\":{:?}}}", BITS, C) }
}

/// is the heap of this size mapped lazily
pub fn lazy_heap(size: u64) -> bool {
    on(LAZY_HEAP) || (on(BIG_HEAP) && size > 32768)
}
#[derive(Clone, Copy)]
struct Hint {
    key: usize,
    uses: u32,
    now: [u32; 3],
}
const HINTS: usize = 256;
std::thread_local! {
    static TABLE: std::cell::RefCell<[Hint; HINTS]> = const { std::cell::RefCell::new([Hint { key: 0, uses: 0, now: [0; 3] }; HINTS]) };
}
fn slot(key: usize) -> usize {
    (key >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56
}
/// bytes of the stack, of the low and of the high end of the heap to map at the start of a call
pub fn hint(key: usize, stack: u64, heap: u64) -> [u64; 3] {
    let least = unsafe { [STACK0, HEAP0, 0] };
    let mut v = least;
    if on(HINT) {
        TABLE.with_borrow(|t| {
            let h = &t[slot(key)];
            if h.key == key {
                for i in 0..3 {
                    v[i] = v[i].max(h.now[i] as u64);
                }
            }
        });
    }
    v[0] = v[0].min(stack);
    if v[1].saturating_add(v[2]) >= heap {
        v[1] = least[1].min(heap);
        v[2] = 0;
    }
    v
}
/// remember what a call needed; every 64 calls the maximum starts again
pub fn learn(key: usize, used: [u64; 3]) {
    if !on(HINT) {
        return;
    }
    TABLE.with_borrow_mut(|t| {
        let h = &mut t[slot(key)];
        if h.key != key {
            *h = Hint { key, uses: 0, now: [0; 3] };
        }
        for i in 0..3 {
            let u = used[i].min(1 << 20) as u32;
            h.now[i] = h.now[i].max(u);
        }
        h.uses += 1;
        if h.uses % 64 == 0 {
            // use below the mapped size is invisible, so forget now and then
            h.now = [0; 3];
        }
    });
}

/// Clear the parts of a pooled buffer that the guest could have written:
/// `[0, low)` and `[high, len)`. With RS_CHECK the whole buffer is inspected afterwards.
pub fn clear(buf: &mut [u8], low: usize, high: usize, len: usize) {
    let len = len.min(buf.len());
    let low = low.min(len);
    let high = high.clamp(low, len);
    buf[..low].fill(0);
    buf[high..len].fill(0);
    if unsafe { CHECK } {
        assert!(buf.iter().all(|b| *b == 0), "dirty bytes left behind");
    }
}
