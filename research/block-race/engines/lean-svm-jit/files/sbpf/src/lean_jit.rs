//! Adapter: lean-svm-jit (aeyakovenko/lean-svm-jit, commit ec0f91e, crate `lean-svm-jit` without
//! default features) as the engine behind solana-sbpf.
//!
//! The engine itself is unchanged. This file does what its comments ask of a host:
//! - system calls are resolved to host addresses at compile time and called directly;
//! - rodata, stack and heap go into `fixed_regions`, the regions of the input area into the two
//!   tables of cached regions (`tlb` for 64 KiB and more, `small_tlb` for the rest);
//! - the tables follow the `MemoryMapping`, which counts its changes: nothing to do after a system
//!   call that changed no region, otherwise only the changed regions are looked at;
//! - a miss (`CB_KIND_RESOLVE_ADDR`) asks the mapping, including its access violation handler
//!   (copy on write, growth), and caches the region; a fault is repeated with the exact access
//!   (`CB_KIND_SLOW_MEM`) to get the exact error;
//! - contexts are pooled, only what was used is cleared.
#![allow(missing_docs, clippy::all)]

use crate::{
    ebpf,
    elf::Executable,
    error::{EbpfError, ProgramResult, StableResult},
    memory_region::{AccessType, MemoryMapping, MemoryRegion},
    program::{BuiltinFunction, JitProgram, SBPFVersion},
    vm::{ContextObject, EbpfVm},
};
use lean_svm_jit::{
    jit::JitCallFrame,
    sbpf::Version,
    sbpf_jit::{
        small_tlb_bucket, tlb_bucket, SbpfCompileConfig, SbpfCompiledProgram, SbpfExitCode,
        SbpfJitContext, TlbEntry, CB_KIND_RESOLVE_ADDR, CB_KIND_SYSCALL,
    },
};
use std::{
    cell::UnsafeCell,
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        Arc, Mutex, OnceLock, Weak,
    },
};

/// Which engine compiles and runs the programs
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Backend {
    /// solana-sbpf's own JIT
    Agave,
    /// lean-svm-jit, whole program before the first run
    Lean,
    /// lean-svm-jit, blocks at their first execution
    LeanLazy,
}

/// `SBPF_JIT_BACKEND` = agave (default), lean, lean-lazy. The name is the one of the rival's authors.
pub fn backend() -> Backend {
    static B: OnceLock<Backend> = OnceLock::new();
    *B.get_or_init(|| match std::env::var("SBPF_JIT_BACKEND").as_deref() {
        Err(_) | Ok("agave") => Backend::Agave,
        Ok("lean") => Backend::Lean,
        Ok("lean-lazy") => Backend::LeanLazy,
        Ok(x) => panic!("SBPF_JIT_BACKEND={x}"),
    })
}

// ---- counters ----
const RUNS: usize = 0; // program runs in the rival engine
const DETOURS: usize = 1; // program runs in Agave's JIT although the rival was asked for
const SYSCALLS: usize = 2;
const RESOLVES: usize = 3; // misses in the tables
const FAULTS: usize = 4; // exact repetition of an access
const SYNCS: usize = 5; // tables filled from the whole mapping (one per run and after big changes)
const PATCHES: usize = 6; // single regions patched after a system call
const PROGRAMS: usize = 7;
const REFUSED: usize = 8; // programs that the rival does not get or does not compile
const CODE: usize = 9; // bytes of machine code
const HOT: usize = 10; // of these: before the cold part
const TEXT: usize = 11; // bytes of sBPF code
const COMPILE_NS: usize = 12; // sum over all threads
const STORES: usize = 13; // resolves for a store
const UNCHANGED: usize = 14; // system calls after which no region had changed
const OTHERWISE: usize = 15; // places where the engine stops and solana-sbpf goes on, see [outside]
const AGAIN: usize = 16; // programs that were there from the first pass or an equal program
static N: [AtomicU64; 17] = [const { AtomicU64::new(0) }; 17];

/// one thread runs programs, so load and store are enough
#[inline(always)]
fn bump(i: usize) {
    N[i].store(N[i].load(Relaxed).wrapping_add(1), Relaxed);
}

/// all compiled programs, for the report and the profile
static ALL: Mutex<Vec<(u64, Weak<JitProgram>)>> = Mutex::new(Vec::new());
pub(crate) fn register(program: &Arc<JitProgram>, text: &[u8]) {
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    all.push((crate::prof::key(text), Arc::downgrade(program)));
}
/// places of the machine code for the profile: `anchors` = [key of the program], `pcs`/`ops` = offset
/// of a block and its first sBPF instruction (rival) or offset of every instruction (Agave)
pub(crate) fn maps() -> Vec<crate::prof::Map> {
    let mut out = Vec::new();
    for (key, program) in ALL.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let Some(program) = program.upgrade() else { continue };
        let mut m = crate::prof::Map { base: 0, len: 0, first: 0, tail: 0, anchors: vec![*key as usize], pcs: vec![], ops: vec![] };
        let code = if let Some(lean) = &program.lean {
            m.tail = lean.hot_code_length();
            for &(offset, pc, insns) in lean.debug_block_entries() {
                m.pcs.push(offset);
                m.ops.push((pc as u64 | (insns as u64) << 32).to_le_bytes());
            }
            lean.machine_code_bytes()
        } else {
            m.pcs = program.pc_section().to_vec();
            m.tail = program.text_section().len();
            program.text_section()
        };
        m.first = m.pcs.iter().map(|x| *x as usize & 0x7fff_ffff).min().unwrap_or(0);
        m.base = code.as_ptr() as usize;
        m.len = code.len();
        out.push(m);
    }
    out
}

/// for the `CEIL` line of the harness
pub fn report() -> String {
    per_write();
    if TRACE {
        trace::finish();
    }
    let n: Vec<u64> = N.iter().map(|x| x.load(Relaxed)).collect();
    // of all programs: blocks left because a bounds check for several accesses failed, runs of single
    // blocks outside the compiled unit, lazy batches; machine code now
    let mut slow = [0u64; 3];
    let mut now = 0;
    for (_key, program) in ALL.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        if let Some(lean) = program.upgrade().as_ref().and_then(|p| p.lean.as_ref()) {
            let (a, b, c) = lean.runtime_telemetry();
            slow[0] += a;
            slow[1] += b;
            slow[2] += c;
            now += lean.machine_code_length();
        }
    }
    format!(
        ",\"rival\":{{\"mode\":\"{:?}\",\"runs\":{},\"detours\":{},\"syscalls\":{},\"unchanged\":{},\"resolves\":{},\"stores\":{},\"faults\":{},\"syncs\":{},\"patches\":{},\"otherwise\":{},\"programs\":{},\"again\":{},\"refused\":{},\"code\":{},\"hot\":{},\"text\":{},\"deopts\":{},\"adhoc\":{},\"batches\":{},\"code_now\":{now},\"compile_ms\":{:.1}}}",
        backend(), n[RUNS], n[DETOURS], n[SYSCALLS], n[UNCHANGED], n[RESOLVES], n[STORES], n[FAULTS], n[SYNCS], n[PATCHES], n[OTHERWISE], n[PROGRAMS], n[AGAIN], n[REFUSED], n[CODE], n[HOT], n[TEXT],
        slow[0], slow[1], slow[2], n[COMPILE_NS] as f64 / 1e6
    )
}
/// Diagnosis for both engines, RS_PERPROG=1: time by program without the programs it calls
#[derive(Default)]
struct Per {
    /// address of the `JitProgram` -> (number of runs, cycles)
    sum: std::collections::HashMap<usize, (u64, u64)>,
    /// (address, clock before and after the preparation, cycles of the called programs)
    stack: Vec<(usize, u64, u64, u64)>,
}
static mut PER: Option<Per> = None;
pub(crate) fn per_start() {
    if std::env::var("RS_PERPROG").as_deref() == Ok("1") {
        unsafe { PER = Some(Per::default()) };
    }
}
#[allow(static_mut_refs)]
#[inline(always)]
pub(crate) fn begin(program: *const JitProgram) {
    if let Some(per) = unsafe { &mut PER } {
        let t = unsafe { std::arch::x86_64::_rdtsc() };
        per.sum.entry(program as usize).or_default().0 += 1;
        per.stack.push((program as usize, t, unsafe { std::arch::x86_64::_rdtsc() }, 0));
    }
}
#[allow(static_mut_refs)]
#[inline(always)]
pub(crate) fn end() {
    if TRACE {
        trace::end();
    }
    if let Some(per) = unsafe { &mut PER } {
        let t = unsafe { std::arch::x86_64::_rdtsc() };
        let Some((program, before, start, inner)) = per.stack.pop() else { return };
        per.sum.get_mut(&program).unwrap().1 += t - start - inner;
        if let Some(caller) = per.stack.last_mut() {
            caller.3 += unsafe { std::arch::x86_64::_rdtsc() } - before;
        }
    }
}
#[allow(static_mut_refs)]
fn per_write() {
    if let Some(per) = unsafe { &PER } {
        let mut out = String::new();
        for (key, program) in ALL.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            if let Some(&(runs, cycles)) = per.sum.get(&(program.as_ptr() as usize)) {
                out += &format!("{key:016x} {runs} {cycles}\n");
            }
        }
        std::fs::write(std::env::var("TMPDIR").unwrap() + "/rsprof.perprog", out).unwrap();
    }
}
/// time and size of a compilation, both engines
pub(crate) fn compiled(ns: u64, code: usize, hot: usize, text: usize) {
    N[PROGRAMS].fetch_add(1, Relaxed);
    N[COMPILE_NS].fetch_add(ns, Relaxed);
    N[CODE].fetch_add(code as u64, Relaxed);
    N[HOT].fetch_add(hot as u64, Relaxed);
    N[TEXT].fetch_add(text as u64, Relaxed);
}
#[inline(always)]
pub(crate) fn detour(_mapping: &MemoryMapping) {
    bump(DETOURS);
    if TRACE {
        trace::start(_mapping);
    }
}

/// Diagnosis, only in builds with LEAN_TRACE_BUILD in the environment and only for Agave's JIT: every
/// access to the input area goes into the file `LEAN_TRACE`, to try out ways of filling the tables
/// outside the replay.
/// Records of 64 bits: 1 << 62 | n = start of a run, then n times (address, length | writable << 63);
/// 2 << 62 = its end; 3 << 62 | n = region n was replaced, then (length | writable << 63);
/// otherwise address | store << 40.
pub(crate) const TRACE: bool = option_env!("LEAN_TRACE_BUILD").is_some();
pub(crate) mod trace {
    use super::*;
    use std::io::Write;
    static mut OUT: Option<std::io::BufWriter<std::fs::File>> = None;
    static mut DEPTH: u32 = 0;
    #[allow(static_mut_refs)]
    fn put(x: u64) {
        unsafe {
            OUT.get_or_insert_with(|| {
                let file = std::fs::File::create(std::env::var("LEAN_TRACE").unwrap()).unwrap();
                std::io::BufWriter::with_capacity(1 << 20, file)
            })
            .write_all(&x.to_le_bytes())
            .unwrap()
        }
    }
    fn size(region: &MemoryRegion) -> u64 {
        let e = entry(region);
        e.read_len | ((e.write_len != 0) as u64) << 63
    }
    pub(crate) fn start(mapping: &MemoryMapping) {
        unsafe { DEPTH += 1 };
        put(1 << 62 | mapping.get_regions().len() as u64);
        for region in mapping.get_regions() {
            put(region.vm_addr_range().start);
            put(size(region));
        }
    }
    pub(crate) fn end() {
        unsafe {
            if DEPTH != 0 {
                DEPTH -= 1;
                put(2 << 62);
            }
        }
    }
    pub(crate) fn replaced(index: usize, region: &MemoryRegion) {
        if unsafe { DEPTH } != 0 {
            put(3 << 62 | index as u64);
            put(size(region));
        }
    }
    pub(crate) fn access(vm_addr: u64, store: bool) {
        if vm_addr >> 32 >= 4 {
            put(vm_addr & 0xff_ffff_ffff | (store as u64) << 40);
        }
    }
    #[allow(static_mut_refs)]
    pub(crate) fn finish() {
        unsafe {
            if let Some(out) = &mut OUT {
                out.flush().unwrap();
            }
        }
    }
}

fn version(version: SBPFVersion) -> Option<Version> {
    Some(match version {
        SBPFVersion::V0 => Version::V0,
        SBPFVersion::V1 => Version::V1,
        SBPFVersion::V2 => Version::V2,
        SBPFVersion::V3 => Version::V3,
        SBPFVersion::V4 => Version::V4,
        #[allow(unreachable_patterns)]
        _ => return None,
    })
}

/// The harness replays the blocks twice (RS_TWICE): what the first pass compiled stays, as in a node that
/// goes on. Key = everything that the machine code depends on.
static KEPT: Mutex<Vec<([u64; 6], Arc<SbpfCompiledProgram>)>> = Mutex::new(Vec::new());
/// Between the two passes: all counters start again
pub fn again() {
    for n in &N {
        n.store(0, Relaxed);
    }
    for (_, program) in KEPT.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        program.reset_runtime_telemetry();
    }
}

/// Compile for the rival engine; `None` = Agave's JIT has to do it
pub(crate) fn compile<C: ContextObject>(
    executable: &Executable<C>,
) -> Option<Arc<SbpfCompiledProgram>> {
    if std::env::var_os("RS_TWICE").is_none() {
        return compile_new(executable).map(Arc::new);
    }
    let (text_vaddr, text) = executable.get_text_bytes();
    let mut functions = 0u64;
    for (hash, (_name, pc)) in executable.get_function_registry().iter() {
        // in any order: the table is a hash map with a random start
        let x = ((hash as u64) << 32 ^ pc as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        functions = functions.wrapping_add(x ^ x >> 29);
    }
    let key = [
        crate::prof::key(text),
        text.len() as u64,
        text_vaddr,
        executable.get_entrypoint_instruction_offset() as u64,
        executable.get_sbpf_version() as u64,
        functions,
    ];
    let find = || {
        let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        kept.iter().find(|x| x.0 == key).map(|x| x.1.clone())
    };
    if let Some(program) = find() {
        N[AGAIN].fetch_add(1, Relaxed);
        return Some(program);
    }
    let program = Arc::new(compile_new(executable)?);
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).push((key, program.clone()));
    Some(program)
}
/// `LEAN_DEPTH_EXTRA=1`, for one experiment only: with room for more than 64 frames the engine keeps no
/// tagged frames, so eager mode returns to its compiled code after one single block. The limit of the
/// call depth is then not the one of Agave.
fn depth_extra() -> usize {
    static X: OnceLock<usize> = OnceLock::new();
    *X.get_or_init(|| std::env::var("LEAN_DEPTH_EXTRA").map_or(0, |v| v.parse().unwrap()))
}
fn compile_new<C: ContextObject>(executable: &Executable<C>) -> Option<SbpfCompiledProgram> {
    let mode = backend();
    if mode == Backend::Agave {
        return None;
    }
    fill_start();
    let config = executable.get_config();
    let Some(version) = version(executable.get_sbpf_version()) else {
        N[REFUSED].fetch_add(1, Relaxed);
        return None;
    };
    // The engine has no gaps between stack frames, and room for 64 frames in its context.
    if config.enable_stack_frame_gaps && executable.get_sbpf_version().stack_frame_gaps()
        || config.max_call_depth > 64
    {
        N[REFUSED].fetch_add(1, Relaxed);
        return None;
    }
    let (text_vaddr, text) = executable.get_text_bytes();
    let result = SbpfCompiledProgram::compile_borrowed_with_resolved_syscalls(
        SbpfCompileConfig {
            version,
            text_vaddr,
            max_call_depth: config.max_call_depth + depth_extra(),
            stack_frame_size: config.stack_frame_size,
            validate_on_compile: false,
        },
        text,
        executable.get_entrypoint_instruction_offset(),
        mode == Backend::LeanLazy,
        &|hash| syscall_address(executable, hash),
        &|hash| internal_function(executable, hash),
    );
    match result {
        Ok(program) => Some(program),
        Err(error) => {
            eprintln!("LEAN refused a program of {} bytes: {error:?}", text.len());
            N[REFUSED].fetch_add(1, Relaxed);
            None
        }
    }
}
#[inline(always)]
fn syscall_address<C: ContextObject>(executable: &Executable<C>, hash: u32) -> Option<u64> {
    executable
        .get_loader()
        .get_function_registry()
        .lookup_by_key(hash)
        .map(|(_name, (function, _codegen))| function as usize as u64)
}
#[inline(always)]
fn internal_function<C: ContextObject>(executable: &Executable<C>, hash: u32) -> Option<usize> {
    executable
        .get_function_registry()
        .lookup_by_key(hash)
        .map(|(_name, pc)| pc)
}

/// The state of a run. The context is the first field: the pointer that a callback gets is also the
/// pointer to this.
#[repr(C)]
struct Host {
    ctx: SbpfJitContext,
    /// `EbpfVm<C>` of the run
    vm: *mut u8,
    /// `MemoryMapping::changes` that the tables correspond to
    seen: u64,
    /// buckets of `ctx.tlb` and of `ctx.small_tlb` that are in use
    used: [u64; 2],
    /// address of the miss that led to an entry of `ctx.tlb`
    at: [u64; 64],
}

/// Never hit. In the first table the engine leaves the lookup two instructions earlier if the address
/// is below the start of the entry, therefore the highest address.
const NONE: TlbEntry = TlbEntry {
    vaddr: u64::MAX,
    read_len: 0,
    write_len: 0,
    host_ptr: 0,
};

/// How the two tables of cached regions are filled. The rule in the authors' model of direct mapping
/// (AgaveDirectMapProofs.lean): a region of 64 KiB and more goes into the first table, a smaller one into
/// the second one, in the bucket of its start, and of two with the same bucket the longer one stays; a miss
/// does the same with the bucket of the address and always takes it. That is `LEAN_FILL=0/0/0/0/0`; with
/// the last digit 1 a miss fills both tables, as in the authors' test host. The default goes further,
/// because the regions of a transaction compete for 64 buckets:
#[derive(Clone, Copy)]
struct Fill {
    /// steps of 128 bytes (= one bucket of the second table) after the start of a small region that get
    /// an entry at the start of a run, if the bucket is free
    start: u64,
    /// the same after the address of a miss
    ahead: u64,
    /// the longest small region of a MiB without a large region goes into the first table
    longest: bool,
    /// of two small regions with the same bucket the first one stays
    earlier: bool,
    /// a miss in a small region: 0 = second table; 1 = both tables; 2 = first table, and the small region
    /// that was there goes into the second one, into the bucket of the address of its miss
    miss: u64,
}
static mut FILL: Fill = Fill {
    start: 64,
    ahead: 0,
    longest: true,
    earlier: true,
    miss: 1,
};
const LARGE: u64 = 65536;
/// `LEAN_ADAPTER=authors`: the runs go through the adapter of the engine's authors instead of this one
static mut AUTHORS: bool = false;
fn fill_start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        unsafe { AUTHORS = std::env::var("LEAN_ADAPTER").as_deref() == Ok("authors") };
        if let Ok(v) = std::env::var("LEAN_FILL") {
            let v: Vec<u64> = v.split('/').map(|x| x.parse().unwrap()).collect();
            let fill = Fill {
                start: v[0],
                ahead: v[1],
                longest: v[2] != 0,
                earlier: v[3] != 0,
                miss: v[4],
            };
            unsafe { FILL = fill };
        }
    });
}

#[inline(always)]
fn entry(region: &MemoryRegion) -> TlbEntry {
    let host = region.host_buffer();
    let len = host.len() as u64;
    TlbEntry {
        vaddr: region.vm_addr_range().start,
        read_len: len,
        write_len: if host.is_mutable() { len } else { 0 },
        host_ptr: host.ptr().cast::<u8>() as u64,
    }
}

impl Host {
    #[inline(always)]
    fn first(&mut self, e: TlbEntry, vm_addr: u64) {
        let b = tlb_bucket(vm_addr);
        self.ctx.tlb[b] = e;
        self.used[0] |= 1 << b;
    }
    #[inline(always)]
    fn second(&mut self, e: TlbEntry, vm_addr: u64) {
        let b = small_tlb_bucket(vm_addr);
        self.ctx.small_tlb[b] = e;
        self.used[1] |= 1 << b;
    }
    /// After a miss at this address
    #[inline(always)]
    fn missed(&mut self, e: TlbEntry, vm_addr: u64) {
        if e.read_len >= LARGE {
            return self.first(e, vm_addr);
        }
        let fill = unsafe { FILL };
        if fill.miss == 2 {
            let b = tlb_bucket(vm_addr);
            let old = self.ctx.tlb[b];
            if old.read_len != 0 && old.read_len < LARGE {
                self.second(old, self.at[b]);
            }
            self.at[b] = vm_addr;
            return self.first(e, vm_addr);
        }
        if fill.miss == 1 {
            self.first(e, vm_addr);
        }
        self.second(e, vm_addr);
        self.ahead(e, vm_addr, fill.ahead);
    }
    /// Entries of the second table for the `steps` buckets after the one of `from`
    #[inline(always)]
    fn ahead(&mut self, e: TlbEntry, from: u64, steps: u64) {
        let end = e.vaddr + e.read_len;
        let mut a = (from & !127) + 128;
        for _ in 0..steps {
            if a >= end {
                break;
            }
            if self.used[1] >> small_tlb_bucket(a) & 1 == 0 {
                self.second(e, a);
            }
            a += 128;
        }
    }
    /// Fill all tables from the mapping
    fn sync(&mut self, mapping: &MemoryMapping) {
        bump(SYNCS);
        let mut bits = self.used[0];
        while bits != 0 {
            self.ctx.tlb[bits.trailing_zeros() as usize] = NONE;
            bits &= bits - 1;
        }
        let mut bits = self.used[1];
        while bits != 0 {
            self.ctx.small_tlb[bits.trailing_zeros() as usize] = NONE;
            bits &= bits - 1;
        }
        self.used = [0; 2];
        self.ctx.fixed_regions = [NONE; 4];
        let fill = unsafe { FILL };
        for region in mapping.get_regions() {
            let e = entry(region);
            if e.read_len == 0 || region.gap_size() != 0 {
                continue;
            }
            let slot = (e.vaddr >> 32) as usize;
            if slot < 4 {
                if self.ctx.fixed_regions[slot].read_len == 0 {
                    self.ctx.fixed_regions[slot] = e;
                    continue;
                }
                // a second region in these 4 GiB is looked up like the ones of the input area
            }
            // two regions with the same bucket: the longer one stays
            if e.read_len >= LARGE {
                if e.read_len >= self.ctx.tlb[tlb_bucket(e.vaddr)].read_len {
                    self.first(e, e.vaddr);
                }
            } else {
                let there = self.ctx.small_tlb[small_tlb_bucket(e.vaddr)].read_len;
                if there == 0 || !fill.earlier && e.read_len >= there {
                    self.second(e, e.vaddr);
                }
            }
        }
        if fill.start != 0 || fill.longest {
            for region in mapping.get_regions() {
                let e = entry(region);
                if e.vaddr >> 32 < 4 || e.read_len == 0 || e.read_len >= LARGE || region.gap_size() != 0 {
                    continue;
                }
                self.ahead(e, e.vaddr, fill.start);
                let b = tlb_bucket(e.vaddr);
                if fill.longest && e.read_len > self.ctx.tlb[b].read_len {
                    self.first(e, e.vaddr);
                    self.at[b] = e.vaddr;
                }
            }
        }
        self.seen = mapping.changes;
    }
    /// The same during a run: the engine derives further tables from `fixed_regions`, by itself only at
    /// the start of a run
    fn sync_all(&mut self, mapping: &MemoryMapping) {
        self.sync(mapping);
        self.ctx.sync_fixed_fast();
    }
    /// Regions were changed since the tables were filled
    #[cold]
    #[inline(never)]
    fn follow(&mut self, mapping: &MemoryMapping) {
        let n = mapping.changes.wrapping_sub(self.seen);
        if n > MemoryMapping::LOG as u64 {
            return self.sync_all(mapping);
        }
        for k in 0..n {
            let index = mapping.log[(self.seen.wrapping_add(k) % MemoryMapping::LOG as u64) as usize];
            let Some(region) = mapping.get_regions().get(index as usize) else {
                return self.sync_all(mapping);
            };
            let mut e = entry(region);
            if e.vaddr >> 32 < 4 {
                return self.sync_all(mapping);
            }
            bump(PATCHES);
            let vaddr = e.vaddr;
            if e.read_len == 0 {
                e = NONE;
            }
            let mut bits = self.used[0];
            while bits != 0 {
                let b = bits.trailing_zeros() as usize;
                if self.ctx.tlb[b].vaddr == vaddr {
                    self.ctx.tlb[b] = e;
                }
                bits &= bits - 1;
            }
            let mut bits = self.used[1];
            while bits != 0 {
                let b = bits.trailing_zeros() as usize;
                if self.ctx.small_tlb[b].vaddr == vaddr {
                    self.ctx.small_tlb[b] = e;
                }
                bits &= bits - 1;
            }
        }
        self.seen = mapping.changes;
    }
}

thread_local! {
    static POOL: UnsafeCell<Vec<Box<Host>>> = const { UnsafeCell::new(Vec::new()) };
}
fn take() -> Box<Host> {
    let pooled = POOL.with(|p| unsafe { (*p.get()).pop() });
    pooled.unwrap_or_else(|| {
        let mut host = Box::new(Host {
            ctx: SbpfJitContext::default(),
            vm: std::ptr::null_mut(),
            seen: 0,
            used: [0; 2],
            at: [0; 64],
        });
        host.ctx.tlb.fill(NONE);
        host.ctx.small_tlb.fill(NONE);
        host
    })
}

#[inline(never)]
fn by_authors<C: ContextObject>(
    program: &SbpfCompiledProgram,
    executable: &Executable<C>,
    vm: &mut EbpfVm<C>,
) {
    use crate::lean_authors::{last_slow_mem_calls, of};
    let registers = vm.registers;
    of(program).invoke(executable, vm, registers);
    N[RESOLVES].fetch_add(last_slow_mem_calls(), Relaxed);
}

/// Run a program that [compile] accepted. Contract as in `JitProgram::invoke`.
pub(crate) fn invoke<C: ContextObject>(
    program: &SbpfCompiledProgram,
    executable: &Executable<C>,
    vm: &mut EbpfVm<C>,
) {
    bump(RUNS);
    if unsafe { AUTHORS } {
        return by_authors(program, executable, vm);
    }
    let mut host = take();
    host.sync(unsafe { vm.memory_mapping.as_ref() });
    host.vm = (&raw mut *vm).cast();
    let ctx = &mut host.ctx;
    ctx.cu_remaining = vm.previous_instruction_meter as i64;
    ctx.exit_code = SbpfExitCode::Ok as u32;
    ctx.call_depth = 0;
    ctx.regs.copy_from_slice(&vm.registers[..11]);
    let stack = ctx.fixed_regions[2];
    let config = executable.get_config();
    ctx.stack_bias = if stack.vaddr == ebpf::MM_STACK_START
        && stack.write_len >= config.stack_size() as u64
    {
        stack.host_ptr.wrapping_sub(ebpf::MM_STACK_START)
    } else {
        0
    };
    let (_vaddr, text) = executable.get_text_bytes();
    let mut pc = vm.registers[11] as usize;
    let code = loop {
        let result = unsafe {
            program.run_with_text_resolved_syscalls(
                ctx,
                pc,
                text,
                &|hash| syscall_address(executable, hash),
                &|hash| internal_function(executable, hash),
                callback::<C>,
            )
        };
        let code = result.unwrap_or_else(|trap| panic!("lean-svm-jit: hardware trap {trap:?}"));
        if code != SbpfExitCode::CallOutsideTextSegment {
            break code;
        }
        match outside(ctx, executable) {
            Ok(target) => pc = target,
            Err(code) => break code,
        }
    };
    vm.registers[11] = ctx.next_pc;
    let remaining = ctx.cu_remaining.max(0) as u64;
    vm.due_insn_count = vm.previous_instruction_meter.saturating_sub(remaining);
    if code == SbpfExitCode::Ok {
        vm.program_result = ProgramResult::Ok(ctx.regs[0]);
    } else {
        failed(ctx, code, vm);
    }
    POOL.with(|p| unsafe { (*p.get()).push(host) });
}

/// The engine has stopped with `CallOutsideTextSegment`. In two cases solana-sbpf does something else:
/// - it rounds the target of a `callx` down to a whole instruction and calls it;
/// - in the second half of an `lddw` (target of a `callx` or entrypoint) it arrives, and there it stops
///   with `UnsupportedInstruction` (operation code 0, which the verifier accepts nowhere else).
/// Returns the instruction to go on with or the final result.
#[cold]
#[inline(never)]
fn outside<C: ContextObject>(
    ctx: &mut SbpfJitContext,
    executable: &Executable<C>,
) -> Result<usize, SbpfExitCode> {
    let (text_vaddr, text) = executable.get_text_bytes();
    let config = executable.get_config();
    let version = version(executable.get_sbpf_version()).unwrap();
    let pc = ctx.next_pc as usize;
    let insn = &text[pc * 8..pc * 8 + 8];
    let mut target = pc;
    if insn[0] == ebpf::CALL_REG {
        let register = if version.callx_uses_src() {
            insn[1] >> 4
        } else if version.callx_uses_dst() {
            insn[1] & 15
        } else {
            insn[4]
        };
        target = (ctx.regs[register as usize].wrapping_sub(text_vaddr) / 8) as usize;
        if target >= text.len() / 8 {
            return Err(SbpfExitCode::CallOutsideTextSegment);
        }
        bump(OTHERWISE);
        let depth = ctx.call_depth as usize;
        ctx.call_depth += 1;
        if ctx.call_depth as usize == config.max_call_depth {
            return Err(SbpfExitCode::CallDepthExceeded);
        }
        ctx.frames[depth] = JitCallFrame {
            saved_r6: ctx.regs[6],
            saved_r7: ctx.regs[7],
            saved_r8: ctx.regs[8],
            saved_r9: ctx.regs[9],
            saved_r10: ctx.regs[10],
            return_pc: pc as u64 + 1,
        };
        if !version.manual_stack_frame_bump() {
            ctx.regs[10] = ctx.regs[10].wrapping_add(config.stack_frame_size as u64);
        }
    } else {
        bump(OTHERWISE);
    }
    if text[target * 8] != 0 {
        return Ok(target);
    }
    ctx.next_pc = target as u64;
    if ctx.cu_remaining <= 0 {
        return Err(SbpfExitCode::OutOfCompute);
    }
    ctx.cu_remaining -= 1;
    Err(SbpfExitCode::UnsupportedInstruction)
}

#[cold]
#[inline(never)]
fn failed<C: ContextObject>(ctx: &SbpfJitContext, code: SbpfExitCode, vm: &mut EbpfVm<C>) {
    vm.call_depth = ctx.call_depth as u64;
    vm.program_result = ProgramResult::Err(match code {
        SbpfExitCode::OutOfCompute => {
            vm.due_insn_count = vm.previous_instruction_meter;
            EbpfError::ExceededMaxInstructions
        }
        SbpfExitCode::DivideByZero => EbpfError::DivideByZero,
        SbpfExitCode::DivideOverflow => EbpfError::DivideOverflow,
        SbpfExitCode::CallDepthExceeded => EbpfError::CallDepthExceeded,
        SbpfExitCode::CallOutsideTextSegment => EbpfError::CallOutsideTextSegment,
        SbpfExitCode::ExecutionOverrun => EbpfError::ExecutionOverrun,
        SbpfExitCode::UnsupportedInstruction => EbpfError::UnsupportedInstruction,
        SbpfExitCode::InvalidInstruction => EbpfError::InvalidInstruction,
        // set by the callback
        SbpfExitCode::SyscallError => {
            debug_assert!(vm.program_result.is_err());
            return;
        }
        SbpfExitCode::AccessViolation => {
            debug_assert!(vm.program_result.is_err());
            // solana-sbpf settles the account before the second attempt of an access
            let due_insn_count = vm.due_insn_count;
            vm.context().consume(due_insn_count);
            vm.previous_instruction_meter = vm.context().get_remaining();
            vm.due_insn_count = 0;
            return;
        }
        other => panic!("lean-svm-jit: exit code {other:?}"),
    });
}

/// The engine calls this with the pointer to the context, which is the pointer to [Host]
unsafe extern "C" fn callback<C: ContextObject>(host: u64) -> u32 {
    let host = &mut *(host as *mut Host);
    let vm = &mut *host.vm.cast::<EbpfVm<'_, C>>();
    if host.ctx.cb_kind == CB_KIND_SYSCALL as u32 {
        bump(SYSCALLS);
        let function = std::mem::transmute::<usize, BuiltinFunction<C>>(host.ctx.syscall_or_op as usize);
        let regs = &host.ctx.regs;
        vm.due_insn_count = vm
            .previous_instruction_meter
            .wrapping_sub(host.ctx.cu_remaining as u64);
        function(vm.encrypted_host_address(), regs[1], regs[2], regs[3], regs[4], regs[5]);
        host.ctx.cu_remaining = vm.previous_instruction_meter as i64;
        let ProgramResult::Ok(value) = vm.program_result else {
            host.ctx.exit_code = SbpfExitCode::SyscallError as u32;
            return 1;
        };
        host.ctx.regs[0] = value;
        let mapping = vm.memory_mapping.as_ref();
        if mapping.changes != host.seen {
            host.follow(mapping);
        } else {
            bump(UNCHANGED);
        }
        return 0;
    }
    let mapping = vm.memory_mapping.as_mut();
    if host.ctx.cb_kind == CB_KIND_RESOLVE_ADDR as u32 {
        // a miss in the tables, usually nothing else
        let vm_addr = host.ctx.slow_mem_addr;
        let op = host.ctx.syscall_or_op;
        if let Some((_index, region)) = mapping.find_region(vm_addr) {
            let e = entry(region);
            let store = op >> 8 & 1 != 0;
            let len = if store { e.write_len } else { e.read_len };
            // the region starts at or below the address
            if (vm_addr - e.vaddr).saturating_add(op & 0xff) <= len && region.gap_size() == 0 {
                bump(RESOLVES);
                if store {
                    bump(STORES);
                }
                host.missed(e, vm_addr);
                host.ctx.slow_mem_val = e.host_ptr + (vm_addr - e.vaddr);
                return 0;
            }
        }
    }
    memory(host, mapping, &mut vm.program_result)
}

/// Copy on write, growing accounts, faults
#[cold]
#[inline(never)]
unsafe fn memory(host: &mut Host, mapping: &mut MemoryMapping, result: &mut ProgramResult) -> u32 {
    let vm_addr = host.ctx.slow_mem_addr;
    let op = host.ctx.syscall_or_op;
    let len = op & 0xff;
    let access = if op >> 8 & 1 != 0 {
        AccessType::Store
    } else {
        AccessType::Load
    };
    let resolve = host.ctx.cb_kind == CB_KIND_RESOLVE_ADDR as u32;
    bump(if resolve { RESOLVES } else { FAULTS });
    if access == AccessType::Store {
        bump(STORES);
    }
    let found = mapping.map_with_access_violation_handler(access, vm_addr, len);
    if mapping.changes != host.seen {
        host.follow(mapping);
    }
    let pointer = match found {
        StableResult::Ok(buffer) => buffer.ptr().cast::<u8>(),
        StableResult::Err(error) => {
            // A failed resolve is repeated by the engine as an exact access.
            host.ctx.exit_code = if resolve {
                SbpfExitCode::ResolveMemFault as u32
            } else {
                *result = ProgramResult::Err(error);
                SbpfExitCode::AccessViolation as u32
            };
            return 1;
        }
    };
    if let Some((_index, region)) = mapping.find_region(vm_addr) {
        if region.gap_size() == 0 {
            host.missed(entry(region), vm_addr);
        }
    }
    if resolve {
        host.ctx.slow_mem_val = pointer as u64;
    } else if access == AccessType::Store {
        let bytes = host.ctx.slow_mem_val.to_le_bytes();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer.cast_mut(), len as usize);
    } else {
        let mut bytes = [0u8; 8];
        std::ptr::copy_nonoverlapping(pointer, bytes.as_mut_ptr(), len as usize);
        host.ctx.slow_mem_val = u64::from_le_bytes(bytes);
    }
    0
}
