//! THROWAWAY prototype support (unproved): options, cycle accounting, IP sampling.
#![allow(static_mut_refs, missing_docs, clippy::all)]
use std::arch::x86_64::_rdtsc;
use std::sync::Mutex;

pub const NOBLIND: u32 = 1;
pub const NONOOP: u32 = 2;
pub const STACKFAST: u32 = 4;
pub const TLB: u32 = 8;
pub const METER: u32 = 16;
pub const CALLS: u32 = 32;
pub const TLBPC: u32 = 64;
pub const LAZYZERO: u32 = 128;
pub const SYSC: u32 = 256;
pub const BLOCKM: u32 = 512;
pub const MEMOPS: u32 = 1024;
pub const TRACE: u32 = 2048;
pub const KIND: u32 = 4096;
pub const COVER: u32 = 16384;
pub const HUGE: u32 = 32768;
pub const COMPACT: u32 = 65536;
pub const SHORTJ: u32 = 1 << 17;
pub const PREF: u32 = 1 << 18;
pub const NOLAYOUT: u32 = 1 << 19;
pub const NEIGH: u32 = 1 << 20;
/// charge a block at its end, exact order of budget and other errors
pub const EXACT: u32 = 1 << 21;
pub static mut HALF: u64 = 0;
pub static mut VMHALF: u64 = 0;
pub static mut PREFMAX: usize = 0;
pub static mut PREFALL: bool = false;
pub static mut SIZES: [u64; 6] = [0; 6];
/// coverage of one program
#[derive(Default, Clone)]
pub struct Cover { pub starts: Vec<u32>, pub cnt: Vec<u64>, pub fall: Vec<u64>, pub area: Vec<u8> }
pub static PGO: Mutex<std::collections::BTreeMap<u64, Cover>> = Mutex::new(std::collections::BTreeMap::new());
pub static COV: Mutex<Vec<(u64, &'static Cover)>> = Mutex::new(Vec::new());
pub fn key(p: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64 ^ p.len() as u64;
    for c in p.chunks_exact(8) { h = (h ^ u64::from_le_bytes(std::convert::TryInto::try_into(c).unwrap())).wrapping_mul(0x9E3779B97F4A7C15).rotate_left(29); }
    h
}
/// RS_HOT: per program, how many VMs touched each block
pub static HOT: Mutex<std::collections::BTreeMap<u64, Vec<u32>>> = Mutex::new(std::collections::BTreeMap::new());
fn load_hot() {
    let Ok(f) = std::env::var("RS_HOT") else { return };
    let b = std::fs::read(f).expect("RS_HOT");
    let w: Vec<u32> = b.chunks_exact(4).map(|x| u32::from_le_bytes(std::convert::TryInto::try_into(x).unwrap())).collect();
    let mut p = 0;
    let mut g = HOT.lock().unwrap();
    while p < w.len() {
        let (k, n) = (w[p] as u64 | (w[p + 1] as u64) << 32, w[p + 2] as usize);
        g.insert(k, w[p + 3..p + 3 + n].to_vec());
        p += 3 + n;
    }
}
/// RS_KIND: per program the kinds of instructions (first data byte, 256 = no data; runs), per block the set of kinds that usually run it
#[derive(Clone)]
pub struct Kinds { pub list: Vec<(u32, u32)>, pub bits: Vec<u64> }
/// lines of /proc/self/maps for the image of this program before RS_HUGETEXT moved it
pub static IMAGE: Mutex<String> = Mutex::new(String::new());
/// /proc/self/maps with these lines instead of the present ones of the image
pub fn maps() -> String {
    let now = std::fs::read_to_string("/proc/self/maps").unwrap();
    let old = IMAGE.lock().unwrap();
    if old.is_empty() { return now; }
    let span = |l: &str| { let (a, b) = l.split(' ').next().unwrap().split_once('-').unwrap(); (usize::from_str_radix(a, 16).unwrap(), usize::from_str_radix(b, 16).unwrap()) };
    let (lo, hi) = (old.lines().map(|l| span(l).0).min().unwrap(), old.lines().map(|l| span(l).1).max().unwrap());
    old.lines().chain(now.lines().filter(|l| span(l).1 <= lo || span(l).0 >= hi)).collect::<Vec<_>>().join("\n") + "\n"
}
pub static SLOWA: std::sync::OnceLock<String> = std::sync::OnceLock::new();
/// the places of the slow path seen so far, as JSON
pub fn slow_now() -> String { format!("{:?}", crate::jit::g2::SLOW.lock().unwrap().iter().map(|(k, v)| (k.0, k.1, k.2, format!("{:016x}", k.3), k.4, v.0, v.1)).collect::<Vec<_>>()).replace('(', "[").replace(')', "]") }
/// the harness calls this before the ninth slot
pub static mut FW: [[u64; 2]; 32] = [[0; 2]; 32];
/// slot of the harness, 1..; first writes to accounts of 32 KB and more: slot, run, key, length, was it shared
pub static mut SLOTNO: u64 = 0;
pub static mut BIG: Vec<[u64; 5]> = Vec::new();
#[cold]
pub fn big_write(key: &[u8; 32], n: usize, shared: bool) { unsafe { BIG.push([SLOTNO, crate::jit::shape::seq(), u64::from_le_bytes(std::convert::TryInto::try_into(&key[..8]).unwrap()), n as u64, shared as u64]) } }
/// an account of n bytes is made private for writing
#[inline(always)]
pub fn first_write(n: usize) { unsafe { if COUNT { let e = &mut FW[(64 - (n as u64).leading_zeros()) as usize]; e[0] += 1; e[1] += n as u64; } } }
pub static SEQA: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn first_half_done() {
    SEQA.store(crate::jit::shape::seq(), std::sync::atomic::Ordering::Relaxed);
    if unsafe { COUNT } { let _ = SLOWA.set(slow_now()); } }
/// RS_SPLIT=file, lines "program pc": places where a check for several accesses failed although each of them was allowed
pub static SPLIT: Mutex<std::collections::BTreeMap<u64, Vec<u32>>> = Mutex::new(std::collections::BTreeMap::new());
fn load_split() {
    let Ok(f) = std::env::var("RS_SPLIT") else { return };
    let mut m = SPLIT.lock().unwrap();
    for l in std::fs::read_to_string(f).unwrap().lines() {
        let mut w = l.split_whitespace();
        let (k, pc) = (u64::from_str_radix(w.next().unwrap(), 16).unwrap(), w.next().unwrap().parse().unwrap());
        m.entry(k).or_default().push(pc);
    }
}
pub static KINDS: Mutex<std::collections::BTreeMap<u64, Kinds>> = Mutex::new(std::collections::BTreeMap::new());
/// RS_KF: 1 fetch the usual code of the kind into L2 at VM entry, 2 into L1, 4 the common code, too; RS_KFN: at most so many lines
pub static mut KF: u32 = 0;
pub static mut KFN: u32 = 0;
/// RS_GUESS: 1 programs without a profile get an order from their text alone, see dead_ends in g2.rs
pub static mut GUESS: u32 = 0;
pub static mut KFW: u64 = 0;
/// RS_LOOK: see TransactionBatchProcessor::flat_look
pub static mut LOOK: u32 = 0;
#[inline(always)]
pub fn look(bit: u32) -> bool { unsafe { LOOK & bit != 0 } }
#[inline(always)]
pub fn kf(bit: u32) -> bool { unsafe { KF & bit != 0 } }
fn load_kinds() {
    let Ok(f) = std::env::var("RS_KIND") else { return };
    let b = std::fs::read(f).expect("RS_KIND");
    let w: Vec<u32> = b.chunks_exact(4).map(|x| u32::from_le_bytes(std::convert::TryInto::try_into(x).unwrap())).collect();
    let mut p = 0;
    let (mut g, mut h) = (KINDS.lock().unwrap(), HOT.lock().unwrap());
    while p < w.len() {
        let (k, n, m) = (w[p] as u64 | (w[p + 1] as u64) << 32, w[p + 2] as usize, w[p + 3] as usize);
        p += 4;
        let list = (0..m).map(|i| (w[p + 2 * i], w[p + 2 * i + 1])).collect();
        p += 2 * m;
        h.insert(k, w[p..p + n].to_vec());
        p += n;
        let bits = (0..n).map(|i| w[p + 2 * i] as u64 | (w[p + 2 * i + 1] as u64) << 32).collect();
        p += 2 * n;
        g.insert(k, Kinds { list, bits });
    }
}
fn load_pgo() {
    let Ok(f) = std::env::var("RS_PGO") else { return };
    let b = std::fs::read(f).expect("RS_PGO");
    let mut p = 0;
    let mut u = || { let v = u64::from_le_bytes(std::convert::TryInto::try_into(&b[p..p + 8]).unwrap()); p += 8; v };
    let n = u();
    let mut g = PGO.lock().unwrap();
    for _ in 0..n {
        let k = u(); let nb = u(); let na = u();
        let mut c = Cover::default();
        for _ in 0..nb { c.starts.push(u() as u32); c.cnt.push(u()); c.fall.push(u()); }
        for _ in 0..na.div_ceil(8) { c.area.extend_from_slice(&u().to_le_bytes()); }
        g.insert(k, c);
    }
}
fn dump_cover() {
    let g = COV.lock().unwrap();
    let mut o = Vec::new();
    let mut m: std::collections::BTreeMap<u64, Cover> = Default::default();
    for (k, c) in g.iter() {
        if c.cnt.iter().all(|x| *x == 0) { continue; }
        match m.get_mut(k) {
            None => { m.insert(*k, (*c).clone()); }
            Some(e) => { for i in 0..e.cnt.len() { e.cnt[i] += c.cnt[i]; e.fall[i] += c.fall[i]; } for i in 0..e.area.len() { if e.area[i] == 0 { e.area[i] = c.area[i]; } } }
        }
    }
    let mut w = |v: u64| o.extend_from_slice(&v.to_le_bytes());
    w(m.len() as u64);
    for (k, c) in m.iter() {
        w(*k); w(c.starts.len() as u64); w(c.area.len() as u64);
        for i in 0..c.starts.len() { w(c.starts[i] as u64); w(c.cnt[i]); w(c.fall[i]); }
        for q in c.area.chunks(8) { let mut x = [0u8; 8]; x[..q.len()].copy_from_slice(q); w(u64::from_le_bytes(x)); }
    }
    std::fs::write(format!("{}/rsprof.cover", std::env::var("TMPDIR").unwrap()), o).unwrap();
}
/// copy finished code into one big huge-page backed arena
pub fn arena(code: &[u8]) -> *mut u8 {
    static A: Mutex<(usize, usize)> = Mutex::new((0, 0));
    const SIZE: usize = 4 << 30; // the checking build is large
    let mut a = A.lock().unwrap();
    unsafe {
        if a.0 == 0 {
            let p = libc::mmap(std::ptr::null_mut(), SIZE + (2 << 20), 7, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0) as usize;
            assert!(p as isize != -1);
            a.0 = (p + (2 << 20) - 1) & !((2 << 20) - 1);
            if opt(HUGE) { libc::madvise(a.0 as *mut _, SIZE, 14); }
        }
        let p = a.0 + a.1;
        a.1 = (a.1 + code.len() + 127) & !63;
        assert!(a.1 < SIZE);
        std::ptr::copy_nonoverlapping(code.as_ptr(), p as *mut u8, code.len());
        p as *mut u8
    }
}
pub const L2: u32 = 8192;
std::thread_local! { pub static HW: std::cell::Cell<[u64; 2]> = const { std::cell::Cell::new([u64::MAX; 2]) }; }
std::thread_local! { pub static HWT: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) }; }
/// the heap has to be cleared from here on
pub fn dirty_top(len: usize) -> usize { let h = HWT.replace(u64::MAX); count(57, (len as u64).saturating_sub(h)); (h as usize).min(len) }
pub static mut CHECK: bool = false;
/// bytes of the pooled buffer that have to be cleared, i = 0 stack, 1 heap
pub fn dirty(i: usize, len: usize) -> usize {
    if !opt(LAZYZERO) { return len; }
    let mut m = HW.get();
    let h = std::mem::replace(&mut m[i], u64::MAX);
    HW.set(m);
    count(56 + i, h.min(len as u64));
    (h as usize).min(len)
}
pub static mut TR: Vec<u64> = Vec::new();

pub static mut OPT: u32 = 0;
/// switches of the provable shape (RS_SHAPE)
pub static mut SHAPE: u32 = 0;
pub const S_GEN: u32 = 1;
pub const S_V3: u32 = 2;
pub const S_SYS: u32 = 4;
pub const S_CALLX: u32 = 8;
pub const S_DIV: u32 = 16;
pub const S_SWAP: u32 = 32;
pub const S_TREE: u32 = 64;
pub const S_LOOK: u32 = 128;
pub const S_BUDGET: u32 = 256;
pub const S_RX: u32 = 512;
pub const S_ROWS: u32 = 1024;
pub const S_ENTRY: u32 = 2048;
pub const S_HOSTFP: u32 = 4096;
/// real calls and returns, services called from guest code
pub const S_NAT: u32 = 8192;
/// huge pages that are writable or executable, never both
pub const S_FREEZE: u32 = 16384;
/// generator 2, see g2.rs
pub const S_G2: u32 = 32768;
pub static mut G2: u32 = 0;
/// Memory for the code of generator 2: 2 GiB of addresses, so that all of it is within reach of a 32-bit distance, used in chunks of 2 MiB.
/// Code is written while its pages are not executable and sealed before the first run that follows. A chunk is free again when the last program in it is dropped.
struct Arena {
    base: usize,
    /// programs per chunk
    live: Vec<u32>,
    /// next free byte and end (a chunk border) of the part that is being written, as distances from base; end 0: there is none
    at: usize,
    end: usize,
    /// code that is not sealed yet, as distances from base; it starts at a page border
    raw: Vec<(usize, usize)>,
}
static ARENA2: Mutex<Arena> = Mutex::new(Arena { base: 0, live: Vec::new(), at: 0, end: 0, raw: Vec::new() });
/// something is not sealed
pub static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const CHUNK: usize = 2 << 20;
const PAGE: usize = 4096;
/// Every program reaches the shared routines at the start of the arena with a 32-bit distance.
const ARENA: usize = 2 << 30;
impl Arena {
    /// something in chunk c is still being written or not sealed
    fn open(&self, c: usize) -> bool { self.at / CHUNK <= c && c < self.end / CHUNK || self.raw.iter().any(|r| r.0 / CHUNK <= c && c < r.1.div_ceil(CHUNK)) }
    fn free(&self, c: usize) -> bool { c < self.live.len() && self.live[c] == 0 && !self.open(c) }
    /// room for len bytes: behind the code written last, else the first free chunks
    fn room(&mut self, len: usize) -> Option<usize> {
        if self.base == 0 {
            let p = unsafe { libc::mmap(std::ptr::null_mut(), ARENA + CHUNK, 3, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0) } as usize;
            if p as isize == -1 { return None; }
            self.base = (p + CHUNK - 1) & !(CHUNK - 1);
            unsafe { libc::madvise(self.base as *mut _, ARENA, 14); }
            self.live = vec![0; ARENA / CHUNK];
        }
        if len > ARENA { return None; }
        if self.at + len > self.end {
            let (from, to) = (self.end / CHUNK, (self.at + len).div_ceil(CHUNK));
            if self.end != 0 && (from..to).all(|c| self.free(c)) { self.end = to * CHUNK; } else {
                let k = len.div_ceil(CHUNK).max(1);
                let mut run = 0;
                let c = (0..self.live.len()).find(|c| { run = if self.free(*c) { run + 1 } else { 0 }; run == k })? + 1 - k;
                let left = (self.at / CHUNK, self.end / CHUNK);
                (self.at, self.end) = (c * CHUNK, (c + k) * CHUNK);
                self.sweep(left);
                self.raw.push((self.at, self.at));
            }
        }
        // the first program after a seal: it starts a new piece behind the sealed pages
        if self.raw.is_empty() { self.raw.push((self.at & !(PAGE - 1), self.at)); }
        self.raw.last_mut()?.1 = self.at + len;
        Some(self.at)
    }
    /// gives back those of the chunks that nobody uses any more
    fn sweep(&self, chunks: (usize, usize)) { for c in chunks.0..chunks.1 { if self.free(c) { self.release(c); } } }
    /// no program is left in chunk c and nobody writes to it
    fn release(&self, c: usize) {
        let p = (self.base + c * CHUNK) as *mut _;
        let rc = unsafe { libc::madvise(p, CHUNK, libc::MADV_DONTNEED) | libc::mprotect(p, CHUNK, 3) };
        assert!(rc == 0);
    }
}
/// The code of a program in the arena, given back when it is dropped
pub struct Code { at: usize, len: usize }
impl Drop for Code {
    fn drop(&mut self) {
        let mut a = ARENA2.lock().unwrap();
        for c in self.at / CHUNK..=(self.at + self.len - 1) / CHUNK {
            a.live[c] -= 1;
            if a.free(c) { a.release(c); }
        }
    }
}
/// Room for code, None if there is no memory left. `fill` gets the address, for distances to code that is already there.
pub fn arena2(len: usize, fill: impl FnOnce(usize, &mut [u8])) -> Option<(*mut u8, Code)> {
    assert!(len != 0);
    let mut a = ARENA2.lock().unwrap();
    let at = a.room(len)?;
    let p = a.base + at;
    fill(p, unsafe { std::slice::from_raw_parts_mut(p as *mut u8, len) });
    for c in at / CHUNK..=(at + len - 1) / CHUNK { a.live[c] += 1; }
    a.at = (at + len + 127) & !63;
    OPEN.store(true, std::sync::atomic::Ordering::Release);
    Some((p as *mut u8, Code { at, len }))
}
#[cold]
#[inline(never)]
pub fn freeze() {
    let mut a = ARENA2.lock().unwrap();
    let raw = std::mem::take(&mut a.raw);
    let part = (a.at / CHUNK, a.end / CHUNK);
    for (k, (from, to)) in raw.iter().enumerate() {
        let mut e = to.next_multiple_of(PAGE);
        if k + 1 == raw.len() {
            // The last piece ends in the part that is being written. Several chunks at once, or a chunk that is almost full: seal all of it and keep the huge pages.
            if to - from > CHUNK || a.end.saturating_sub(e) < CHUNK / 4 { e = a.end; (a.at, a.end) = (0, 0); } else { a.at = e + (to.next_multiple_of(64) & (PAGE - 1)); }
        }
        let rc = unsafe { libc::mprotect((a.base + from) as *mut _, e - from, 5) };
        assert!(rc == 0);
    }
    for (from, to) in raw { a.sweep((from / CHUNK, to.div_ceil(CHUNK))); }
    a.sweep(part);
    OPEN.store(false, std::sync::atomic::Ordering::Release);
}
/// chunks in use
pub fn arena2_used() -> usize { let a = ARENA2.lock().unwrap(); (0..a.live.len()).filter(|c| !a.free(*c)).count() }
#[inline(always)]
pub fn shape(bit: u32) -> bool { unsafe { SHAPE & bit != 0 } }
/// event counts of the shape (RS_COUNT=1)
pub static mut SH: [u64; 64] = [0; 64];
#[inline(always)]
pub fn sh(i: usize, n: u64) { unsafe { if COUNT { SH[i] += n; } } }
/// RS_PMC=1: user-mode counters around the outermost VM runs: cycles, instructions, branch misses, L1i misses, iTLB misses, L1d misses
pub static mut PMC: bool = false;
static mut PFD: i32 = -1;
static mut PSUM: [u64; 6] = [0; 6];
static mut PLAST: [u64; 7] = [0; 7];
#[cold]
#[inline(never)]
fn pmc(end: bool) {
    unsafe {
        if PFD < 0 {
            for (t, c) in [(0u64, 0u64), (0, 1), (0, 5), (3, 1), (3, 4), (3, 0)].iter().map(|(t, c)| (*t, if *t == 3 { *c | 1 << 16 } else { *c })) {
                let mut attr = [0u64; 16];
                attr[0] = t | (128 << 32);
                attr[1] = c;
                attr[4] = 8; // PERF_FORMAT_GROUP
                attr[5] = (PFD < 0) as u64 | (1 << 5) | (1 << 6);
                let fd = libc::syscall(298, attr.as_ptr(), 0, -1, PFD, 0) as i32;
                assert!(fd >= 0, "perf_event_open {t} {c}");
                if PFD < 0 { PFD = fd; }
            }
            libc::ioctl(PFD, 0x2400, 1);
        }
        let mut v = [0u64; 7];
        assert_eq!(libc::read(PFD, v.as_mut_ptr().cast(), 56), 56);
        if end { for i in 0..6 { PSUM[i] += v[i + 1] - PLAST[i + 1]; } }
        PLAST = v;
    }
}
/// RS_TIMES=1: tsc sums inside the host half of the shape
pub static mut TIMES: bool = false;
pub static mut TM: [u64; 32] = [0; 32];
pub static mut TN: [u64; 32] = [0; 32];
#[inline(always)]
pub fn tick() -> u64 { unsafe { if TIMES { _rdtsc() } else { 0 } } }
#[inline(always)]
pub fn tock(i: usize, t: u64) { unsafe { if TIMES { TM[i] += _rdtsc() - t; TN[i] += 1; } } }
/// compile statistics: hot bytes, cold bytes, total bytes, instructions, programs, thread cpu ns
pub static CS: [std::sync::atomic::AtomicU64; 8] = [const { std::sync::atomic::AtomicU64::new(0) }; 8];
pub fn cs(i: usize, n: u64) { CS[i].fetch_add(n, std::sync::atomic::Ordering::Relaxed); }
pub fn cpu_ns() -> u64 { unsafe { let mut t: libc::timespec = std::mem::zeroed(); libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t); t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64 } }
pub static mut PROF: bool = false;
pub static mut COUNT: bool = false;
pub static mut STATE: usize = 0;
static mut LAST: u64 = 0;
pub static mut ACC: [u64; 96] = [0; 96];
pub static mut CNT: [u64; 96] = [0; 96];
pub static mut NAMES: Vec<&'static str> = Vec::new();
pub static mut DEPTH: u32 = 0;
pub static mut VMCYC: u64 = 0;
pub static mut RUNS: [u64; 2] = [0; 2];
pub static mut C: [u64; 64] = [0; 64];
static mut T0: (u64, Option<std::time::Instant>) = (0, None);

#[inline(always)]
pub fn opt(bit: u32) -> bool {
    unsafe { OPT & bit != 0 }
}
#[inline(always)]
pub fn count(i: usize, n: u64) {
    unsafe {
        if COUNT {
            C[i] += n;
        }
    }
}
fn num(name: &str) -> u64 {
    std::env::var(name).ok().map_or(0, |s| s.parse().expect("number"))
}
extern "C" fn on_crash(s: i32, i: *mut libc::siginfo_t, uc: *mut libc::c_void) {
    unsafe {
        let g = &(*(uc as *const libc::ucontext_t)).uc_mcontext.gregs;
        let ip = g[libc::REG_RIP as usize] as usize;
        let stk = std::slice::from_raw_parts(g[libc::REG_RSP as usize] as *const u64, 160); let me = on_crash as usize as u64; let rel: Vec<String> = stk.iter().filter(|v| (**v).abs_diff(me) < 40_000_000).map(|v| format!("{}", *v as i64 - me as i64)).collect(); eprintln!("CRASHREL {} {}", ip as i64 - me as i64, rel.join(" "));
        eprintln!("CRASH sig {s} addr {:x} rip {:x} rsp {:x} rdi {:x} rbp {:x} r10 {:x} r11 {:x} r15 {:x} rax {:x}", (*i).si_addr() as usize, ip, g[libc::REG_RSP as usize], g[libc::REG_RDI as usize], g[libc::REG_RBP as usize], g[libc::REG_R10 as usize], g[libc::REG_R11 as usize], g[libc::REG_R15 as usize], g[libc::REG_RAX as usize]);
        if let Ok(m) = MAPS.try_lock() {
            for m in m.iter() {
                if ip >= m.base && ip < m.base + m.len {
                    let o = ip - m.base;
                    let pc = m.pcs.iter().enumerate().filter(|x| (*x.1 & 0x7fffffff) as usize <= o && (*x.1 & 0x7fffffff) as usize >= m.first).max_by_key(|x| x.1 & 0x7fffffff);
                    let b = std::slice::from_raw_parts((ip - 48) as *const u8, 80);
                    eprintln!("CRASH offset {:x} first {:x} tail {:x} pc {:?} op {:02x?} bytes {:02x?}", o, m.first, m.tail, pc, pc.map(|x| m.ops[x.0]), b);
                    let sp = g[libc::REG_RSP as usize] as *const u64;
                    eprintln!("CRASH stack {:x?} anchors {:x?}", std::slice::from_raw_parts(sp, 12), m.anchors);
                }
            }
        }
        libc::_exit(139);
    }
}
pub fn init() {
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_crash as usize;
        sa.sa_flags = libc::SA_SIGINFO;
        for s in [libc::SIGSEGV, libc::SIGILL, libc::SIGBUS, libc::SIGTRAP] { libc::sigaction(s, &sa, std::ptr::null_mut()); }
        OPT = num("RS_OPT") as u32;
        SHAPE = num("RS_SHAPE") as u32;
        G2 = if std::env::var("RS_G2").is_ok() { num("RS_G2") as u32 } else { 51 };
        if std::env::var("RS_SLOWMAX").is_ok() { crate::jit::g2::SLOWMAX = num("RS_SLOWMAX") as u64; }
        crate::jit::g2::ODD = num("RS_ODD") != 0;
        if std::env::var("RS_G2L").is_ok() { crate::jit::g2::LOOP = num("RS_G2L") as usize; }
        if std::env::var("RS_G2M").is_ok() { crate::jit::g2::MAXSPAN = num("RS_G2M") as usize; }
        PMC = num("RS_PMC") != 0;
        TIMES = num("RS_TIMES") != 0;
        PROF = num("RS_PROF") != 0;
        COUNT = num("RS_COUNT") != 0;
        CHECK = num("RS_CHECK") != 0;
        PREFMAX = num("RS_PREFKB") as usize * 1024;
        PREFALL = num("RS_PREFALL") != 0;
        HALF = num("RS_HALF");
        load_pgo();
        load_hot();
        load_kinds();
        load_split();
        LOOK = std::env::var("RS_LOOK").map_or(0, |v| v.parse().unwrap());
        KF = num("RS_KF") as u32;
        KFW = num("RS_KFW") as u64;
        GUESS = std::env::var("RS_GUESS").map_or(0, |v| v.parse().unwrap());
        KFN = if std::env::var("RS_KFN").is_ok() { num("RS_KFN") as u32 } else { u32::MAX };
        PSET = num("RS_PSET") as usize;
        BTRACE = num("RS_BTRACE") != 0;
        crate::jit::g2::SIM = num("RS_SIM") != 0;
        PLANT = num("RS_PLANT");
        PLANF = std::env::var("RS_PLAN").ok();
        G2P = num("RS_G2P") as u32 * 1024;
        PRE = num("RSX_PRE") as u32;
        NAMES = vec!["outside", "tx", "guest", "handler", "set-up", "tables", "interpreter"];
        T0 = (_rdtsc(), Some(std::time::Instant::now()));
    }
}
/// RS_PSET: raw events, read with rdpmc at every change of state
pub static mut PSET: usize = 0;
static mut PPG: [usize; 6] = [0; 6];
static mut PLST: [u64; 6] = [0; 6];
pub static mut PACC: [[u64; 6]; 96] = [[0; 6]; 96];
const SETS: [[u64; 6]; 7] = [
    // cycles, retired ops, dispatched ops, empty slots by the front end, by the back end, mispredicted branches
    [0x76, 0xc1, 0x07aa, 0x1000001a0, 0x100001ea0, 0xc3],
    // L1i misses, L1i lookups, code misses of L2, code requests to L2, data misses of L2, instructions
    [0x10000188e, 0x100001f8e, 0x0164, 0x0764, 0x0864, 0xc0],
    // iTLB L2 hits, iTLB walks, decoder redirects, L2 BTB overrides, branches, taken branches
    [0x84, 0x0f85, 0x91, 0x8b, 0xc2, 0xc4],
    // L1d fills from L2, L3, DRAM, all L1d misses, dTLB walks, cycles
    [0x0144, 0x0244, 0x4844, 0xff44, 0xf045, 0x76],
    // instruction lines from L2, from beyond L2, op cache lookups that hit, that miss, dispatch slots empty, the same only when no op at all came (latency)
    [0x82, 0x83, 0x20000038f, 0x20000048f, 0x1000001a0, 0x60001a0 | 1 << 32],
    // BTB: L1 corrections, L2 corrections, indirect predictions changed, decoder redirects, all redirects, mispredicted branches
    [0x8a, 0x8b, 0x8e, 0x91, 0x9f, 0xc3],
    // lines asked for by software: from L2, from L3, from DRAM, all; code misses of L2, cycles
    [0x0159, 0x0259, 0x4859, 0xff59, 0x0164, 0x76],
];
#[inline(always)]
unsafe fn rd(i: usize) -> u64 {
    // struct perf_event_mmap_page: lock 8, index 12, offset 16, pmc_width 48
    let p = PPG[i] as *const u8;
    loop {
        let q = p.add(8).cast::<u32>().read_volatile();
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        let x = p.add(12).cast::<u32>().read_volatile();
        let mut c = p.add(16).cast::<i64>().read_volatile();
        if x != 0 {
            let (a, d): (u32, u32);
            std::arch::asm!("rdpmc", in("ecx") x - 1, out("eax") a, out("edx") d, options(nomem, nostack, preserves_flags));
            let v = (a as u64 | (d as u64) << 32) as i64;
            c += v << 16 >> 16; // 48 bits
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        if p.add(8).cast::<u32>().read_volatile() == q { return c as u64; }
    }
}
fn pset_start() {
    unsafe {
        for (i, c) in SETS[PSET - 1].iter().enumerate() {
            let mut attr = [0u64; 16];
            attr[0] = 4 | (128 << 32);
            attr[1] = *c;
            attr[5] = (1 << 5) | (1 << 6);
            let fd = libc::syscall(298, attr.as_ptr(), 0, -1, -1, 0) as i32;
            assert!(fd >= 0, "perf_event_open {c:x}");
            let m = libc::mmap(std::ptr::null_mut(), 4096, 1, libc::MAP_SHARED, fd, 0) as usize;
            assert!(m as isize != -1);
            PPG[i] = m;
            assert!((m as *const u8).add(12).cast::<u32>().read_volatile() != 0, "counter {c:x} is not scheduled");
        }
        for i in 0..6 { PLST[i] = rd(i); }
    }
}
#[inline(never)]
unsafe fn pset_switch(old: usize) { for i in 0..6 { let v = rd(i); PACC[old][i] += v.wrapping_sub(PLST[i]); PLST[i] = v; } }

/// switch the accounting state, return the previous one
#[inline(always)]
pub fn switch(new: usize) -> usize {
    unsafe {
        let now = _rdtsc();
        let old = STATE;
        ACC[old] += now.wrapping_sub(LAST);
        if PSET != 0 { pset_switch(old); }
        LAST = now;
        STATE = new;
        old
    }
}
#[inline(always)]
pub fn enter(new: usize) -> usize {
    unsafe {
        CNT[new] += 1;
    }
    switch(new)
}
#[cold]
fn newname(name: &'static str) -> usize {
    unsafe {
        NAMES.push(name);
        assert!(NAMES.len() < 96);
        NAMES.len() - 1
    }
}
pub fn id(name: &'static str) -> usize {
    unsafe {
        for i in 7..NAMES.len() {
            if std::ptr::eq(NAMES[i].as_ptr(), name.as_ptr()) && NAMES[i].len() == name.len() {
                return i;
            }
        }
    }
    newname(name)
}
#[inline(always)]
pub fn vm_begin() -> u64 {
    unsafe {
        DEPTH += 1;
        RUNS[(DEPTH > 1) as usize] += 1;
        if DEPTH == 1 && RUNS[0] == 4637 { VMHALF = VMCYC; if HALF != 0 && opt(COVER) { dump_cover(); } }
        if DEPTH == 1 { if PMC { pmc(false); } _rdtsc() } else { 0 }
    }
}
#[inline(always)]
pub fn vm_end(t: u64) {
    unsafe {
        DEPTH -= 1;
        if DEPTH == 0 {
            VMCYC += _rdtsc() - t;
            if PMC { pmc(true); }
        }
    }
}

// ---- jit map ----
pub struct Map {
    pub base: usize,
    pub len: usize,
    pub first: usize,
    pub tail: usize,
    pub anchors: Vec<usize>,
    pub pcs: Vec<u32>,
    pub ops: Vec<[u8; 8]>,
}
pub static MAPS: Mutex<Vec<Map>> = Mutex::new(Vec::new());

// ---- sampler ----
#[repr(C)]
#[derive(Clone, Copy)]
struct Sample {
    ip: u64,
    state: u64,
    st: [u64; 14],
}
static mut BUF: Vec<Sample> = Vec::new();
static mut EXE: (u64, u64) = (0, 0);
static mut FD: i32 = -1;
extern "C" fn on_sample(_s: i32, _i: *mut libc::siginfo_t, uc: *mut libc::c_void) {
    unsafe {
        if STATE == 0 || BUF.len() == BUF.capacity() {
            return;
        }
        let g = &(*(uc as *const libc::ucontext_t)).uc_mcontext.gregs;
        let ip = g[libc::REG_RIP as usize] as u64;
        let sp = g[libc::REG_RSP as usize] as u64;
        let mut st = [0u64; 14];
        let mut n = 0;
        if STATE != 2 || ip >= EXE.0 && ip < EXE.1 || ip >> 40 == 0x7f {
            let mut p = sp & !7;
            for _ in 0..400 {
                let v = *(p as *const u64);
                if v >= EXE.0 && v < EXE.1 {
                    st[n] = v;
                    n += 1;
                    if n == 14 { break; }
                }
                p += 8;
                if p & 0xfff == 0 && n > 10 { break; }
            }
        }
        BUF.push(Sample { ip, state: STATE as u64, st });
    }
}
/// RS_BTRACE, RS_PLAN: see shape.rs
pub static mut BTRACE: bool = false;
pub fn seq() -> u64 { crate::jit::shape::seq() }
pub static mut PLANT: u64 = 0;
pub static mut PLANF: Option<String> = None;
/// bytes of hot code to fetch at a VM entry; RSX_PRE
pub static mut G2P: u32 = 0;
pub static mut PRE: u32 = 0;
#[inline(always)]
pub fn pre(bit: u32) -> bool { unsafe { PRE & bit != 0 } }
pub fn sampler_start() {
    { let a = ARENA2.lock().unwrap(); let e = (0..a.live.len()).rev().find(|c| !a.free(*c)).map_or(0, |c| c + 1); crate::step::start((a.base, a.base + e * CHUNK)); }
    unsafe {
        if PLANF.is_some() { crate::jit::shape::plan_build(); }
        if PSET != 0 { pset_start(); }
        LAST = _rdtsc();
        let period = num("RS_PERIOD");
        if period == 0 {
            return;
        }
        BUF = Vec::with_capacity(400_000);
        for l in maps().lines() {
            if l.contains("r-xp") && l.contains(std::env::current_exe().unwrap().to_str().unwrap()) {
                let (a, b) = l.split(' ').next().unwrap().split_once('-').unwrap();
                EXE = (u64::from_str_radix(a, 16).unwrap(), u64::from_str_radix(b, 16).unwrap());
            }
        }
        assert!(EXE.0 != 0);
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_sample as usize;
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_RESTART;
        assert_eq!(libc::sigaction(libc::SIGPROF, &sa, std::ptr::null_mut()), 0);
        let mut attr = [0u64; 16]; // perf_event_attr, 128 bytes
        attr[0] = (num("RS_PTYPE")) | (128 << 32); // type 0 hardware, size
        attr[1] = num("RS_PCONFIG"); // 0 = cycles
        attr[2] = period;
        attr[3] = 1; // PERF_SAMPLE_IP
        attr[5] = 1 | (1 << 5) | (1 << 6); // disabled, exclude_kernel, exclude_hv
        attr[6] = 1; // wakeup_events
        FD = libc::syscall(298, attr.as_ptr(), 0, -1, -1, 0) as i32;
        assert!(FD >= 0, "perf_event_open");
        let own = [0i32, libc::syscall(libc::SYS_gettid) as i32];
        assert_eq!(libc::fcntl(FD, 15 /*F_SETOWN_EX*/, own.as_ptr()), 0);
        assert_eq!(libc::fcntl(FD, 10 /*F_SETSIG*/, libc::SIGPROF), 0);
        let fl = libc::fcntl(FD, libc::F_GETFL);
        assert_eq!(libc::fcntl(FD, libc::F_SETFL, fl | libc::O_ASYNC), 0);
        assert_eq!(libc::ioctl(FD, 0x2400, 0), 0);
    }
}
pub fn finish() -> String {
    use std::io::Write;
    unsafe {
        switch(0);
        if FD >= 0 {
            libc::ioctl(FD, 0x2401, 0);
        }
        let hz = (_rdtsc() - T0.0) as f64 / T0.1.unwrap().elapsed().as_secs_f64();
        let ms = |c: u64| c as f64 / hz * 1e3;
        let mut o = format!("{{\"opt\":{},\"tsc_ghz\":{:.4},\"vm_ms\":{:.3},\"runs\":[{},{}]", OPT, hz / 1e9, ms(VMCYC), RUNS[0], RUNS[1]);
        if COUNT {
            o += &format!(",\"count\":{:?}", &C[..]);
        }
        if PROF {
            o += ",\"acc\":{";
            for (i, n) in NAMES.iter().enumerate() {
                o += &format!("{}\"{}\":[{:.4},{}]", if i > 0 { "," } else { "" }, n, ms(ACC[i]), CNT[i]);
            }
            o += "}";
            if PSET != 0 { o += &format!(",\"pset\":{},\"pacc\":{:?}", PSET, &PACC[..NAMES.len()]); }
            let dir = std::env::var("TMPDIR").unwrap();
            if !BUF.is_empty() {
                let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/rsprof.samples")).unwrap());
                for s in BUF.iter() {
                    f.write_all(&s.ip.to_le_bytes()).unwrap();
                    f.write_all(&s.state.to_le_bytes()).unwrap();
                    for v in s.st { f.write_all(&v.to_le_bytes()).unwrap(); }
                }
                let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/rsprof.maps")).unwrap());
                for m in MAPS.lock().unwrap().iter() {
                    for v in [m.base as u64, m.len as u64, m.first as u64, m.tail as u64, m.anchors.len() as u64, m.pcs.len() as u64, m.ops.len() as u64] {
                        f.write_all(&v.to_le_bytes()).unwrap();
                    }
                    for v in &m.anchors { f.write_all(&(*v as u64).to_le_bytes()).unwrap(); }
                    for v in &m.pcs { f.write_all(&v.to_le_bytes()).unwrap(); }
                    for v in &m.ops { f.write_all(v).unwrap(); }
                }
                std::fs::write(format!("{dir}/rsprof.procmaps"), maps()).unwrap();
                std::fs::write(format!("{dir}/rsprof.names"), NAMES.join("\n")).unwrap();
            }
        }
        o += &format!(",\"sizes\":{:?},\"seqA\":{}", SIZES, SEQA.load(std::sync::atomic::Ordering::Relaxed));
        if BTRACE { crate::jit::shape::trace_dump(); }
        if COUNT { o += &format!(",\"fin\":{:?}", crate::jit::shape::FIN.lock().unwrap().iter().map(|(k, v)| [k.0 as u64, k.1 as u64, k.2 >> 32, k.3, v.0, v.1]).collect::<Vec<_>>()); }
        o += &format!(",\"shape\":{},\"cs\":{:?}", SHAPE, CS.iter().map(|x| x.load(std::sync::atomic::Ordering::Relaxed)).collect::<Vec<_>>());
        if COUNT { o += &format!(",\"sh\":{:?}", &SH[..]); }
        if crate::jit::g2::SIM { o += &format!(",\"sim\":{:?}", &crate::jit::g2::SIMN[..]); }
        if COUNT { o += &format!(",\"cat\":{:?}", *crate::jit::g2::CAT.lock().unwrap()); }
        if COUNT { o += &format!(",\"fw\":{:?},\"big\":{:?}", FW, BIG); }
        o += &format!(",\"second\":[{},{}]", crate::jit::g2::SECOND[0].load(std::sync::atomic::Ordering::Relaxed), crate::jit::g2::SECOND[1].load(std::sync::atomic::Ordering::Relaxed));
        if COUNT { o += &format!(",\"slow\":{}", slow_now()); if let Some(a) = SLOWA.get() { o += &format!(",\"slowA\":{a}"); } }
        if PMC { o += &format!(",\"pmc\":{:?}", &PSUM[..]); }
        if TIMES {
            let c: u64 = (0..1000).map(|_| { let a = _rdtsc(); _rdtsc() - a }).min().unwrap();
            o += &format!(",\"tick\":{},\"tm\":{:?},\"tn\":{:?}", c, &TM[..], &TN[..]);
        }
        o += &format!(",\"vm_half\":{:.3}", ms(VMHALF));
        if opt(COVER) && HALF == 0 { dump_cover(); }
        if opt(TRACE) {
            let dir = std::env::var("TMPDIR").unwrap();
            let b = std::slice::from_raw_parts(TR.as_ptr().cast::<u8>(), TR.len() * 8);
            std::fs::write(format!("{dir}/rsprof.trace"), b).unwrap();
        }
        o += "}";
        o
    }
}
