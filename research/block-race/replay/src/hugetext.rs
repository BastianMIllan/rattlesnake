//! PROTOTYPE: RS_HUGETEXT=1 puts the machine code of this program on 2 MB pages (fewer address translations are missing). Called
//! first in main, while there is one thread. Copies the 2 MB ranges that hold the code into huge pages and moves these there.
use std::ptr::null_mut;

unsafe extern "C" {
    fn mmap(a: *mut u8, n: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
    fn munmap(a: *mut u8, n: usize) -> i32;
    fn madvise(a: *mut u8, n: usize, how: i32) -> i32;
    fn mprotect(a: *mut u8, n: usize, prot: i32) -> i32;
    fn mremap(a: *mut u8, old: usize, new: usize, flags: i32, ...) -> *mut u8;
}
const M: usize = 2 << 20;

pub fn init() -> usize {
    if std::env::var("RS_HUGETEXT").map_or(true, |v| v != "1") { return 0; }
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    let here = init as *const () as usize;
    // start, end, rights, name
    let all: Vec<(usize, usize, &str, &str)> = maps.lines().map(|l| {
        let mut w = l.split_whitespace();
        let (a, z) = w.next().unwrap().split_once('-').unwrap();
        let r = w.next().unwrap();
        (usize::from_str_radix(a, 16).unwrap(), usize::from_str_radix(z, 16).unwrap(), r, w.nth(3).unwrap_or(""))
    }).collect();
    let text = *all.iter().find(|m| m.0 <= here && here < m.1).unwrap();
    assert!(text.2 == "r-xp");
    let start = all.iter().filter(|m| m.3 == text.3).map(|m| m.0).min().unwrap();
    let mut end = all.iter().filter(|m| m.3 == text.3).map(|m| m.1).max().unwrap();
    // the zero-initialised part follows without a name
    if let Some(b) = all.iter().find(|m| m.0 == end && m.3.is_empty()) { end = b.1; }
    let mut lo = text.0 & !(M - 1);
    if lo < start { lo += M; }
    let mut hi = (text.1 + M - 1) & !(M - 1);
    if hi > end && all.iter().any(|m| m.0 < hi && m.1 > end) { hi -= M; }
    if lo >= hi { return 0; }
    let n = hi - lo;
    let parts: Vec<(usize, usize)> = all.iter().filter(|m| m.1 > lo && m.0 < hi && m.2.starts_with('r')).map(|m| (m.0.max(lo), m.1.min(hi))).collect();
    unsafe {
        let raw = mmap(null_mut(), n + M, 3, 0x22, -1, 0);
        assert!(raw as isize != -1);
        let p = raw.add(raw.align_offset(M));
        assert!(madvise(p, n, 14) == 0);
        for i in (0..n).step_by(4096) { p.add(i).write_volatile(0); }
        // every function once before the copy, so that the table of library functions is complete
        assert!(mprotect(p, n, 3) == 0);
        let q = mmap(null_mut(), 8192, 3, 0x22, -1, 0);
        let q2 = mremap(q, 4096, 4096, 1);
        munmap(q2, 4096);
        munmap(q.add(4096), 4096);
        std::ptr::copy_nonoverlapping(q2.wrapping_add(0).cast_const().min(p.cast_const()), p, 0);
        for (a, z) in &parts { std::ptr::copy_nonoverlapping(*a as *const u8, p.add(a - lo), z - a); }
        if mprotect(p, n, 7) != 0 { return 0; }
        let r = mremap(p, n, n, 3, lo as *mut u8);
        assert!(r as usize == lo);
    }
    n
}
