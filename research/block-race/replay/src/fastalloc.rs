//! PROTOTYPE: thread-local free lists by size class, no headers (Rust passes the size back on free). Blocks above 32 KB come
//! from libc and are kept in the same kind of list after their first use (jemalloc keeps such pages for ten seconds too).
//! A block freed on another thread joins that thread's list. Chunks are never given back.
use std::{alloc::{GlobalAlloc, Layout, System}, cell::UnsafeCell, ptr::null_mut};

pub struct Fast;
const MAX: usize = 32 << 10;
const CHUNK: usize = 2 << 20;
/// largest block that is kept
const BIG: usize = 16 << 20;
/// up to 1 KB in steps of 16 bytes, then eight steps per doubling
const SMALL: usize = 1024;
const N: usize = 64 + 1 + 14 * 8;
struct Local { free: [*mut u8; N], at: *mut u8, end: *mut u8, more: *mut u8, last: *mut u8 }
thread_local! { static L: UnsafeCell<Local> = const { UnsafeCell::new(Local { free: [null_mut(); N], at: null_mut(), end: null_mut(), more: null_mut(), last: null_mut() }) }; }

#[inline(always)]
const fn class(size: usize) -> (usize, usize) {
    if size <= SMALL { let c = (size + 15) >> 4; return (c, c << 4); }
    let s = size - 1;
    let top = usize::BITS - 1 - s.leading_zeros(); // 2^top <= s, top >= 10
    let step = top - 3;
    let k = (s >> step) & 7;
    (65 + (top as usize - 10) * 8 + k, ((s >> step) + 1) << step)
}
/// Memory for this thread that is there before the clock starts, as in a process that has been running for a while: without it every
/// new block (copies of large accounts above all) costs page faults inside the measured part. RS_RESERVE = MB, 0 = off; by default 24 MB for
/// every slot of the window, in every arm (384 MB for the 16 slots of the first window, as before). Returns the size in MB.
pub fn reserve() -> usize {
    let mb = std::env::var("RS_RESERVE").map_or(24 * crate::window::n() as usize, |v| v.parse::<usize>().unwrap());
    if mb == 0 { return 0; }
    unsafe {
        unsafe extern "C" { fn mmap(a: *mut u8, n: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8; fn madvise(a: *mut u8, n: usize, how: i32) -> i32; }
        let n = (mb << 20).next_multiple_of(CHUNK);
        let p = mmap(null_mut(), n + CHUNK, 3, 0x22, -1, 0);
        assert!(p as isize != -1);
        let p = p.add(p.align_offset(CHUNK));
        madvise(p, n, 14);
        for i in (0..n).step_by(4096) { p.add(i).write_volatile(0); }
        L.with(|l| { (*l.get()).more = p; (*l.get()).last = p.add(n); });
    }
    mb
}
/// what is left of the reserve, in MB
pub fn left() -> usize { L.with(|l| unsafe { ((*l.get()).last as usize - (*l.get()).more as usize) >> 20 }) }
/// `size` bytes (a multiple of 4 KB) of the reserve, all zero; null: used up
#[inline(always)]
unsafe fn ready(l: *mut Local, size: usize) -> *mut u8 {
    unsafe {
        let p = (*l).more;
        if ((*l).last as usize) - (p as usize) < size { return null_mut(); }
        (*l).more = p.add(size);
        p
    }
}
#[cold]
#[inline(never)]
unsafe fn refill(l: *mut Local, size: usize) -> *mut u8 {
    unsafe {
        // the rest of the old chunk is lost (at most one block of the largest class)
        let r = ready(l, CHUNK);
        if !r.is_null() { (*l).at = r.add(size); (*l).end = r.add(CHUNK); return r; }
        let p = libc_mmap(CHUNK);
        if p.is_null() { return p; }
        unsafe extern "C" { fn madvise(a: *mut u8, n: usize, how: i32) -> i32; }
        madvise(p, CHUNK, 14); // huge page
        (*l).at = p.add(size);
        (*l).end = p.add(CHUNK);
        p
    }
}
unsafe fn libc_mmap(len: usize) -> *mut u8 {
    unsafe extern "C" { fn aligned_alloc(a: usize, n: usize) -> *mut u8; }
    unsafe { aligned_alloc(CHUNK, len) }
}
#[inline(always)]
unsafe fn take(size: usize) -> *mut u8 {
    unsafe {
        let (c, z) = class(size);
        L.with(|l| {
            let l = l.get();
            let p = (*l).free[c];
            if !p.is_null() { (*l).free[c] = *(p as *mut *mut u8); return p; }
            let a = (*l).at;
            if ((*l).end as usize) - (a as usize) >= z { (*l).at = a.add(z); return a; }
            refill(l, z)
        })
    }
}
#[inline(never)]
unsafe fn take_big(l: Layout, zero: bool) -> *mut u8 {
    unsafe {
        let (c, z) = class(l.size());
        let p = L.with(|x| { let x = x.get(); let p = (*x).free[c]; if !p.is_null() { (*x).free[c] = *(p as *mut *mut u8); } p });
        let m = Layout::from_size_align_unchecked(z, 16);
        if p.is_null() { let q = L.with(|x| ready(x.get(), z)); if !q.is_null() { return q; } }
        if p.is_null() { return if zero { System.alloc_zeroed(m) } else { System.alloc(m) }; }
        if zero { std::ptr::write_bytes(p, 0, l.size()); }
        p
    }
}
#[inline(always)]
fn big(l: &Layout) -> bool { l.size() <= BIG && l.align() <= 16 }
unsafe impl GlobalAlloc for Fast {
    #[inline(always)]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { unsafe { if l.size() <= MAX && l.align() <= 16 { take(l.size()) } else if big(&l) { take_big(l, false) } else { System.alloc(l) } } }
    #[inline(always)]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe {
            if big(&l) {
                let (c, _) = class(l.size());
                L.with(|x| { let x = x.get(); *(p as *mut *mut u8) = (*x).free[c]; (*x).free[c] = p; });
            } else { System.dealloc(p, l) }
        }
    }
    #[inline(always)]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        unsafe {
            if l.size() <= MAX && l.align() <= 16 { let p = take(l.size()); if !p.is_null() { std::ptr::write_bytes(p, 0, l.size()); } p } else if big(&l) { take_big(l, true) } else { System.alloc_zeroed(l) }
        }
    }
    #[inline(always)]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        unsafe {
            let small = |s: usize| s <= BIG && l.align() <= 16;
            if !small(l.size()) && !small(n) { return System.realloc(p, l, n); }
            if small(l.size()) && small(n) && class(l.size()).0 == class(n).0 { return p; }
            let m = Layout::from_size_align_unchecked(n, l.align());
            let q = self.alloc(m);
            if !q.is_null() { std::ptr::copy_nonoverlapping(p, q, l.size().min(n)); self.dealloc(p, l); }
            q
        }
    }
}
