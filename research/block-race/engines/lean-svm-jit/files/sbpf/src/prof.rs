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
    const SIZE: usize = 1 << 30;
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
pub static mut HW: [u64; 2] = [u64::MAX; 2];
pub static mut CHECK: bool = false;
/// bytes of the pooled buffer that have to be cleared, i = 0 stack, 1 heap
pub fn dirty(i: usize, len: usize) -> usize {
    if !opt(LAZYZERO) { return len; }
    unsafe { let h = HW[i]; HW[i] = u64::MAX; count(56 + i, h.min(len as u64)); (h as usize).min(len) }
}
pub static mut TR: Vec<u64> = Vec::new();

pub static mut OPT: u32 = 0;
pub static mut PROF: bool = false;
pub static mut COUNT: bool = false;
pub static mut STATE: usize = 0;
/// no samples during the warm-up of the harness (RS_WARM)
pub static mut OFF: bool = false;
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
        PROF = num("RS_PROF") != 0;
        COUNT = num("RS_COUNT") != 0;
        CHECK = num("RS_CHECK") != 0;
        PREFMAX = num("RS_PREFKB") as usize * 1024;
        PREFALL = num("RS_PREFALL") != 0;
        HALF = num("RS_HALF");
        load_pgo();
        NAMES = vec!["outside", "tx", "guest", "handler"];
        T0 = (_rdtsc(), Some(std::time::Instant::now()));
    }
}
/// switch the accounting state, return the previous one
#[inline(always)]
pub fn switch(new: usize) -> usize {
    unsafe {
        let now = _rdtsc();
        let old = STATE;
        ACC[old] += now.wrapping_sub(LAST);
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
        for i in 4..NAMES.len() {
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
        if DEPTH == 1 { _rdtsc() } else { 0 }
    }
}
#[inline(always)]
pub fn vm_end(t: u64) {
    unsafe {
        DEPTH -= 1;
        if DEPTH == 0 {
            VMCYC += _rdtsc() - t;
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
        if STATE == 0 || OFF || BUF.len() == BUF.capacity() {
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
        BUF.push(Sample { ip, state: STATE as u64 | ((DEPTH != 0) as u64) << 8, st });
    }
}
pub fn sampler_start() {
    crate::lean_jit::per_start();
    unsafe {
        LAST = _rdtsc();
        let period = num("RS_PERIOD");
        if period == 0 {
            return;
        }
        BUF = Vec::with_capacity(400_000);
        for l in std::fs::read_to_string("/proc/self/maps").unwrap().lines() {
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
/// between the two passes of the harness (RS_TWICE)
pub fn again() {
    unsafe {
        ACC = [0; 96];
        CNT = [0; 96];
        C = [0; 64];
        VMCYC = 0;
        VMHALF = 0;
        RUNS = [0; 2];
    }
    crate::lean_jit::again();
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
            let dir = std::env::var("TMPDIR").unwrap();
            if !BUF.is_empty() {
                let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/rsprof.samples")).unwrap());
                for s in BUF.iter() {
                    f.write_all(&s.ip.to_le_bytes()).unwrap();
                    f.write_all(&s.state.to_le_bytes()).unwrap();
                    for v in s.st { f.write_all(&v.to_le_bytes()).unwrap(); }
                }
                let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/rsprof.maps")).unwrap());
                for m in crate::lean_jit::maps().iter() {
                    for v in [m.base as u64, m.len as u64, m.first as u64, m.tail as u64, m.anchors.len() as u64, m.pcs.len() as u64, m.ops.len() as u64] {
                        f.write_all(&v.to_le_bytes()).unwrap();
                    }
                    for v in &m.anchors { f.write_all(&(*v as u64).to_le_bytes()).unwrap(); }
                    for v in &m.pcs { f.write_all(&v.to_le_bytes()).unwrap(); }
                    for v in &m.ops { f.write_all(v).unwrap(); }
                }
                std::fs::copy("/proc/self/maps", format!("{dir}/rsprof.procmaps")).unwrap();
                std::fs::write(format!("{dir}/rsprof.names"), NAMES.join("\n")).unwrap();
            }
        }
        o += &format!(",\"sizes\":{:?}", SIZES);
        o += &format!(",\"vm_half\":{:.3}", ms(VMHALF));
        o += &crate::lean_jit::report();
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
