//! THROWAWAY measuring aid (unproved): lines of code executed per phase of a transaction (trap flag), and fetching lines ahead.
#![allow(static_mut_refs, missing_docs, clippy::all)]
use std::arch::x86_64::{_MM_HINT_T0, _MM_HINT_T1, _mm_prefetch};
pub const NP: usize = 8;
static mut EVERY: u64 = 0;
static mut FROM: usize = 1;
static mut SEEN: u64 = 0; // transactions so far
static mut TX: u32 = 0; // number of the stepped transaction
static mut PH: usize = 0;
static mut LIVE: bool = false;
pub struct Mod { pub name: String, pub base: usize, pub lo: usize, pub hi: usize, first: usize }
pub static mut MODS: Vec<Mod> = Vec::new();
static mut LAST: Vec<[u32; NP]> = Vec::new();
static mut CNT: Vec<[u32; NP]> = Vec::new();
static mut STEPS: [u64; NP] = [0; NP];
static mut DIST: [[u64; NP]; 2] = [[0; NP]; 2]; // distinct lines per transaction and phase: host, guest
static mut GUEST: (usize, usize) = (0, 0);
static mut GL: Vec<[u32; NP]> = Vec::new();
static mut GC: Vec<u32> = Vec::new();
static mut OTHER: u64 = 0;
static mut LISTS: [Vec<usize>; NP] = [const { Vec::new() }; NP];
pub static mut FETCH: bool = false;
static mut NEAR: bool = false;

unsafe extern "C" fn on_step(_s: i32, _i: *mut libc::siginfo_t, uc: *mut libc::c_void) {
    unsafe {
        let g = &(*(uc as *const libc::ucontext_t)).uc_mcontext.gregs;
        let ip = g[libc::REG_RIP as usize] as usize;
        STEPS[PH] += 1;
        if ip >= GUEST.0 && ip < GUEST.1 {
            let k = (ip - GUEST.0) >> 6;
            if GL[k][PH] != TX { GL[k][PH] = TX; DIST[1][PH] += 1; GC[k] += 1; }
            return;
        }
        for m in MODS.iter() {
            if ip >= m.lo && ip < m.hi {
                let k = m.first + ((ip - m.lo) >> 6);
                if LAST[k][PH] != TX { LAST[k][PH] = TX; CNT[k][PH] += 1; DIST[0][PH] += 1; }
                return;
            }
        }
        OTHER += 1;
    }
}
fn modules() {
    unsafe {
        if !MODS.is_empty() { return; }
        let t = crate::prof::maps();
        let exe = std::fs::read_link("/proc/self/exe").unwrap().to_string_lossy().into_owned();
        for l in t.lines() {
            let q: Vec<&str> = l.split_whitespace().collect();
            if q.len() < 6 { continue; }
            let name = q[5];
            if !(name == exe || name.contains("/libc.so")) { continue; }
            let (a, b) = q[0].split_once('-').unwrap();
            let (a, b, off) = (usize::from_str_radix(a, 16).unwrap(), usize::from_str_radix(b, 16).unwrap(), usize::from_str_radix(q[2], 16).unwrap());
            if let Some(m) = MODS.iter_mut().find(|m| m.name == name) { if q[1].contains('x') { if m.lo == 0 { m.lo = a; } m.hi = b; } }
            else { assert_eq!(off, 0); MODS.push(Mod { name: name.into(), base: a, lo: if q[1].contains('x') { a } else { 0 }, hi: if q[1].contains('x') { b } else { 0 }, first: 0 }); }
        }
        MODS.sort_by_key(|m| m.name != exe);
    }
}
/// once, after all programs are compiled
pub fn start(guest: (usize, usize)) {
    unsafe {
        if let Ok(v) = std::env::var("RS_STEP") {
            EVERY = v.parse().unwrap();
            SEEN = std::env::var("RS_STEPO").map_or(0, |v| v.parse().unwrap());
            FROM = std::env::var("RS_STEPF").map_or(1, |v| v.parse().unwrap());
            modules();
            let mut n = 0;
            for m in MODS.iter_mut() { assert_eq!(m.lo & 63, 0); m.first = n; n += (m.hi - m.lo + 63) >> 6; }
            LAST = vec![[0; NP]; n];
            CNT = vec![[0; NP]; n];
            GUEST = guest;
            GL = vec![[0; NP]; (guest.1 - guest.0 + 63) >> 6];
            GC = vec![0; (guest.1 - guest.0 + 63) >> 6];
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_step as usize;
            sa.sa_flags = libc::SA_SIGINFO | libc::SA_NODEFER;
            assert_eq!(libc::sigaction(libc::SIGTRAP, &sa, std::ptr::null_mut()), 0);
        }
        if let Ok(f) = std::env::var("RS_LINES") {
            modules();
            for l in std::fs::read_to_string(f).unwrap().lines() {
                let v: Vec<usize> = l.split(' ').map(|x| x.parse().unwrap()).collect();
                LISTS[v[0]].push(MODS[v[1]].base + v[2] * 64);
            }
            NEAR = std::env::var("RS_NEAR").is_ok();
            FETCH = true;
            eprintln!("LINES {:?}", LISTS.iter().map(|l| l.len()).collect::<Vec<_>>());
        }
    }
}
#[inline(always)]
pub fn phase(k: usize) {
    unsafe {
        if FETCH { fetch(k); }
        if EVERY != 0 { step(k); }
    }
}
#[inline(never)]
unsafe fn fetch(k: usize) {
    unsafe {
        if NEAR { for a in LISTS[k].iter() { _mm_prefetch::<_MM_HINT_T0>(*a as *const i8); } } else { for a in LISTS[k].iter() { _mm_prefetch::<_MM_HINT_T1>(*a as *const i8); } }
    }
}
/// k = 1 begins a transaction, 0 ends it
#[inline(never)]
unsafe fn step(k: usize) {
    unsafe {
        if k == FROM {
            SEEN += 1;
            if SEEN % EVERY == 0 { TX += 1; PH = k; LIVE = true; std::arch::asm!("pushfq", "or qword ptr [rsp], 256", "popfq"); }
        } else if LIVE {
            if k == 0 { std::arch::asm!("pushfq", "and qword ptr [rsp], -257", "popfq"); LIVE = false; }
            PH = k;
        }
    }
}
pub fn finish() {
    use std::io::Write;
    unsafe {
        if EVERY == 0 { return; }
        let dir = std::env::var("TMPDIR").unwrap();
        let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/rsprof.step")).unwrap());
        writeln!(f, "tx {TX} steps {STEPS:?} host {:?} guest {:?} other {OTHER}", DIST[0], DIST[1]).unwrap();
        for (i, m) in MODS.iter().enumerate() {
            writeln!(f, "module {i} {} {}", m.name, (m.lo - m.base) >> 6).unwrap();
            for k in 0..(m.hi - m.lo + 63) >> 6 {
                let c = CNT[m.first + k];
                if c != [0; NP] { writeln!(f, "{i} {} {}", ((m.lo - m.base) >> 6) + k, c.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" ")).unwrap(); }
            }
        }
    }
}
