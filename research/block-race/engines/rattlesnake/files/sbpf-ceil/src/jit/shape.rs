//! PROTOTYPE (unproved): the provable shape. Guest code that only uses labels, direct jumps, conditional jumps,
//! `ret` and plain moves and arithmetic; every service leaves through a full stop. See notes/p1/shape/note.md.
#![allow(missing_docs, static_mut_refs, clippy::all)]
use std::convert::TryInto;
use super::*;
use crate::{
    interpreter::Interpreter,
    program::BuiltinFunction,
    prof::{self, shape},
    vm::CallFrame,
};
use std::mem::offset_of;

type I = X86Instruction;
type A = X86IndirectAccess;
const S64: OperandSize = OperandSize::S64;
const S32: OperandSize = OperandSize::S32;

// ---------------------------------------------------------------- state block

/// rdi = address of the state block + 128
pub const BIAS: usize = 128;
pub const FRAME: usize = 0; // next free CallFrame
pub const DEEP: usize = 1; // highest value of FRAME seen
pub const BASE: usize = 2; // CallFrame 0
pub const BOUND: usize = 3; // end of the paged guest addresses
pub const DELTA: usize = 4; // host address of the stack minus its guest address
pub const RETTAB: usize = 5; // indirect form only
pub const FNTAB: usize = 6; // native callx only
pub const REG: usize = 7; // r0..r10
pub const UNITS: usize = 18;
pub const SAVE: usize = 19; // rbx rbp r12 r13 r14 r15
pub const PC: usize = 25;
pub const CACHE: usize = 26; // one row pointer per 4 GB area
pub const NS: usize = 34;

/// lo, host - lo, load limits 1 2 4 8, store limits 1 2 4 8, address of the cache cell, spare
pub const ROW: usize = 96;
pub const ROWS: usize = 620;
pub const R_RO: usize = 2;
pub const R_STACK: usize = 3;
pub const R_HEAP: usize = 4;
pub const R_IN: usize = 5;
pub const PAGE: u32 = 13;
pub const INDEX: usize = 65536; // offset of the page index in the state block
pub const PAGES: usize = 5 << (32 - PAGE);

#[repr(C, align(64))]
pub struct State {
    pub s: [u64; NS],
    pub limit: u64, // FRAME value at which a call is a stop
    pub tmp: [u64; 13],
    pub cnt: [u64; 24],
    pub info: u64,
    pub vm: u64,
    pub target: u64,
    pub failed: u64,
    pub why: usize,
    pub returned: u64,
    pub nrows: usize,
    pub npages: usize,
    pub ropages: usize,
    pub gen: u64,
    pub builds: u64,
    // native mode
    pub nat: u64,
    pub hsp: u64,   // host stack pointer at the entry
    pub gsp: u64,   // stack pointer of the guest code that asks for a handler
    pub ra: u64,    // return address into the guest code
    pub meter: u64,
    pub exe: u64,
    pub frames: u64,
    pub nframes: u64,
    pub tables: u64,
    pub code: u64,
    pub trace: u64,
    pub rows: [[u64; 12]; ROWS],
    pub rowof: [u16; ROWS], // RSX_SYSC: row of each region, 0 = none (empty region); valid while the mapping's notes are
}
const _: () = assert!(std::mem::size_of::<State>() <= INDEX);

const fn slot(i: usize) -> A { A::Offset(8 * i as i32 - BIAS as i32) }
const fn far(o: usize) -> A { A::Offset(o as i32 - BIAS as i32) }
const fn tmp(i: usize) -> A { far(offset_of!(State, tmp) + 8 * i) }
const fn row_at(r: usize, w: usize) -> A { far(offset_of!(State, rows) + r * ROW + 8 * w) }

// in-code counters
const N_BLOCK: usize = 0;
const N_MISS: usize = 1;
const N_SECOND: usize = 2;
const N_CALL: usize = 3;
const N_RET: usize = 4;
const N_FP: usize = 5;
const N_MEM: usize = 6;
const N_DEEP: usize = 7;
const N_CMP: usize = 8;
const N_FPREAD: usize = 9;
const N_LATE: usize = 10;

// host counters, prof::SH
pub const H_VM: usize = 0;
pub const H_ENTER: usize = 1;
pub const H_SYS: usize = 2;
pub const H_EXIT: usize = 3;
pub const H_CALLX: usize = 4;
pub const H_DIV: usize = 5;
pub const H_SWAP: usize = 6;
pub const H_BUDGET: usize = 7;
pub const H_RETELSE: usize = 8;
pub const H_WRITE1: usize = 9;
pub const H_MAPPED: usize = 10; // stock maps it, our lookup does not
pub const H_FAULT: usize = 11;
pub const H_CALL: usize = 12; // depth, or a call the generator does not take
pub const H_OTHER: usize = 13;
pub const H_STEPS: usize = 14;
pub const H_BUILD: usize = 15;
pub const H_ROWS: usize = 16;
pub const H_PAGES: usize = 17;
pub const H_THREE: usize = 18; // pages with more than two regions
pub const H_REFSYS: usize = 19;
pub const H_REFSTEP: usize = 20;
pub const H_UNITS: usize = 21;
pub const H_CPIDEPTH: usize = 22;
pub const H_WSTEPS: usize = 23; // interpreter steps after a first write
pub const H_STEPEND: usize = 60; // VMs that end inside the interpreter
pub const H_BAD: usize = 63; // disagreements in the checking build
const H_CODE: usize = 24; // in-code counters start here

pub static BAD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub(super) fn bad(what: &str, a: u64, b: u64, c: u64) {
    let n = BAD.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    unsafe { prof::SH[H_BAD] += 1; }
    if n < 20 { eprintln!("SHAPEBAD {what} {a:x} {b:x} {c:x}"); }
}

// ---------------------------------------------------------------- tables of one program

pub struct Tables {
    /// per pc: entry offset + 1 (0 = no entry), service (0 = interpreter step, 1 = exit, k = syscall k - 2)
    pub tab: Vec<[u32; 2]>,
    pub sys: Vec<usize>,
    pub rettab: Vec<u64>,
    pub fntab: Vec<u64>,
    /// common entry when there are no per-entry stubs
    pub common: usize,
    pub hostfp: bool,
    pub look: bool,
    pub rows: bool,
    /// native mode: offset after each call -> pc after it, sorted
    pub nat: bool,
    pub rets: Vec<(u32, u32)>,
    /// per node: code offsets of its first and last byte + 1, prologue included
    pub rng: Vec<(u32, u32)>,
    pub key: u64,
}

/// why the interpreter had to finish a VM: (opcode, bit 16 = from a call; version; program; pc) -> VMs, steps
pub static FIN: std::sync::Mutex<std::collections::BTreeMap<(u32, u32, u64, u64), (u64, u64)>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
// ---- measuring: blocks touched by each VM, and prefetching a given list of blocks
pub static ALL: std::sync::Mutex<Vec<(u64, usize, Vec<(u32, u32)>, Vec<(u32, u32, u32)>, Vec<u8>)>> = std::sync::Mutex::new(Vec::new());
pub(super) static mut SEQ: u64 = 0;
pub fn seq() -> u64 { unsafe { SEQ } }
pub(super) static mut TRV: Vec<u32> = Vec::new();
const TRB: usize = 1 << 16;
static mut PLAN: (Vec<(u32, u32)>, Vec<u32>) = (Vec::new(), Vec::new());
static mut PBASE: u64 = 0;
/// file: per VM in order of entry: number of lists, then per list key u64, n u32, n node numbers u32.
/// Kept as ranges of code lines: first line << 8 | number of lines
pub fn plan_build() {
    unsafe {
        let b = std::fs::read(prof::PLANF.as_ref().unwrap()).unwrap();
        let w: Vec<u32> = b.chunks_exact(4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).collect();
        let all = ALL.lock().unwrap();
        let by: std::collections::HashMap<u64, usize> = all.iter().enumerate().map(|(i, x)| (x.0, i)).collect();
        PBASE = all.iter().map(|x| x.1 as u64).min().unwrap() & !63;
        let (mut p, mut miss, mut lines, mut total) = (0, 0, vec![], 0);
        while p < w.len() {
            let a = PLAN.1.len() as u32;
            let lists = w[p];
            p += 1;
            for _ in 0..lists {
                let (key, n) = (w[p] as u64 | (w[p + 1] as u64) << 32, w[p + 2] as usize);
                if let Some(i) = by.get(&key) {
                    lines.clear();
                    for k in &w[p + 3..p + 3 + n] {
                        let r = all[*i].2[*k as usize];
                        let (x, y) = ((all[*i].1 as u64 + r.0 as u64 - PBASE) >> 6, (all[*i].1 as u64 + r.1.max(r.0 + 1) as u64 - 1 - PBASE) >> 6);
                        lines.extend((x as u32)..=(y as u32));
                    }
                    lines.sort_unstable();
                    lines.dedup();
                    total += lines.len();
                    let mut j = 0;
                    while j < lines.len() {
                        let mut e = j + 1;
                        while e < lines.len() && lines[e] == lines[e - 1] + 1 && e - j < 255 { e += 1; }
                        assert!(lines[j] < 1 << 24);
                        PLAN.1.push(lines[j] << 8 | (e - j) as u32);
                        j = e;
                    }
                } else { miss += 1; }
                p += 3 + n;
            }
            PLAN.0.push((a, PLAN.1.len() as u32 - a));
        }
        SEQ = 0;
        eprintln!("PLAN vms {} lines {} ranges {} without program {}", PLAN.0.len(), total, PLAN.1.len(), miss);
    }
}
/// fetch the listed lines of VM number seq
#[inline(always)]
pub(super) unsafe fn plan_fetch(seq: u64) {
    unsafe {
        if let Some((a, n)) = PLAN.0.get(seq as usize) {
            use std::arch::x86_64::*;
            for l in PLAN.1.get_unchecked(*a as usize..(*a + *n) as usize) {
                let mut q = PBASE + ((*l as u64 >> 8) << 6);
                let e = q + ((*l as u64 & 255) << 6);
                while q < e {
                    if prof::PLANT == 0 { _mm_prefetch::<_MM_HINT_T0>(q as *const i8) } else { _mm_prefetch::<_MM_HINT_T1>(q as *const i8) }
                    q += 64;
                }
            }
        }
    }
}
pub fn trace_dump() {
    use std::io::Write;
    unsafe {
        let dir = std::env::var("TMPDIR").unwrap();
        std::fs::write(format!("{dir}/rsprof.btrace"), std::slice::from_raw_parts(TRV.as_ptr().cast::<u8>(), TRV.len() * 4)).unwrap();
        let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{dir}/rsprof.nodes")).unwrap());
        for x in ALL.lock().unwrap().iter() {
            f.write_all(&x.0.to_le_bytes()).unwrap();
            f.write_all(&(x.2.len() as u32).to_le_bytes()).unwrap();
            f.write_all(&(x.4.len() as u32).to_le_bytes()).unwrap();
            for (r, n) in x.2.iter().zip(&x.3) { for v in [n.0, n.1, n.2, r.0, r.1] { f.write_all(&v.to_le_bytes()).unwrap(); } }
            f.write_all(&x.4).unwrap();
        }
    }
}

// ---------------------------------------------------------------- generator

#[derive(Clone, Copy, Debug, PartialEq)]
enum Term { Fall(usize), Ja, Jcc(usize), Call { target: usize, ret: usize }, Reg { r: usize, ret: usize }, Exit, Stop { pc: usize, next: usize } }
#[derive(Clone, Copy, Debug)]
struct Node { start: usize, end: usize, n: u32, term: Term, taken: Option<usize>, back: bool }

enum Cold {
    /// budget test failed at the start of a block
    Budget { at: usize, n: u32, pc: usize },
    /// region miss
    Miss { at: usize, back: usize, retry: Option<usize>, load: bool, size: u64, dst: Option<X86Register>, src: Option<X86Register>, imm: i64, base: X86Register, off: i32, pc: usize, refund: i64 },
    /// refund and stop
    Stop { at: usize, pc: usize, refund: i64 },
    /// new deepest frame
    Deep { at: usize, back: usize },
}

pub struct Sh {
    nodes: Vec<Node>,
    node_at: Vec<u32>,
    cold: Vec<Cold>,
    exit: usize,
    /// the same for a return pc that the tree does not know
    exit_ret: usize,
    miss: usize,
    sysr: usize,
    chk: usize,
    /// pc -> offset of the callee prologue
    pro: Vec<usize>,
    pro_fix: Vec<(usize, usize)>,
    group: Vec<u32>,
    callers: std::collections::HashMap<u32, Vec<usize>>,
    gret: std::collections::HashMap<u32, usize>,
    hostfp: bool,
    nat: bool,
    rets: Vec<(u32, u32)>,
    thunks: std::collections::HashMap<usize, usize>,
    rng: Vec<(u32, u32)>,
    stepr: usize,
    fin: usize,
    finret: usize,
}

fn rb(size: u64) -> OperandSize { match size { 1 => OperandSize::S8, 2 => OperandSize::S16, 4 => S32, _ => S64 } }

impl<'a, C: ContextObject> JitCompiler<'a, C> {
    fn i(&mut self, x: I) { self.emit_ins(x); }
    fn by(&mut self, b: &[u8]) { for x in b { self.emit::<u8>(*x); } self.last_ins_end = self.offset_in_text_section; }
    fn ld(&mut self, r: X86Register, a: A) { self.i(I::load(S64, REGISTER_PTR_TO_VM, r, a)); }
    fn st(&mut self, r: X86Register, a: A) { self.i(I::store(S64, r, REGISTER_PTR_TO_VM, a)); }
    fn jmp_to(&mut self, off: usize) { let r = off as i64 - (self.offset_in_text_section as i64 + 5); self.i(I::jump_immediate(r as i32)); }
    fn call_to(&mut self, off: usize) { let r = off as i64 - (self.offset_in_text_section as i64 + 5); self.i(I::call_immediate(r as i32)); }
    fn jcc(&mut self, op: u8) -> usize { self.i(I::conditional_jump_immediate(op, 0)); self.last_ins_end }
    fn jcc_to(&mut self, op: u8, off: usize) { let r = off as i64 - (self.offset_in_text_section as i64 + 6); self.i(I::conditional_jump_immediate(op, r as i32)); }
    fn jmp_block(&mut self, pc: usize) { let r = self.relative_to_target_pc(pc, 5); self.i(I::jump_immediate(r)); }
    fn jcc_block(&mut self, op: u8, pc: usize) { let r = self.relative_to_target_pc(pc, 6); self.i(I::conditional_jump_immediate(op, r)); }
    fn sh(&mut self) -> &mut Sh { self.sh.as_mut().unwrap() }
    fn n(&mut self, i: usize) {
        if unsafe { prof::COUNT } { self.i(I::alu_immediate(S64, 0x81, 0, REGISTER_PTR_TO_VM, 1, Some(far(offset_of!(State, cnt) + 8 * i)))); }
    }
    /// native mode: the interpreter runs from pc to the end of the VM; `refund` = units paid from pc on
    fn nat_stop(&mut self, pc: usize, refund: i64) {
        self.i(I::load_immediate(REGISTER_SCRATCH, pc as i64));
        self.i(I::load_immediate(RBP, refund));
        let f = self.sh().fin;
        self.jmp_to(f);
    }
    fn stop_at(&mut self, pc: usize) {
        if self.sh().nat { return self.nat_stop(pc, 0); }
        self.i(I::load_immediate(REGISTER_SCRATCH, pc as i64));
        let e = self.sh().exit;
        self.jmp_to(e);
    }
    /// guest r10 in a register (only needed when r15 holds the host address)
    fn fp_to(&mut self, d: X86Register) {
        self.n(N_FPREAD);
        self.i(I::mov(S64, R15, d));
        self.i(I::alu(S64, 0x2b, d, REGISTER_PTR_TO_VM, Some(slot(DELTA))));
    }

    pub(super) fn shape_is_stop(&self, i: &ebpf::Insn, pc: usize) -> bool {
        let v = self.executable.get_sbpf_version();
        let div = matches!(i.opc, ebpf::DIV32_IMM | ebpf::DIV32_REG | ebpf::MOD32_IMM | ebpf::MOD32_REG | ebpf::DIV64_IMM | ebpf::DIV64_REG | ebpf::MOD64_IMM | ebpf::MOD64_REG);
        if div && shape(prof::S_DIV) { return true; }
        if matches!(i.opc, ebpf::LE | ebpf::BE) && shape(prof::S_SWAP) { return true; }
        // rule 3: anything but a store that writes r10
        if i.dst == 10 && matches!(i.opc & 7, 0 | 1 | 4 | 7) { return true; }
        match i.opc {
            ebpf::CALL_REG => shape(prof::S_CALLX),
            ebpf::CALL_IMM => match self.shape_call(i, pc, v) { (Some(_), None) => shape(prof::S_SYS), (None, Some(_)) => false, _ => true },
            _ => false,
        }
    }
    /// syscall, internal target
    pub(super) fn shape_call(&self, i: &ebpf::Insn, pc: usize, v: crate::program::SBPFVersion) -> (Option<BuiltinFunction<C>>, Option<usize>) {
        let sys = if !v.static_syscalls() || i.src == 0 { self.executable.get_loader().get_function_registry().lookup_by_key(i.imm as u32).map(|x| x.1 .0) } else { None };
        let int = if v.static_syscalls() {
            let t = pc as i64 + i.imm + 1;
            if i.src == 1 && t >= 0 && (t as usize) < self.program.len() / 8 { Some(t as usize) } else { None }
        } else {
            self.executable.get_function_registry().lookup_by_key(i.imm as u32).map(|x| x.1).filter(|t| *t < self.program.len() / 8)
        };
        (sys, int)
    }

    /// order of the blocks: chains of blocks that ran, most used class first, the rest in program order
    fn shape_order(&mut self, nodes: &[Node], entry_pc: usize) -> Vec<usize> {
        let nn = nodes.len();
        let Some(cnt) = prof::HOT.lock().unwrap().get(&prof::key(self.program)).cloned() else { return (0..nn).collect() };
        assert_eq!(cnt.len(), nn, "RS_HOT was made for other blocks");
        let at = |s: &Self, pc: usize| s.sh.as_ref().unwrap().node_at.get(pc).copied().filter(|x| *x != u32::MAX).map(|x| x as usize);
        let first = at(self, entry_pc).unwrap();
        let runs = cnt[first].max(1);
        let class = |i: usize| if cnt[i] as u64 * 2 >= runs as u64 { 0 } else if cnt[i] > 0 { 1 } else { 2 };
        let mut done = vec![false; nn];
        let mut order = Vec::with_capacity(nn);
        for c in 0..2 {
            // functions in the order in which the hot code calls them, starting at the entry
            let mut stack: Vec<usize> = (0..nn).rev().filter(|i| class(*i) == c).collect();
            stack.push(first);
            while let Some(s) = stack.pop() {
                let mut i = s;
                let mut calls = vec![];
                while !done[i] && class(i) == c {
                    done[i] = true;
                    order.push(i);
                    let b = nodes[i];
                    let mut cand: Vec<(u32, usize)> = vec![];
                    match b.term {
                        Term::Fall(f) | Term::Reg { ret: f, .. } | Term::Stop { next: f, .. } => if let Some(x) = at(self, f) { cand.push((u32::MAX, x)); },
                        Term::Call { target, ret } => {
                            if let Some(x) = at(self, ret) { cand.push((u32::MAX, x)); }
                            if let Some(x) = at(self, target) { calls.push(x); }
                        }
                        Term::Jcc(f) => if let Some(x) = at(self, f) { cand.push((cnt[x], x)); },
                        _ => {}
                    }
                    if let Some(x) = b.taken.and_then(|t| at(self, t)) { cand.push((cnt[x], x)); }
                    cand.sort_by(|a, b| b.0.cmp(&a.0));
                    // the way not taken by the chain comes soon after it
                    for x in cand.iter().skip(1) { if !done[x.1] && class(x.1) == c { calls.push(x.1); } }
                    match cand.into_iter().find(|x| !done[x.1] && class(x.1) == c) { Some(x) => i = x.1, None => break }
                }
                calls.reverse();
                stack.extend(calls);
            }
        }
        for i in 0..nn { if !done[i] { order.push(i); } }
        assert_eq!(order.len(), nn);
        order
    }

    fn shape_nodes(&mut self) {
        let v = self.executable.get_sbpf_version();
        let n = self.program.len() / 8;
        let v3 = v.enable_jmp32();
        let is_jmp = |o: u8| (o & 7 == 5) && o != 0x85 && o != 0x8d && o != 0x95 && o != 0x9d || v3 && o & 7 == 6;
        let mut lead = vec![false; n + 2];
        lead[0] = true;
        for (_, (_, t)) in self.executable.get_function_registry().iter() { if t < n { lead[t] = true; } }
        lead[self.executable.get_entrypoint_instruction_offset()] = true;
        let mut pc = 0;
        let len = |i: &ebpf::Insn| if i.opc == ebpf::LD_DW_IMM { 2 } else { 1 };
        while pc < n {
            let i = ebpf::get_insn_unchecked(self.program, pc);
            let l = len(&i);
            if is_jmp(i.opc) { lead[(pc as isize + i.off as isize + 1) as usize] = true; lead[pc + 1] = true; }
            else if matches!(i.opc, ebpf::EXIT | ebpf::CALL_IMM | ebpf::CALL_REG) || self.shape_is_stop(&i, pc) { lead[pc + l] = true; }
            if v3 && i.opc == ebpf::CALL_IMM && i.src == 1 { let c = pc as i64 + i.imm + 1; if c >= 0 && (c as usize) < n { lead[c as usize] = true; } }
            pc += l;
        }
        self.after = vec![0; n + 2];
        let mut nodes: Vec<Node> = vec![];
        let mut node_at = vec![u32::MAX; n + 2];
        let mut pcs: Vec<usize> = vec![];
        let (mut pc, mut start) = (0, 0);
        while pc < n {
            let i = ebpf::get_insn_unchecked(self.program, pc);
            let next = pc + len(&i);
            let stop = self.shape_is_stop(&i, pc);
            if !stop { pcs.push(pc); }
            if next >= n || lead[next] || stop {
                let t = (pc as isize + i.off as isize + 1) as usize;
                let (mut term, mut taken, mut back) = (Term::Fall(next), None, false);
                if stop { term = Term::Stop { pc, next }; back = true; }
                else if i.opc == ebpf::JA { term = Term::Ja; taken = Some(t); back = t <= pc; }
                else if is_jmp(i.opc) { term = Term::Jcc(next); taken = Some(t); back = t <= pc; }
                else if i.opc == ebpf::EXIT { term = Term::Exit; back = true; }
                else if i.opc == ebpf::CALL_REG {
                    let r = if v.callx_uses_dst_reg() { i.dst as usize } else { i.imm as usize };
                    term = Term::Reg { r, ret: next }; back = true;
                } else if i.opc == ebpf::CALL_IMM {
                    if let (None, Some(target)) = self.shape_call(&i, pc, v) { term = Term::Call { target, ret: next }; back = true; }
                    // else: a syscall called from native code, an ordinary instruction that ends its block
                    else { back = true; }
                }
                let m = pcs.len();
                for (k, q) in pcs.iter().enumerate() { self.after[*q] = (m - 1 - k) as u32; }
                node_at[start] = nodes.len() as u32;
                nodes.push(Node { start, end: if stop { pc } else { next }, n: m as u32, term, taken, back: back || m > 1000 });
                pcs.clear();
                start = next;
            }
            pc = next;
        }
        // groups of functions that share exits
        let nn = nodes.len();
        let mut group = vec![u32::MAX; nn];
        let mut up: Vec<u32> = (0..nn as u32).collect();
        fn find(up: &mut Vec<u32>, mut x: u32) -> u32 { while up[x as usize] != x { up[x as usize] = up[up[x as usize] as usize]; x = up[x as usize]; } x }
        let mut callers: std::collections::HashMap<u32, Vec<usize>> = Default::default();
        let mut starts: Vec<usize> = vec![node_at[self.executable.get_entrypoint_instruction_offset()] as usize];
        for b in &nodes { if let Term::Call { target, ret } = b.term { let t = node_at[target]; callers.entry(t).or_default().push(ret); starts.push(t as usize); } }
        starts.extend(0..nn); // whatever is left over: functions only reached by callx
        let mut stack = vec![];
        for s in starts {
            if group[s] != u32::MAX { continue; }
            let g = s as u32;
            stack.push(s);
            while let Some(x) = stack.pop() {
                if group[x] != u32::MAX { let (a, b) = (find(&mut up, group[x]), find(&mut up, g)); if a != b { up[a as usize] = b; } continue; }
                group[x] = g;
                let b = nodes[x];
                let mut go = |p: usize| if p < n { stack.push(node_at[p] as usize) };
                match b.term { Term::Fall(f) | Term::Jcc(f) | Term::Call { ret: f, .. } | Term::Reg { ret: f, .. } | Term::Stop { next: f, .. } => go(f), _ => {} }
                if let Some(t) = b.taken { go(t); }
            }
        }
        for g in group.iter_mut() { *g = find(&mut up, *g); }
        let mut merged: std::collections::HashMap<u32, Vec<usize>> = Default::default();
        for (t, v) in callers { merged.entry(group[t as usize]).or_default().extend(v); }
        for v in merged.values_mut() { v.retain(|x| *x < n); v.sort(); v.dedup(); }
        self.sh = Some(Box::new(Sh { nodes, node_at, cold: vec![], exit: 0, exit_ret: 0, miss: 0, sysr: 0, chk: 0, pro: vec![0; n + 2], pro_fix: vec![], group, callers: merged, gret: Default::default(), hostfp: shape(prof::S_HOSTFP), nat: shape(prof::S_NAT), rets: vec![], rng: vec![], thunks: Default::default(), stepr: 0, fin: 0, finret: 0 }));
    }

    // ---- hooks of step()

    pub(super) fn shape_regs(&mut self, i: &ebpf::Insn, src: &mut X86Register, dst: &mut X86Register) {
        if !self.sh.as_ref().unwrap().hostfp { return; }
        match i.opc & 7 {
            4 | 7 if i.opc & 8 != 0 && i.src == 10 && !matches!(i.opc, ebpf::BE) => { self.fp_to(REGISTER_SCRATCH); *src = REGISTER_SCRATCH; }
            5 | 6 if i.opc != ebpf::JA => {
                if i.opc & 8 != 0 && i.src == 10 { self.fp_to(REGISTER_SCRATCH); *src = REGISTER_SCRATCH; }
                if i.dst == 10 { self.fp_to(RBP); *dst = RBP; }
            }
            _ => {}
        }
    }
    /// BMI2: no push, no fixed count register, flags untouched
    pub(super) fn shape_shift(&mut self, size: OperandSize, ext: u8, count: X86Register, d: X86Register) {
        let pp = match ext { 4 => 1u8, 5 => 3, _ => 2 };
        let w = matches!(size, OperandSize::S64) as u8;
        let (d, c) = (d as u8, count as u8);
        let hi = (d >> 3) ^ 1;
        self.by(&[0xc4, hi << 7 | 1 << 6 | hi << 5 | 2, w << 7 | (c ^ 15) << 3 | pp, 0xf7, 0xc0 | (d & 7) << 3 | d & 7]);
    }
    pub(super) fn shape_div_check(&mut self, size: OperandSize, src: X86Register, imm: Option<i64>) {
        if imm.is_some() { return; }
        self.i(I::test(size, src, src, None));
        let at = self.jcc(0x84);
        let (pc, refund) = (self.pc, self.after[self.pc] as i64 + 1);
        self.sh().cold.push(Cold::Stop { at, pc, refund });
    }
    fn check_hit(&mut self, base: Option<X86Register>, off: i32, hostreg: X86Register, index: Option<X86Register>, len: u64, store: bool) {
        // rbp = guest address, r11 = host address
        let ind = |r: X86Register| if r as u8 & 7 == 4 { A::OffsetIndexShift(off, RSP, 0) } else { A::Offset(off) };
        match index {
            Some(x) => self.i(I::lea(S64, hostreg, REGISTER_SCRATCH, Some(A::OffsetIndexShift(off, x, 0)))),
            None => self.i(I::lea(S64, hostreg, REGISTER_SCRATCH, Some(ind(hostreg)))),
        }
        match base {
            Some(b) => self.i(I::lea(S64, b, RBP, Some(ind(b)))),
            None => { self.i(I::lea(S64, R15, RBP, Some(A::Offset(off)))); self.i(I::alu(S64, 0x2b, RBP, REGISTER_PTR_TO_VM, Some(slot(DELTA)))); }
        }
        let info = len as i64 | (store as i64) << 4 | (self.pc as i64) << 5;
        self.i(I::store_immediate(S64, REGISTER_PTR_TO_VM, far(offset_of!(State, info)), info));
        let c = self.sh().chk;
        self.call_to(c);
    }

    pub(super) fn shape_mem(&mut self, base: u8, off: i64, len: u64, dst: Option<X86Register>, value: &Option<Value>) {
        let size = rb(len);
        let k = len.trailing_zeros() as usize;
        let (src, imm) = match value { Some(Value::Register(r)) => (Some(*r), 0), Some(Value::Constant64(c, _)) => (None, *c), _ => (None, 0) };
        let b = REGISTER_MAP[base as usize];
        let load = dst.is_some();
        let hostfp = self.sh().hostfp;
        let check = unsafe { prof::CHECK };
        let off = off as i32;
        let fp_value = hostfp && src == Some(R15);
        let access = |jit: &mut Self, reg: X86Register, ind: A| match (dst, src) {
            (Some(d), _) => jit.i(I::load(size, reg, d, ind)),
            (_, Some(r)) => jit.i(I::store(size, r, reg, ind)),
            _ => jit.i(I::store_immediate(size, reg, ind, imm)),
        };
        if base == 10 && off >= -4096 && off as i64 + len as i64 <= 0 {
            self.n(N_FP);
            if hostfp {
                if check { self.check_hit(None, off, R15, None, len, !load); }
                if fp_value { self.fp_to(REGISTER_SCRATCH); self.i(I::store(size, REGISTER_SCRATCH, R15, A::Offset(off))); return; }
                access(self, R15, A::Offset(off));
            } else {
                self.ld(REGISTER_SCRATCH, slot(DELTA));
                if check { self.check_hit(Some(R15), off, REGISTER_SCRATCH, Some(R15), len, !load); self.ld(REGISTER_SCRATCH, slot(DELTA)); }
                access(self, REGISTER_SCRATCH, A::OffsetIndexShift(off, R15, 0));
            }
            return;
        }
        self.n(N_MEM);
        let fp_base = hostfp && base == 10;
        let retry = self.offset_in_text_section;
        if fp_base {
            self.i(I::lea(S64, R15, REGISTER_SCRATCH, Some(A::Offset(off))));
            self.i(I::alu(S64, 0x2b, REGISTER_SCRATCH, REGISTER_PTR_TO_VM, Some(slot(DELTA))));
        } else if off == 0 { self.i(I::mov(S64, b, REGISTER_SCRATCH)); }
        else { self.i(I::lea(S64, b, REGISTER_SCRATCH, Some(if b as u8 & 7 == 4 { A::OffsetIndexShift(off, RSP, 0) } else { A::Offset(off) }))); }
        self.by(&[0xc4, 0xc3, 0xfb, 0xf0, 0xeb, 29]); // rorx rbp, r11, 29
        self.i(I::alu_immediate(S32, 0x81, 4, RBP, 0x38, None));
        self.ld(RBP, A::OffsetIndexShift(8 * CACHE as i32 - BIAS as i32, RBP, 0));
        self.i(I::alu(S64, 0x2b, REGISTER_SCRATCH, RBP, Some(A::Offset(0))));
        self.i(I::cmp_load(REGISTER_SCRATCH, RBP, A::Offset(8 * (2 + k + if load { 0 } else { 4 }) as i32)));
        let at = self.jcc(0x83);
        self.i(I::load(S64, RBP, REGISTER_SCRATCH, A::Offset(8)));
        if fp_base || fp_value {
            // rare: r11 = host address first
            if fp_base {
                self.i(I::alu(S64, 0x01, R15, REGISTER_SCRATCH, None));
                self.i(I::alu(S64, 0x2b, REGISTER_SCRATCH, REGISTER_PTR_TO_VM, Some(slot(DELTA))));
            } else { self.i(I::alu(S64, 0x01, b, REGISTER_SCRATCH, None)); }
            if fp_value { self.fp_to(RBP); self.i(I::store(size, RBP, REGISTER_SCRATCH, A::Offset(off))); } else { access(self, REGISTER_SCRATCH, A::Offset(off)); }
        } else {
            if check { self.check_hit(Some(b), off, REGISTER_SCRATCH, Some(b), len, !load); access(self, REGISTER_SCRATCH, A::Offset(0)); }
            else { access(self, REGISTER_SCRATCH, A::OffsetIndexShift(off, b, 0)); }
        }
        let c = Cold::Miss { at, back: self.offset_in_text_section, retry: (fp_base || fp_value || check).then_some(retry), load, size: len, dst, src, imm, base: b, off, pc: self.pc, refund: self.after[self.pc] as i64 + 1 };
        self.sh().cold.push(c);
    }

    // ---- native mode

    /// calls a handler from any stack depth: rdi stays, rbp and the caller-saved registers are lost
    fn nat_rust(&mut self, f: i64) {
        self.i(I::push(RDI, None));
        self.i(I::mov(S64, RSP, RBP));
        self.i(I::alu_immediate(S64, 0x81, 4, RSP, -16, None));
        self.i(I::load_immediate(RAX, f));
        self.i(I::call_reg(RAX, None));
        self.i(I::mov(S64, RBP, RSP));
        self.i(I::pop(RDI));
    }
    fn nat_saved(&mut self, load: bool) {
        for (i, r) in [RBX, RBP, R12, R13, R14, R15].iter().copied().enumerate() { if load { self.ld(r, slot(SAVE + i)); } else { self.st(r, slot(SAVE + i)); } }
    }
    fn nat_push(&mut self) { for i in 0..4 { self.i(I::push(REGISTER_MAP[6 + i], None)); } }
    fn nat_pop(&mut self) { for i in (0..4).rev() { self.i(I::pop(REGISTER_MAP[6 + i])); } }
    fn nat_ret_mark(&mut self, pc: usize) { let o = self.offset_in_text_section as u32; self.sh().rets.push((o, pc as u32)); }
    fn nat_prologue(&mut self) {
        self.n(N_CALL);
        self.nat_push();
        self.i(I::alu_immediate(S64, 0x81, 0, R15, 4096, None));
        self.i(I::cmp_load(R15, REGISTER_PTR_TO_VM, slot(DEEP)));
        let at = self.jcc(0x87);
        let back = self.offset_in_text_section;
        self.sh().cold.push(Cold::Deep { at, back });
    }
    /// entry, exit, and the three ways into the host. Returns the offset of the entry
    fn nat_common(&mut self, entry_pc: usize) -> usize {
        let meter = REGISTER_INSTRUCTION_METER;
        // a handler has set the result: drop the guest frames
        let fail = self.offset_in_text_section;
        self.ld(RSP, far(offset_of!(State, hsp)));
        self.nat_saved(true);
        self.i(I::return_near());
        // syscall: rbp = function, return address on top
        let sysr = self.offset_in_text_section;
        self.i(I::load(S64, RSP, REGISTER_SCRATCH, A::OffsetIndexShift(0, RSP, 0)));
        self.st(REGISTER_SCRATCH, far(offset_of!(State, ra)));
        for i in 1..6 { self.st(REGISTER_MAP[i], slot(REG + i)); }
        self.st(meter, slot(UNITS));
        self.i(I::mov(S64, RBP, RSI));
        self.nat_rust(nat_sys::<C> as *const u8 as i64);
        self.i(I::test(S32, RAX, RAX, None));
        self.jcc_to(0x85, fail);
        for i in 0..6 { self.ld(REGISTER_MAP[i], slot(REG + i)); }
        self.ld(meter, slot(UNITS));
        self.i(I::return_near());
        // one instruction by the interpreter: r11 = pc, rbp = units paid from pc on
        let o = self.offset_in_text_section;
        self.sh().stepr = o;
        self.st(REGISTER_SCRATCH, slot(PC));
        for i in 0..11 { self.st(REGISTER_MAP[i], slot(REG + i)); }
        self.st(meter, far(offset_of!(State, meter)));
        self.i(I::alu(S64, 0x01, RBP, meter, None));
        self.st(meter, slot(UNITS));
        self.st(RSP, far(offset_of!(State, gsp)));
        self.nat_rust(nat_step::<C> as *const u8 as i64);
        self.i(I::test(S32, RAX, RAX, None));
        self.jcc_to(0x85, fail);
        for i in 0..11 { self.ld(REGISTER_MAP[i], slot(REG + i)); }
        self.ld(meter, far(offset_of!(State, meter)));
        self.i(I::return_near());
        // the interpreter to the end, from the call whose return address is on top
        let o = self.offset_in_text_section;
        self.sh().finret = o;
        self.i(I::pop(REGISTER_SCRATCH));
        self.st(REGISTER_SCRATCH, far(offset_of!(State, ra)));
        self.i(I::load_immediate(RBP, 1));
        self.i(I::jump_immediate(0));
        let over = self.last_ins_end;
        // the same from r11 = pc, rbp = units paid from pc on
        let o = self.offset_in_text_section;
        self.sh().fin = o;
        self.st(REGISTER_SCRATCH, slot(PC));
        self.i(I::store_immediate(S64, REGISTER_PTR_TO_VM, far(offset_of!(State, ra)), 0));
        self.patch_rel(over);
        for i in 0..11 { self.st(REGISTER_MAP[i], slot(REG + i)); }
        self.i(I::alu(S64, 0x01, RBP, meter, None));
        self.st(meter, slot(UNITS));
        self.st(RSP, far(offset_of!(State, gsp)));
        self.nat_rust(nat_finish::<C> as *const u8 as i64);
        self.jmp_to(fail);
        if unsafe { prof::CHECK } { // rbp = guest address, r11 = host address, both unchanged
            let o = self.offset_in_text_section;
            self.sh().chk = o;
            const V: [X86Register; 9] = [RAX, RCX, RDX, RSI, R8, R9, R10, R11, RBP];
            for (i, r) in V.iter().copied().enumerate() { self.st(r, tmp(i)); }
            self.i(I::mov(S64, REGISTER_SCRATCH, RSI));
            self.i(I::mov(S64, RBP, RDX));
            self.nat_rust(check_hit::<C> as *const u8 as i64);
            for (i, r) in V.iter().copied().enumerate() { self.ld(r, tmp(i)); }
            self.i(I::return_near());
        }
        // one thunk per syscall
        let v = self.executable.get_sbpf_version();
        let n = self.program.len() / 8;
        let mut pc = 0;
        while pc < n {
            let i = ebpf::get_insn_unchecked(self.program, pc);
            if i.opc == ebpf::CALL_IMM { if let (Some(f), None) = self.shape_call(&i, pc, v) {
                let f = f as usize;
                if !self.sh().thunks.contains_key(&f) {
                    let o = self.offset_in_text_section;
                    self.sh().thunks.insert(f, o);
                    self.i(I::load_immediate(RBP, f as i64));
                    self.jmp_to(sysr);
                }
            } }
            pc += if i.opc == ebpf::LD_DW_IMM { 2 } else { 1 };
        }
        // entry
        let common = self.offset_in_text_section;
        self.nat_saved(false);
        self.st(RSP, far(offset_of!(State, hsp)));
        for i in 0..11 { self.ld(REGISTER_MAP[i], slot(REG + i)); }
        self.ld(meter, slot(UNITS));
        self.i(I::call_immediate(0));
        let first = self.last_ins_end;
        self.st(REGISTER_MAP[0], slot(REG));
        self.st(meter, slot(UNITS));
        self.nat_saved(true);
        self.i(I::return_near());
        self.patch_rel(first);
        self.nat_push();
        self.jmp_block(entry_pc);
        common
    }

    // ---- common code

    fn shape_common(&mut self) {
        let s = |i: usize| slot(i);
        self.sh().exit_ret = self.offset_in_text_section;
        self.i(I::store_immediate(S64, REGISTER_PTR_TO_VM, far(offset_of!(State, returned)), 1));
        // full stop: r11 = pc
        self.sh().exit = self.offset_in_text_section;
        self.st(REGISTER_SCRATCH, s(PC));
        for i in 0..11 { self.st(REGISTER_MAP[i], s(REG + i)); }
        self.st(REGISTER_INSTRUCTION_METER, s(UNITS));
        for (i, r) in [RBX, RBP, R12, R13, R14, R15].iter().copied().enumerate() { self.ld(r, s(SAVE + i)); }
        self.i(I::return_near());
        if !shape(prof::S_LOOK) { // r11 = guest address, ebp = log2 size | store << 2; out: rbp = row or 0
            self.sh().miss = self.offset_in_text_section;
            self.shape_rust(miss::<C> as *const u8 as i64, true);
            self.i(I::return_near());
        }
        if unsafe { prof::CHECK } { // rbp = guest address, r11 = host address, both unchanged
            self.sh().chk = self.offset_in_text_section;
            self.shape_rust(check_hit::<C> as *const u8 as i64, false);
            self.i(I::return_near());
        }
        if !shape(prof::S_SYS) { // r11 = pc, rbp = function
            self.sh().sysr = self.offset_in_text_section;
            self.st(REGISTER_SCRATCH, s(PC));
            for i in 0..6 { self.st(REGISTER_MAP[i], s(REG + i)); }
            self.st(REGISTER_INSTRUCTION_METER, s(UNITS));
            self.i(I::push(RDI, None));
            self.i(I::alu_immediate(S64, 0x81, 5, RSP, 8, None));
            self.i(I::mov(S64, RBP, RSI));
            self.i(I::load_immediate(RAX, sys_native::<C> as *const u8 as i64));
            self.i(I::call_reg(RAX, None));
            self.i(I::alu_immediate(S64, 0x81, 0, RSP, 8, None));
            self.i(I::pop(RDI));
            self.i(I::test(S32, RAX, RAX, None));
            let at = self.jcc(0x85);
            for i in 0..6 { self.ld(REGISTER_MAP[i], s(REG + i)); }
            self.ld(REGISTER_INSTRUCTION_METER, s(UNITS));
            self.i(I::return_near());
            self.patch_rel(at);
            self.i(I::alu_immediate(S64, 0x81, 0, RSP, 8, None));
            self.ld(REGISTER_SCRATCH, s(PC));
            let e = self.sh().exit;
            self.jmp_to(e);
        }
    }
    fn shape_rust(&mut self, f: i64, result: bool) {
        const V: [X86Register; 9] = [RAX, RCX, RDX, RSI, R8, R9, R10, R11, RBP];
        for (i, r) in V.iter().copied().enumerate() { self.st(r, tmp(i)); }
        self.i(I::push(RDI, None));
        self.i(I::alu_immediate(S64, 0x81, 5, RSP, 8, None));
        self.i(I::mov(S64, REGISTER_SCRATCH, RSI));
        self.i(I::mov(S64, RBP, RDX));
        self.i(I::load_immediate(RAX, f));
        self.i(I::call_reg(RAX, None));
        self.i(I::alu_immediate(S64, 0x81, 0, RSP, 8, None));
        self.i(I::pop(RDI));
        if result { self.i(I::mov(S64, RAX, RBP)); }
        for (i, r) in V.iter().copied().enumerate() { if !(result && i == 8) { self.ld(r, tmp(i)); } }
    }
    fn shape_entry_code(&mut self) {
        for (i, r) in [RBX, RBP, R12, R13, R14, R15].iter().copied().enumerate() { self.st(r, slot(SAVE + i)); }
        for i in 0..11 { self.ld(REGISTER_MAP[i], slot(REG + i)); }
        self.ld(REGISTER_INSTRUCTION_METER, slot(UNITS));
    }

    fn shape_prologue(&mut self) {
        // r11 = pc of the instruction after the call
        self.n(N_CALL);
        self.ld(RBP, slot(FRAME));
        self.i(I::cmp_load(RBP, REGISTER_PTR_TO_VM, slot(DEEP)));
        let at = self.jcc(0x83);
        let back = self.offset_in_text_section;
        self.sh().cold.push(Cold::Deep { at, back });
        for i in 0..4 { self.i(I::store(S64, REGISTER_MAP[6 + i], RBP, A::Offset(8 * i as i32))); }
        self.i(I::store(S64, REGISTER_SCRATCH, RBP, A::Offset(40)));
        self.i(I::alu_immediate(S64, 0x81, 0, RBP, 48, None));
        self.st(RBP, slot(FRAME));
        self.i(I::alu_immediate(S64, 0x81, 0, R15, 4096, None));
    }

    fn shape_tree(&mut self, v: &[usize]) {
        let cmp = |j: &mut Self, x: usize| { j.n(N_CMP); j.i(I::cmp_immediate(S32, REGISTER_SCRATCH, x as i64, None)); };
        if v.len() <= 3 {
            for x in v { cmp(self, *x); self.jcc_block(0x84, *x); }
            let e = self.sh().exit_ret;
            self.jmp_to(e);
            return;
        }
        let m = v.len() / 2;
        cmp(self, v[m]);
        self.jcc_block(0x84, v[m]);
        let at = self.jcc(0x82);
        self.shape_tree(&v[m + 1..]);
        self.patch_rel(at);
        self.shape_tree(&v[..m]);
    }

    pub(super) fn shape_compile(mut self) -> Result<JitProgram, EbpfError> {
        self.fast = true;
        self.shape_nodes();
        let n = self.program.len() / 8;
        let v = self.executable.get_sbpf_version();
        let entry_pc = self.executable.get_entrypoint_instruction_offset();
        let nodes = self.sh().nodes.clone();
        let mut tab = vec![[0u32; 2]; n + 2];
        let mut sys: Vec<usize> = vec![];
        // callees with a prologue, functions without static predecessors, entries
        let mut called = vec![false; n + 2];
        let mut pred = vec![false; n + 2];
        let mut resume = vec![false; n + 2];
        for b in &nodes {
            match b.term {
                Term::Fall(f) | Term::Jcc(f) => pred[f] = true,
                Term::Call { target, ret } => { called[target] = true; pred[ret] = true; }
                Term::Reg { ret, .. } => pred[ret] = true,
                Term::Stop { next, .. } => { pred[next] = true; resume[next] = true; }
                _ => {}
            }
            if let Some(t) = b.taken { pred[t] = true; }
        }
        for (_, (_, t)) in self.executable.get_function_registry().iter() { if t < n { pred[t] = false; } }
        let nat = self.sh().nat;
        let native_callx = !shape(prof::S_CALLX);
        let g = shape(prof::S_ENTRY) && !nat;
        if !nat { self.shape_common(); }
        let mut common = self.offset_in_text_section;
        if nat { common = self.nat_common(entry_pc); } else if !g {
            self.shape_entry_code();
            self.i(I::jump_reg(REGISTER_PTR_TO_VM, Some(far(offset_of!(State, target)))));
        }
        let callx_bad = self.offset_in_text_section;
        if nat { let f = self.sh().finret; self.jmp_to(f); } else if native_callx { // r11 = pc after the callx, all counted
            self.i(I::alu_immediate(S64, 0x81, 5, REGISTER_SCRATCH, 1, None));
            self.i(I::alu_immediate(S64, 0x81, 0, REGISTER_INSTRUCTION_METER, 1, None));
            let e = self.sh().exit;
            self.jmp_to(e);
        }
        // callx to a block without an own entry: r11 = its pc, return address on top
        let callx_late = self.offset_in_text_section;
        if nat && native_callx {
            self.n(N_LATE);
            self.st(REGISTER_SCRATCH, tmp(0));
            self.nat_prologue();
            self.ld(REGISTER_SCRATCH, tmp(0));
            self.ld(RBP, slot(RETTAB));
            self.i(I::load(S32, RBP, RBP, A::OffsetIndexShift(0, REGISTER_SCRATCH, 2)));
            self.i(I::alu(S64, 0x03, RBP, REGISTER_PTR_TO_VM, Some(far(offset_of!(State, code)))));
            self.i(I::jump_reg(RBP, None));
        }
        let hot0 = self.offset_in_text_section;
        let mut has_pro = vec![false; n + 2];
        for b in &nodes { has_pro[b.start] = called[b.start] || native_callx && !pred[b.start]; }
        let order = self.shape_order(&nodes, entry_pc);
        self.sh().rng = vec![(0, 0); nodes.len()];
        for j in 0..nodes.len() {
            let k = order[j];
            let b = nodes[k];
            let begin = self.offset_in_text_section as u32;
            if j > 0 { self.sh().rng[order[j - 1]].1 = begin; }
            self.sh().rng[k].0 = begin;
            // preambles
            let stub = g && resume[b.start];
            if stub {
                tab[b.start][0] = self.offset_in_text_section as u32 + 1;
                self.shape_entry_code();
                if has_pro[b.start] { self.jmp_block(b.start); }
            }
            if has_pro[b.start] {
                let o = self.offset_in_text_section;
                self.sh().pro[b.start] = o;
                if nat { self.nat_prologue(); } else { self.shape_prologue(); }
            }
            // what the next bytes after this block are
            self.next_pc = match order.get(j + 1).map(|x| &nodes[*x]) { Some(x) if !(has_pro[x.start] || g && resume[x.start]) => x.start, _ => usize::MAX };
            self.pc = b.start;
            let at = self.offset_in_text_section as u32;
            self.result.pc_section_mut()[b.start] = at;
            if !g { tab[b.start][0] = at + 1; }
            self.n(N_BLOCK);
            if unsafe { prof::BTRACE } {
                assert!(k / 8 < TRB);
                self.ld(REGISTER_SCRATCH, far(offset_of!(State, trace)));
                self.by(&[0x41, 0x80, 0x8b]);
                self.emit::<u32>(k as u32 / 8);
                self.emit::<u8>(1 << (k % 8));
                self.last_ins_end = self.offset_in_text_section;
            }
            if b.n > 0 {
                self.i(I::alu_immediate(S64, 0x81, 5, REGISTER_INSTRUCTION_METER, b.n as i64, None));
                if shape(prof::S_BUDGET) || b.back {
                    let at = self.jcc(if shape(prof::S_BUDGET) { 0x82 } else { 0x88 });
                    self.sh().cold.push(Cold::Budget { at, n: b.n, pc: b.start });
                }
            }
            let last = match b.term { Term::Call { .. } | Term::Reg { .. } | Term::Exit => true, _ => false };
            while self.pc < b.end {
                let i = ebpf::get_insn_unchecked(self.program, self.pc);
                if last && self.pc + 1 == b.end { break; }
                if self.sh().hostfp && i.opc == ebpf::MOV64_REG && i.src == 10 { self.fp_to(REGISTER_MAP[i.dst as usize]); self.pc += 1; continue; }
                if i.opc == ebpf::CALL_IMM { // native syscall
                    let f = self.shape_call(&i, self.pc, v).0.unwrap();
                    if nat {
                        let o = self.sh().thunks[&(f as usize)];
                        self.call_to(o);
                        self.nat_ret_mark(self.pc + 1);
                        self.pc += 1;
                        continue;
                    }
                    self.i(I::load_immediate(REGISTER_SCRATCH, self.pc as i64));
                    self.i(I::load_immediate(RBP, f as usize as i64));
                    let r = self.sh().sysr;
                    self.call_to(r);
                    self.pc += 1;
                    continue;
                }
                self.step()?;
            }
            match b.term {
                Term::Fall(f) => { if f >= n { self.stop_at(f); } else if self.next_pc != f { self.jmp_block(f); } }
                Term::Ja => {}
                Term::Jcc(f) => { if f >= n { self.stop_at(f); } else if self.next_pc != f && !(b.taken == Some(self.next_pc)) { self.jmp_block(f); } }
                Term::Stop { pc, .. } => {
                    self.stop_at(pc);
                    let i = ebpf::get_insn_unchecked(self.program, pc);
                    if i.opc == ebpf::CALL_IMM { if let (Some(f), None) = self.shape_call(&i, pc, v) {
                        let f = f as usize;
                        let k = sys.iter().position(|x| *x == f).unwrap_or_else(|| { sys.push(f); sys.len() - 1 });
                        tab[pc][1] = k as u32 + 2;
                    } }
                }
                Term::Call { target, ret } if nat => {
                    self.i(I::call_immediate(0));
                    let at = self.last_ins_end;
                    self.sh().pro_fix.push((at, target));
                    self.nat_ret_mark(ret);
                    if ret >= n { self.stop_at(ret); } else if self.next_pc != ret { self.jmp_block(ret); }
                }
                Term::Call { target, ret } => {
                    self.i(I::load_immediate(REGISTER_SCRATCH, ret as i64));
                    self.i(I::jump_immediate(0));
                    let at = self.last_ins_end;
                    self.sh().pro_fix.push((at, target));
                }
                Term::Reg { r, ret } => {
                    let vm_addr = self.program_vm_addr;
                    if r == 10 && self.sh().hostfp { self.fp_to(REGISTER_SCRATCH); } else { self.i(I::mov(S64, REGISTER_MAP[r], REGISTER_SCRATCH)); }
                    self.i(I::load_immediate(RBP, vm_addr as i64));
                    self.i(I::alu(S64, 0x29, RBP, REGISTER_SCRATCH, None));
                    self.i(I::alu_immediate(S64, 0xc1, 5, REGISTER_SCRATCH, 3, None));
                    self.i(I::cmp_immediate(S64, REGISTER_SCRATCH, n as i64, None));
                    let at = self.jcc(0x83);
                    self.sh().cold.push(Cold::Stop { at, pc: ret - 1, refund: 1 });
                    self.ld(RBP, slot(FNTAB));
                    if nat {
                        self.i(I::call_reg(RBP, Some(A::OffsetIndexShift(0, REGISTER_SCRATCH, 3))));
                        self.nat_ret_mark(ret);
                        if ret >= n { self.stop_at(ret); } else if self.next_pc != ret { self.jmp_block(ret); }
                        continue;
                    }
                    self.i(I::load(S64, RBP, RBP, A::OffsetIndexShift(0, REGISTER_SCRATCH, 3)));
                    self.i(I::load_immediate(REGISTER_SCRATCH, ret as i64));
                    self.i(I::jump_reg(RBP, None));
                }
                Term::Exit if nat => {
                    self.n(N_RET);
                    self.nat_pop();
                    self.i(I::alu_immediate(S64, 0x81, 5, R15, 4096, None));
                    self.i(I::return_near());
                }
                Term::Exit => {
                    let pc = b.end - 1;
                    tab[pc][1] = 1;
                    self.ld(RBP, slot(FRAME));
                    self.i(I::cmp_load(RBP, REGISTER_PTR_TO_VM, slot(BASE)));
                    let at = self.jcc(0x84);
                    self.sh().cold.push(Cold::Stop { at, pc, refund: 1 });
                    let grp = self.sh().group[k];
                    if let Some(o) = self.sh().gret.get(&grp).copied() { self.jmp_to(o); continue; }
                    let o = self.offset_in_text_section;
                    self.sh().gret.insert(grp, o);
                    self.n(N_RET);
                    self.i(I::load(S64, RBP, REGISTER_SCRATCH, A::Offset(-8)));
                    self.i(I::alu_immediate(S64, 0x81, 5, R15, 4096, None));
                    for i in 0..4 { self.i(I::load(S64, RBP, REGISTER_MAP[6 + i], A::Offset(8 * i as i32 - 48))); }
                    self.i(I::alu_immediate(S64, 0x81, 5, RBP, 48, None));
                    self.st(RBP, slot(FRAME));
                    if shape(prof::S_TREE) {
                        let c = self.sh().callers.get(&grp).cloned().unwrap_or_default();
                        self.shape_tree(&c);
                    } else {
                        self.ld(RBP, slot(RETTAB));
                        self.i(I::jump_reg(RBP, Some(A::OffsetIndexShift(0, REGISTER_SCRATCH, 3))));
                    }
                }
            }
        }
        // out of line
        let cold0 = self.offset_in_text_section;
        if let Some(x) = order.last() { self.sh().rng[*x].1 = cold0 as u32; }
        // entries that are not next to a stop: program entry, function starts
        if g {
            for b in &nodes {
                if tab[b.start][0] == 0 && (b.start == entry_pc || called[b.start] || !pred[b.start]) {
                    tab[b.start][0] = self.offset_in_text_section as u32 + 1;
                    self.shape_entry_code();
                    self.jmp_block(b.start);
                }
            }
        }
        let exit = self.sh().exit;
        for c in std::mem::take(&mut self.sh().cold) {
            if self.offset_in_text_section + 1024 >= self.result.text_section().len() { return Err(EbpfError::ExhaustedTextSegment(self.pc)); }
            match c {
                Cold::Budget { at, n, pc } if nat => { self.patch_rel(at); self.nat_stop(pc, n as i64); }
                Cold::Stop { at, pc, refund } if nat => { self.patch_rel(at); self.nat_stop(pc, refund); }
                Cold::Deep { at, back } if nat => {
                    self.patch_rel(at);
                    self.n(N_DEEP);
                    self.i(I::cmp_load(R15, REGISTER_PTR_TO_VM, far(offset_of!(State, limit))));
                    let full = self.jcc(0x87);
                    self.st(R15, slot(DEEP));
                    for k in 0..4 { self.i(I::alu_immediate(S64, 0x81, 0, REGISTER_PTR_TO_VM, 4096, Some(row_at(R_STACK, 6 + k)))); }
                    self.jmp_to(back);
                    self.patch_rel(full);
                    self.i(I::alu_immediate(S64, 0x81, 5, R15, 4096, None));
                    self.nat_pop();
                    let f = self.sh().finret;
                    self.jmp_to(f);
                }
                Cold::Budget { at, n, pc } => {
                    self.patch_rel(at);
                    self.i(I::alu_immediate(S64, 0x81, 0, REGISTER_INSTRUCTION_METER, n as i64, None));
                    self.stop_at(pc);
                }
                Cold::Stop { at, pc, refund } => {
                    self.patch_rel(at);
                    self.i(I::alu_immediate(S64, 0x81, 0, REGISTER_INSTRUCTION_METER, refund, None));
                    self.stop_at(pc);
                }
                Cold::Deep { at, back } => {
                    self.patch_rel(at);
                    self.n(N_DEEP);
                    self.i(I::cmp_load(RBP, REGISTER_PTR_TO_VM, far(offset_of!(State, limit))));
                    let full = self.jcc(0x83);
                    if self.sh().hostfp {
                        self.st(REGISTER_SCRATCH, tmp(0));
                        self.fp_to(REGISTER_SCRATCH);
                        self.i(I::store(S64, REGISTER_SCRATCH, RBP, A::Offset(32)));
                        self.ld(REGISTER_SCRATCH, tmp(0));
                    } else { self.i(I::store(S64, R15, RBP, A::Offset(32))); }
                    self.i(I::alu_immediate(S64, 0x81, 0, REGISTER_PTR_TO_VM, 48, Some(slot(DEEP))));
                    for k in 0..4 { self.i(I::alu_immediate(S64, 0x81, 0, REGISTER_PTR_TO_VM, 4096, Some(row_at(R_STACK, 6 + k)))); }
                    self.jmp_to(back);
                    self.patch_rel(full);
                    self.i(I::alu_immediate(S64, 0x81, 5, REGISTER_SCRATCH, 1, None));
                    self.i(I::alu_immediate(S64, 0x81, 0, REGISTER_INSTRUCTION_METER, 1, None));
                    self.jmp_to(exit);
                }
                Cold::Miss { at, back, retry, load, size, dst, src, imm, base, off, pc, refund } => {
                    self.patch_rel(at);
                    self.n(N_MISS);
                    let lim = A::Offset(8 * (2 + size.trailing_zeros() as i32 + if load { 0 } else { 4 }));
                    self.i(I::alu(S64, 0x03, REGISTER_SCRATCH, RBP, Some(A::Offset(0))));
                    let mut fail = [0usize; 2];
                    if shape(prof::S_LOOK) {
                        self.i(I::cmp_load(REGISTER_SCRATCH, REGISTER_PTR_TO_VM, slot(BOUND)));
                        fail[0] = self.jcc(0x83);
                        self.i(I::mov(S64, REGISTER_SCRATCH, RBP));
                        self.i(I::alu_immediate(S64, 0xc1, 5, RBP, PAGE as i64, None));
                        self.i(I::load(S32, REGISTER_PTR_TO_VM, RBP, A::OffsetIndexShift((INDEX - BIAS) as i32, RBP, 2)));
                        self.i(I::lea(S64, REGISTER_PTR_TO_VM, RBP, Some(A::OffsetIndexShift((offset_of!(State, rows) - BIAS) as i32, RBP, 0))));
                        self.i(I::alu(S64, 0x2b, REGISTER_SCRATCH, RBP, Some(A::Offset(0))));
                        self.i(I::cmp_load(REGISTER_SCRATCH, RBP, lim));
                        let hit = self.jcc(0x82);
                        self.n(N_SECOND);
                        self.i(I::alu(S64, 0x03, REGISTER_SCRATCH, RBP, Some(A::Offset(0))));
                        self.i(I::alu_immediate(S64, 0x81, 0, RBP, ROW as i64, None));
                        self.i(I::alu(S64, 0x2b, REGISTER_SCRATCH, RBP, Some(A::Offset(0))));
                        self.i(I::cmp_load(REGISTER_SCRATCH, RBP, lim));
                        fail[1] = self.jcc(0x83);
                        self.patch_rel(hit);
                        self.i(I::load(S64, RBP, REGISTER_SCRATCH, A::Offset(80)));
                        self.i(I::store(S64, RBP, REGISTER_SCRATCH, A::Offset(0)));
                    } else {
                        self.i(I::load_immediate(RBP, size.trailing_zeros() as i64 | (!load as i64) << 2));
                        let m = self.sh().miss;
                        self.call_to(m);
                        self.i(I::test(S64, RBP, RBP, None));
                        fail[1] = self.jcc(0x84);
                    }
                    if let Some(r) = retry { self.jmp_to(r); } else {
                        self.i(I::load(S64, RBP, REGISTER_SCRATCH, A::Offset(8)));
                        let ind = A::OffsetIndexShift(off, base, 0);
                        match (dst, src) {
                            (Some(d), _) => self.i(I::load(rb(size), REGISTER_SCRATCH, d, ind)),
                            (_, Some(r)) => self.i(I::store(rb(size), r, REGISTER_SCRATCH, ind)),
                            _ => self.i(I::store_immediate(rb(size), REGISTER_SCRATCH, ind, imm)),
                        }
                        self.jmp_to(back);
                    }
                    for f in fail { if f != 0 { self.patch_rel(f); } }
                    if nat {
                        self.i(I::load_immediate(REGISTER_SCRATCH, pc as i64));
                        self.i(I::load_immediate(RBP, refund));
                        let f = self.sh().stepr;
                        self.call_to(f);
                        self.jmp_to(back);
                        continue;
                    }
                    self.i(I::alu_immediate(S64, 0x81, 0, REGISTER_INSTRUCTION_METER, refund, None));
                    self.stop_at(pc);
                }
            }
        }
        for (at, t) in std::mem::take(&mut self.sh().pro_fix) {
            let o = self.sh().pro[t];
            assert!(o != 0);
            let rel = (o as i64 - at as i64) as i32;
            self.result.text_section_mut()[at - 4..at].copy_from_slice(&rel.to_le_bytes());
        }
        self.resolve_jumps();
        let used = self.offset_in_text_section;
        prof::cs(0, (cold0 - hot0) as u64);
        prof::cs(1, (used - cold0) as u64);
        prof::cs(2, used as u64);
        prof::cs(3, n as u64);
        if unsafe { prof::PROF } {
            let base = self.result.text_section().as_ptr() as usize;
            prof::MAPS.lock().unwrap().push(prof::Map { base, len: used, first: hot0, tail: cold0, anchors: vec![], pcs: self.result.pc_section().to_vec(),
                ops: self.program.chunks_exact(8).map(|c| std::convert::TryInto::try_into(c).unwrap()).collect() });
        }
        let pcs = self.result.pc_section().to_vec();
        let pro = std::mem::take(&mut self.sh().pro);
        let hostfp = self.sh().hostfp;
        let rets = std::mem::take(&mut self.sh().rets);
        let rng = std::mem::take(&mut self.sh().rng);
        let key = prof::key(self.program);
        let text = if unsafe { prof::BTRACE } { self.program.to_vec() } else { vec![] };
        let mut p = self.result.seal(used)?;
        p.fast = true;
        if prof::opt(prof::HUGE) && !shape(prof::S_RX) {
            let b = if shape(prof::S_FREEZE) { let t = p.text_section(); match prof::arena2(t.len(), |_, to| to.copy_from_slice(t)) { Some((b, c)) => { std::mem::forget(c); b } None => t.as_ptr() as *mut u8 } } else { prof::arena(p.text_section()) };
            for m in prof::MAPS.lock().unwrap().iter_mut() { if m.base == p.base as usize { m.base = b as usize; } }
            p.base = b;
        }
        let base = p.base as u64;
        let rettab = if nat || shape(prof::S_TREE) { vec![] } else { (0..n + 2).map(|i| if i < pcs.len() && pcs[i] != 0 { base + pcs[i] as u64 } else { base + exit as u64 }).collect() };
        let fntab = if native_callx { (0..n).map(|i| base + if pro[i] != 0 { pro[i] } else if nat && pcs[i] != 0 { callx_late } else { callx_bad } as u64).collect() } else { vec![] };
        p.shape = Some(Box::new(Tables { tab, sys, rettab, fntab, common, hostfp, look: shape(prof::S_LOOK), rows: shape(prof::S_ROWS), nat, rets, rng: vec![], key }));
        if unsafe { prof::BTRACE || prof::PLANF.is_some() } { ALL.lock().unwrap().push((key, base as usize, rng, nodes.iter().map(|b| (b.start as u32, b.end as u32, b.n)).collect(), text)); }
        Ok(p)
    }
}

// ---------------------------------------------------------------- host side

static mut CHECKED: (*mut State, u64) = (std::ptr::null_mut(), 0);
static mut POOL: Vec<*mut State> = Vec::new();

unsafe fn fresh() -> *mut State {
    let len = INDEX + PAGES * 4;
    let p = libc::mmap(std::ptr::null_mut(), len, 3, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0);
    assert!(p as isize != -1);
    let st = p.cast::<State>();
    let ix = index(st);
    for a in [R_STACK, R_HEAP] { for i in 0..32 { *ix.add(((a - 1) << (32 - PAGE)) + i) = (a * ROW) as u32; } }
    (*st).s[BOUND] = 5 << 32;
    for r in 0..ROWS { (*st).rows[r][10] = cell(st, 4); }
    (*st).rows[R_STACK][10] = cell(st, 2);
    (*st).rows[R_HEAP][10] = cell(st, 3);
    (*st).npages = 0;
    (*st).frames = Box::leak(vec![CallFrame::default(); 64].into_boxed_slice()).as_mut_ptr() as u64;
    (*st).nframes = 64;
    st
}
unsafe fn index(st: *mut State) -> *mut u32 { st.cast::<u8>().add(INDEX).cast::<u32>() }
unsafe fn cell(st: *mut State, area: usize) -> u64 { &raw mut (*st).s[CACHE + area] as u64 }
unsafe fn row(st: *mut State, r: usize) -> u64 { &raw mut (*st).rows[r] as u64 }

#[inline(always)]
fn put(r: &mut [u64; 12], lo: u64, host: u64, len: u64, w: u64) {
    r[0] = lo;
    r[1] = host.wrapping_sub(lo);
    for k in 0..4 { r[2 + k] = len.saturating_sub((1 << k) - 1); r[6 + k] = w.saturating_sub((1 << k) - 1); }
}

/// index of the deepest frame so far
#[inline(always)]
fn deepest(s: &State) -> u64 { if s.nat != 0 { (s.s[DEEP] - ebpf::MM_STACK_START) / 4096 - 1 } else { (s.s[DEEP] - s.s[BASE]) / 48 } }

/// rows and page index of the current mapping
#[inline(never)]
unsafe fn build(st: *mut State, m: &MemoryMapping, all: bool) {
    let prev = if prof::PROF { prof::enter(5) } else { 0 };
    build2(st, m, all);
    if prof::PROF { prof::switch(prev); }
}
#[inline(always)]
unsafe fn build2(st: *mut State, m: &MemoryMapping, all: bool) {
    let s = &mut *st;
    s.gen = m.generation;
    s.builds += 1;
    let regs = m.get_regions();
    let get = |i: usize| { let r = &regs[i]; let h = r.host_buffer(); (r.vm_addr_range().start, h.ptr().cast::<u8>() as u64, h.len() as u64, h.is_mutable()) };
    let (lo, host, len, _) = get(0);
    put(&mut s.rows[R_RO], lo, host, len, 0);
    s.rows[R_RO][10] = cell(st, (lo >> 32) as usize);
    let (lo, host, len, w) = get(1);
    let deep = deepest(s);
    put(&mut s.rows[R_STACK], lo, host, len, if w { 4096 * (deep + 1) } else { 0 });
    if !all { s.rows[R_HEAP][2..10].fill(0); s.rows[R_IN][2..10].fill(0); return; }
    let ix = index(st);
    let ro = ((get(0).2 + (1 << PAGE) - 1) >> PAGE) as usize;
    if s.ropages < ro { for a in 0..2 { for i in s.ropages..ro { *ix.add((a << (32 - PAGE)) + i) = (R_RO * ROW) as u32; } } s.ropages = ro; }
    let (lo, host, len, w) = get(2);
    put(&mut s.rows[R_HEAP], lo, host, len, if w { len } else { 0 });
    // input
    let (mut r, mut np) = (R_IN, 0usize);
    let inp = ix.add(4 << (32 - PAGE));
    for i in 3..regs.len() {
        let (lo, host, len, w) = get(i);
        if len == 0 { continue; }
        put(&mut s.rows[r], lo, host, len, if w { len } else { 0 });
        let end = ((lo - (4 << 32) + len + (1 << PAGE) - 1) >> PAGE) as usize;
        let e = (r * ROW) as u32;
        while np < end { *inp.add(np) = e; np += 1; }
        r += 1;
    }
    assert!(r + 1 < ROWS && np <= 1 << (32 - PAGE));
    for q in r..=s.nrows.max(r) { s.rows[q][2..10].fill(0); }
    if np < s.npages { std::slice::from_raw_parts_mut(inp.add(np), s.npages - np).fill(0); }
    s.npages = np;
    s.nrows = r;
    m.noted.set(usize::MAX);
    if prof::COUNT {
        prof::sh(H_BUILD, 1);
        prof::sh(H_ROWS, r as u64 - 2);
        prof::sh(H_PAGES, np as u64);
        for p in 0..np as u64 {
            let (a, b) = ((4 << 32) + (p << PAGE), (4 << 32) + ((p + 1) << PAGE));
            let c = (R_IN..r).filter(|r| { let r = &s.rows[*r]; r[0] < b && r[0] + r[2] > a }).count();
            if c > 2 { prof::sh(H_THREE, 1); }
        }
    }
}

// ---- RSX_SYSC
use crate::sysc;
#[inline(always)]
fn wide() -> bool { sysc::on(sysc::ROWSINC) && prof::shape(prof::S_ROWS) }
#[inline(always)]
fn hlen(g: &crate::memory_region::MemoryRegion) -> u64 { g.host_buffer().len() as u64 }
/// one row: lo, host - lo, load limits, store limits (the same words as `put`)
#[target_feature(enable = "avx2")]
unsafe fn fill(p: *mut [u64; 12], g: &crate::memory_region::MemoryRegion, load: std::arch::x86_64::__m256i, store: std::arch::x86_64::__m256i) {
    use std::arch::x86_64::*;
    let (lo, h) = (g.vm_addr_range().start, g.host_buffer());
    let p = p.cast::<u64>();
    *p = lo;
    *p.add(1) = (h.ptr().cast::<u8>() as u64).wrapping_sub(lo);
    _mm256_storeu_si256(p.add(2).cast(), load);
    _mm256_storeu_si256(p.add(6).cast(), store);
}
/// n - 0, n - 1, n - 3, n - 7, saturating, for n < 2^32
#[target_feature(enable = "avx2")]
unsafe fn lim(n: u64) -> std::arch::x86_64::__m256i {
    use std::arch::x86_64::*;
    let k = _mm256_set_epi64x(7, 3, 1, 0);
    _mm256_sub_epi64(_mm256_max_epu32(_mm256_set1_epi64x(n as i64), k), k)
}
/// bit 1: the rows and page index of `build`, four limits and eight index entries at a time; notes the row of every region and
/// clears every row up to the old last one (the base clears one). False: not done, nothing that matters changed
#[target_feature(enable = "avx2")]
unsafe fn build_wide(st: *mut State, m: &MemoryMapping) -> bool {
    use std::arch::x86_64::*;
    let s = &mut *st;
    let regs = m.get_regions();
    let full = 1usize << (32 - PAGE);
    if regs.len() < 3 || regs.len() + 2 >= ROWS || s.npages + 16 > full || s.nrows >= ROWS { return false; }
    if regs[regs.len() - 1].vm_addr_range().end > (5 << 32) - (1 << 20) || regs[..3].iter().any(|g| hlen(g) >> 32 != 0) { return false; }
    let zero = _mm256_setzero_si256();
    let rows = (&raw mut s.rows).cast::<[u64; 12]>();
    let g = &regs[0];
    fill(rows.add(R_RO), g, lim(hlen(g)), zero);
    s.rows[R_RO][10] = cell(st, (g.vm_addr_range().start >> 32) as usize);
    let g = &regs[1];
    let deep = deepest(s);
    fill(rows.add(R_STACK), g, lim(hlen(g)), if g.host_buffer().is_mutable() { lim(4096 * (deep + 1)) } else { zero });
    let ix = index(st);
    let ro = ((hlen(&regs[0]) + (1 << PAGE) - 1) >> PAGE) as usize;
    if s.ropages < ro { for a in 0..2 { for i in s.ropages..ro { *ix.add((a << (32 - PAGE)) + i) = (R_RO * ROW) as u32; } } s.ropages = ro; }
    let g = &regs[2];
    fill(rows.add(R_HEAP), g, lim(hlen(g)), if g.host_buffer().is_mutable() { lim(hlen(g)) } else { zero });
    let (mut r, mut np) = (R_IN, 0usize);
    let inp = ix.add(4 << (32 - PAGE));
    for i in 3..regs.len() {
        let g = &regs[i];
        let n = hlen(g);
        if n == 0 { s.rowof[i] = 0; continue; }
        s.rowof[i] = r as u16;
        let l = lim(n);
        fill(rows.add(r), g, l, if g.host_buffer().is_mutable() { l } else { zero });
        let end = ((g.vm_addr_range().start - (4 << 32) + n + (1 << PAGE) - 1) >> PAGE) as usize;
        if np < end {
            // eight at a time: entries past the end are written again by a later region or zeroed below
            let e = _mm256_set1_epi32((r * ROW) as i32);
            while np < end { _mm256_storeu_si256(inp.add(np).cast(), e); np += 8; }
            np = end;
        }
        r += 1;
    }
    for q in r..=s.nrows.max(r) { s.rows[q][2..10].fill(0); }
    let stop = s.npages.max(np + 8);
    let mut z = np;
    while z < stop { _mm256_storeu_si256(inp.add(z).cast(), zero); z += 8; }
    s.npages = np;
    s.nrows = r;
    s.gen = m.generation;
    s.builds += 1;
    m.noted.set(0);
    true
}
/// bit 1: after single regions of the input area were replaced, their rows, their index pages and the stack row; then the
/// rows and index are those of a full build. False: build everything (what was patched is built again)
#[inline(always)]
unsafe fn patch_rows(st: *mut State, m: &MemoryMapping) -> bool {
    let s = &mut *st;
    let n = m.noted.get();
    if n > crate::memory_region::NOTES { return false; }
    let regs = m.get_regions();
    let ix = index(st).add(4 << (32 - PAGE));
    for k in 0..n {
        let i = m.notes[k].get() as usize;
        if i < 3 || i >= regs.len() || i >= ROWS { return false; }
        let g = &regs[i];
        let (r, len) = (s.rowof[i] as usize, hlen(g));
        // an empty region has no row, so the numbers of all later rows depend on it
        if (r == 0) != (len == 0) { return false; }
        if r == 0 { continue; }
        let (lo, h) = (g.vm_addr_range().start, g.host_buffer());
        let old = s.rows[r][2];
        if !sysc::on(sysc::BRK_ROWS) { put(&mut s.rows[r], lo, h.ptr().cast::<u8>() as u64, len, if h.is_mutable() { len } else { 0 }); }
        if len != old {
            // a page belongs to the first row whose region ends above its start
            let page = |n: u64| ((lo - (4 << 32) + n + (1 << PAGE) - 1) >> PAGE) as usize;
            let (a, b) = (page(old), page(len));
            if a != b {
                let last = r + 1 == s.nrows;
                if b > 1 << (32 - PAGE) || (last && b < a) { return false; }
                for p in a..b { *ix.add(p) = (r * ROW) as u32; }
                for p in b..a { *ix.add(p) = ((r + 1) * ROW) as u32; }
                if last { s.npages = b; }
            }
        }
    }
    let (lo, host, len, w) = { let g = &regs[1]; let h = g.host_buffer(); (g.vm_addr_range().start, h.ptr().cast::<u8>() as u64, h.len() as u64, h.is_mutable()) };
    let deep = deepest(s);
    put(&mut s.rows[R_STACK], lo, host, len, if w { 4096 * (deep + 1) } else { 0 });
    s.gen = m.generation;
    s.builds += 1;
    m.noted.set(0);
    true
}
/// bit 4: one load or store of the classic encodings, with the same effect on registers, memory, mapping, meter and VM fields
/// as Interpreter::step: either map_strict allows it (then the first attempt is all that stock does), or it is the first write to
/// an account (then stock's failed first attempt has no effect, and this does what store_second_attempt and with_vm do).
/// Some(true): done; Some(false): the VM stops with the error in program_result; None: nothing happened, use the interpreter
#[inline(always)]
unsafe fn quick_step<C: ContextObject>(s: &mut State, vm: &mut EbpfVm<C>, exe: &Executable<C>) -> Option<bool> {
    let prog = exe.get_text_bytes().1;
    let pc = s.s[PC];
    // the two errors that step() checks before the instruction
    if vm.due_insn_count >= vm.previous_instruction_meter || pc as usize >= prog.len() / ebpf::INSN_SIZE { return None; }
    if exe.get_sbpf_version().move_memory_instruction_classes() { return None; }
    let i = ebpf::get_insn_unchecked(prog, pc as usize);
    if i.opc & 0xe0 != 0x60 || i.dst > 10 || i.src > 10 { return None; }
    let len = [4u64, 2, 1, 8][(i.opc >> 3 & 3) as usize];
    match i.opc & 7 {
        1 => {
            if i.dst == 10 { return None; }
            let addr = (s.s[REG + i.src as usize] as i64).wrapping_add(i.off as i64) as u64;
            let h = vm.memory().probe(addr, len, false)?;
            vm.due_insn_count += 1;
            s.s[REG + i.dst as usize] = match len { 8 => (h as *const u64).read_unaligned(), 4 => (h as *const u32).read_unaligned() as u64, 2 => (h as *const u16).read_unaligned() as u64, _ => *(h as *const u8) as u64 };
            sysc::count(124, 1);
            Some(true)
        }
        c @ (2 | 3) => {
            let addr = (s.s[REG + i.dst as usize] as i64).wrapping_add(i.off as i64) as u64;
            let v = if c == 3 { s.s[REG + i.src as usize] } else { i.imm as u64 };
            if let Some(p) = vm.memory().store_at(addr, len) {
                vm.due_insn_count += 1;
                std::ptr::copy_nonoverlapping((&v as *const u64).cast::<u8>(), p, len as usize);
                sysc::count(125, 1);
                return Some(true);
            }
            if !vm.memory().first_write_due(addr) { return None; }
            vm.due_insn_count += 1;
            // EbpfVm::with_vm around store_second_attempt
            let due = vm.due_insn_count;
            crate::prof::count(0, due);
            vm.context().consume(due);
            vm.program_result = vm.memory().store_handled(if sysc::on(sysc::BRK_FIRSTW) { v ^ 1 } else { v }, addr, len);
            vm.tlb_check();
            vm.previous_instruction_meter = vm.context().get_remaining();
            // translate_memory_access!
            vm.due_insn_count = 0;
            sysc::count(126, 1);
            if vm.program_result.is_err() { vm.registers[11] = pc; return Some(false); }
            Some(true)
        }
        _ => None,
    }
}
/// RSX_SYSC VERIFY: the rows and index just made by bit 1 against those of the base build, which then stand
#[cold]
#[inline(never)]
unsafe fn verify_rows(st: *mut State, m: &MemoryMapping) {
    let s = &mut *st;
    let (nr, np) = (s.nrows, s.npages);
    let rows = s.rows;
    let inp = index(st).add(4 << (32 - PAGE));
    let n = (np + 16).min(1 << (32 - PAGE));
    let ix: Vec<u32> = (0..n).map(|p| *inp.add(p)).collect();
    let ro = s.ropages;
    let ixro: Vec<u32> = (0..ro).map(|p| *index(st).add(p)).collect();
    build(st, m, true);
    let s = &mut *st;
    let mut bad = (s.nrows != nr) as u32 | ((s.npages != np) as u32) << 1;
    for r in R_RO..nr { if rows[r][..11] != s.rows[r][..11] { bad |= 4; eprintln!("row {r}: {:x?} base {:x?}", &rows[r][..11], &s.rows[r][..11]); } }
    if rows[nr][2..10] != s.rows[nr][2..10] { bad |= 8; }
    for p in 0..n { if ix[p] != *inp.add(p) { bad |= 16; eprintln!("page {p}: {} base {}", ix[p], *inp.add(p)); break; } }
    for p in 0..ro { if ixro[p] != *index(st).add(p) { bad |= 32; } }
    sysc::count(150, 1);
    if bad != 0 { panic!("RSX_SYSC VERIFY rows: {bad:b} nrows {nr}/{} npages {np}/{}", s.nrows, s.npages); }
    // the rows are the same, so the row of each region is still known
    m.noted.set(0);
}
/// statistics: which accesses the native code hands over
#[cold]
unsafe fn step_kind<C: ContextObject>(vm: &mut EbpfVm<C>, exe: &Executable<C>, s: &State) {
    let i = ebpf::get_insn_unchecked(exe.get_text_bytes().1, s.s[PC] as usize);
    let store = i.opc & 7 != 1;
    let len = [4, 2, 1, 8][(i.opc >> 3 & 3) as usize];
    let addr = s.s[REG + if store { i.dst } else { i.src } as usize].wrapping_add(i.off as i64 as u64);
    let m = vm.memory();
    let c = sysc::count;
    if m.probe(addr, len, store).is_some() { c(120 + store as usize, 1); c(128 + (addr >> 32).min(7) as usize, 1); }
    else if store && m.find_region(addr).is_some_and(|r| r.1.access_violation_handler_payload.is_some()) { c(122, 1); }
    else { c(123, 1); }
}

/// what stock answers for one access: host address or none (no side effects)
fn probe(m: &MemoryMapping, addr: u64, len: u64, store: bool) -> Option<u64> { m.probe(addr, len, store) }

unsafe extern "sysv64" fn miss<C: ContextObject>(p: *mut u8, addr: u64, info: u64) -> u64 {
    let st = p.sub(BIAS).cast::<State>();
    let vm = &mut *((*st).vm as *mut EbpfVm<C>);
    let m = vm.memory();
    let (len, store) = (1u64 << (info & 3), info & 4 != 0);
    if m.probe(addr, len, store).is_none() { return 0; }
    let (_, r) = m.find_region(addr).unwrap();
    let area = (addr >> 32) as usize;
    let k = match area { 2 => return 0, 3 => R_HEAP, 4 => R_IN, _ => return 0 };
    // the lazily filled row of this area: the last ones of the array, so that built rows stay as they are
    let k = ROWS - 8 + k;
    let h = r.host_buffer();
    put(&mut (*st).rows[k], r.vm_addr_range().start, h.ptr().cast::<u8>() as u64, h.len() as u64, if h.is_mutable() { h.len() as u64 } else { 0 });
    (*st).s[CACHE + area] = row(st, k);
    row(st, k)
}
unsafe extern "sysv64" fn check_hit<C: ContextObject>(p: *mut u8, host: u64, addr: u64) -> u64 {
    let st = p.sub(BIAS).cast::<State>();
    let vm = &mut *((*st).vm as *mut EbpfVm<C>);
    let info = (*st).info;
    let want = vm.memory().probe(addr, info & 15, info >> 4 & 1 != 0);
    if want != Some(host) { bad("hit", addr, host, info); }
    prof::sh(62, 1);
    0
}
unsafe extern "sysv64" fn sys_native<C: ContextObject>(p: *mut u8, f: usize) -> u64 {
    let st = p.sub(BIAS).cast::<State>();
    let vm = &mut *((*st).vm as *mut EbpfVm<C>);
    // the block has already paid for the call itself
    if ((*st).s[UNITS] as i64) < 0 { vm.program_result = ProgramResult::Err(EbpfError::ExceededMaxInstructions); vm.due_insn_count = vm.previous_instruction_meter; (*st).failed = 1; return 1; }
    prof::sh(H_SYS, 1);
    let ok = syscall(st, vm, f, (*st).s[PC], (*st).s[UNITS]);
    if ok { 0 } else { (*st).failed = 1; 1 }
}
/// run one syscall; `left` = units after the call instruction itself. False: the VM is finished
#[inline(always)]
unsafe fn syscall<C: ContextObject>(st: *mut State, vm: &mut EbpfVm<C>, f: usize, pc: u64, left: u64) -> bool {
    let s = &mut *st;
    for i in 0..6 { vm.registers[i] = s.s[REG + i]; }
    vm.due_insn_count = vm.previous_instruction_meter.wrapping_sub(left);
    let f: BuiltinFunction<C> = std::mem::transmute(f);
    let t = prof::tick();
    vm.invoke_function(f);
    prof::tock(1, t);
    vm.due_insn_count = 0;
    match &vm.program_result {
        ProgramResult::Ok(v) => { s.s[REG] = *v; }
        ProgramResult::Err(_) => { vm.registers[11] = pc; return false; }
    }
    s.s[UNITS] = vm.previous_instruction_meter;
    refresh(st, vm, H_REFSYS);
    true
}
#[inline(always)]
unsafe fn refresh<C: ContextObject>(st: *mut State, vm: &mut EbpfVm<C>, why: usize) {
    if vm.memory().generation != (*st).gen {
        prof::sh(why, 1);
        let t = prof::tick();
        if !((*st).nat != 0 && wide() && (patch_rows(st, vm.memory()) || build_wide(st, vm.memory()))) {
            build(st, vm.memory(), prof::shape(prof::S_ROWS));
        } else if sysc::on(sysc::VERIFY) { verify_rows(st, vm.memory()); }
        prof::tock(if why == H_REFSYS { 2 } else { 3 }, t);
        let s = &mut *st; for k in [R_HEAP, R_IN] { s.rows[ROWS - 8 + k][2..10].fill(0); }
    }
}

/// the shim contract, asserted at every entry of the checking build
unsafe fn contract<C: ContextObject>(st: *mut State, vm: &mut EbpfVm<C>, t: &Tables, pc: usize, frames: &[CallFrame], n: usize) {
    let s = &*st;
    macro_rules! ok { ($c:expr, $w:expr) => { if !$c { bad($w, pc as u64, s.s[FRAME], s.s[BASE]); } } }
    let (f, b, d) = (s.s[FRAME], s.s[BASE], s.s[DEEP]);
    ok!(st as usize % 64 == 0, "C1 state block aligned");
    ok!(pc < n && t.tab[pc][0] != 0, "C2 pc has an entry");
    ok!(b == frames.as_ptr() as u64 && f >= b && (f - b) % 48 == 0 && f <= d && d <= b + 48 * 63 && s.limit == b + 48 * 63, "C3 frame pointers");
    let depth = (f - b) / 48;
    let start = ebpf::MM_STACK_START;
    ok!(s.s[REG + 10].wrapping_sub(if t.hostfp { s.s[DELTA] } else { 0 }) == start + 4096 * (depth + 1), "C4 r10");
    for i in 0..((d - b) / 48) as usize {
        ok!(frames[i].frame_pointer == start + 4096 * (i as u64 + 1), "C5 saved r10");
        if (i as u64) < depth { ok!(frames[i].target_pc as usize <= n, "C6 return pc"); }
    }
    ok!((s.s[UNITS] as i64) >= 0 && s.s[UNITS] <= vm.previous_instruction_meter, "C7 units");
    let m = vm.memory();
    let regs = m.get_regions();
    ok!(s.gen == m.generation, "C8 mapping not refreshed");
    let sr = &regs[1];
    ok!(sr.vm_addr_range().start == start && sr.host_buffer().is_mutable() && sr.host_buffer().len() as u64 == 64 * 4096 && s.s[DELTA].wrapping_add(start) == sr.host_buffer().ptr().cast::<u8>() as u64, "C9 stack");
    ok!(s.s[BOUND] == 5 << 32, "C10 bound");
    // rows
    let want = |r: usize, i: usize, w: u64| { let g = &regs[i]; let h = g.host_buffer(); let mut x = [0u64; 12]; put(&mut x, g.vm_addr_range().start, h.ptr().cast::<u8>() as u64, h.len() as u64, if h.is_mutable() { w.min(h.len() as u64) } else { 0 }); x[..10] == s.rows[r][..10] };
    ok!(s.rows[0][2..10].iter().chain(&s.rows[1][2..10]).all(|x| *x == 0), "C11 sentinel rows");
    ok!(want(R_RO, 0, 0) && s.rows[R_RO][10] == cell(st, (regs[0].vm_addr_range().start >> 32) as usize), "C12 read-only row");
    ok!(want(R_STACK, 1, 4096 * ((d - b) / 48 + 1)) && s.rows[R_STACK][10] == cell(st, 2), "C13 stack row");
    if t.rows {
        ok!(want(R_HEAP, 2, u64::MAX) && s.rows[R_HEAP][10] == cell(st, 3), "C14 heap row");
        let mut r = R_IN;
        for i in 3..regs.len() { if regs[i].host_buffer().len() > 0 { ok!(want(r, i, u64::MAX) && s.rows[r][10] == cell(st, 4), "C15 input row"); r += 1; } }
        ok!(r == s.nrows && s.rows[r][2..10].iter().all(|x| *x == 0), "C16 end of the rows");
        // page index, once per build: entry = first row whose end is above the start of the page
        let ix = index(st);
        if CHECKED != (st, s.builds) { CHECKED = (st, s.builds); for a in 0..5u64 { for p in 0..(s.npages.max(s.ropages).max(32) + 2) as u64 {
            let e = *ix.add(((a << (32 - PAGE)) + p) as usize) as usize;
            ok!(e % ROW == 0 && e / ROW <= s.nrows, "C17 index entry is a row");
            if a == 4 { let at = (4 << 32) + (p << PAGE);
                let w = (R_IN..s.nrows).find(|r| s.rows[*r][0] + s.rows[*r][2] > at).unwrap_or(0) * ROW;
                ok!(e == w, "C18 index of the input area"); }
        } } }
    }
    for a in 0..8 { let c = s.s[CACHE + a]; let o = c.wrapping_sub(row(st, 0)) as usize; ok!(o % ROW == 0 && o / ROW < ROWS, "C19 cache cell points to a row");
        if o / ROW >= ROWS { continue; }
        let r = &s.rows[o / ROW]; if r[2] != 0 { ok!(r[10] == cell(st, a) || o / ROW >= ROWS - 8, "C20 cached row of another area");
            ok!(m.probe(r[0], 1, false) == Some(r[0].wrapping_add(r[1])) && m.probe(r[0] + r[2] - 1, 1, false).is_some(), "C21 cached row is live"); } }
}

// ---- host side of the native mode

/// pc after the call that returns to `ra`
fn pc_after(t: &Tables, code: u64, ra: u64) -> u64 {
    let o = (ra - code) as u32;
    let k = t.rets.binary_search_by_key(&o, |x| x.0).expect("return address of the guest code");
    t.rets[k].1 as u64
}
#[inline(never)]
fn one_step<C: ContextObject>(it: &mut Interpreter<C>) -> bool { it.step() }

unsafe extern "sysv64" fn nat_sys<C: ContextObject>(p: *mut u8, f: usize) -> u64 {
    let st = p.sub(BIAS).cast::<State>();
    let vm = &mut *((*st).vm as *mut EbpfVm<C>);
    prof::sh(H_SYS, 1);
    if prof::CHECK { nat_contract(st, vm); }
    let left = (*st).s[UNITS];
    if left as i64 >= 0 && syscall(st, vm, f, 0, left) { return 0; }
    let t = &*((*st).tables as *const Tables);
    if (left as i64) < 0 { vm.program_result = ProgramResult::Err(EbpfError::ExceededMaxInstructions); vm.due_insn_count = vm.previous_instruction_meter; }
    vm.registers[11] = pc_after(t, (*st).code, (*st).ra) - 1;
    (*st).failed = 1;
    1
}

/// exactly one load or store, by Agave's interpreter
#[inline(never)]
unsafe extern "sysv64" fn nat_step<C: ContextObject>(p: *mut u8) -> u64 {
    let st = p.sub(BIAS).cast::<State>();
    let s = &mut *st;
    let vm = &mut *(s.vm as *mut EbpfVm<C>);
    let exe = &*(s.exe as *const Executable<C>);
    let frames = std::slice::from_raw_parts_mut(s.frames as *mut CallFrame, s.nframes as usize);
    let t0 = prof::tick();
    prof::sh(H_STEPS, 1);
    let left = s.s[UNITS];
    vm.call_depth = (s.s[REG + 10] - ebpf::MM_STACK_START) / 4096 - 1;
    vm.due_insn_count = vm.previous_instruction_meter - left;
    if sysc::on(sysc::COUNT) { step_kind(vm, exe, s); }
    let quick = if sysc::on(sysc::FIRSTW) { quick_step(s, vm, exe) } else { None };
    if quick == Some(false) { s.failed = 1; return 1; }
    let mut next = s.s[PC] + 1;
    if quick.is_none() {
        let mut regs = [0u64; 12];
        regs[..11].copy_from_slice(&s.s[REG..REG + 11]);
        regs[11] = s.s[PC];
        let mut it = Interpreter::new(vm, exe, regs, frames);
        let ok = one_step(&mut it);
        let regs = it.reg;
        if !ok { s.failed = 1; return 1; }
        s.s[REG..REG + 11].copy_from_slice(&regs[..11]);
        next = regs[11];
    }
    let now = vm.previous_instruction_meter - vm.due_insn_count;
    if now != left - 1 {
        // somebody consumed units in the middle of a block that is already paid for
        s.s[UNITS] = now;
        s.s[PC] = next;
        s.ra = 0;
        s.gsp += 8;
        return nat_finish::<C>(p);
    }
    refresh(st, vm, H_REFSTEP);
    prof::tock(17, t0);
    0
}

/// Agave's interpreter from here to the end of the VM; the guest frames are read off the host stack
#[cold]
#[inline(never)]
unsafe extern "sysv64" fn nat_finish<C: ContextObject>(p: *mut u8) -> u64 {
    let st = p.sub(BIAS).cast::<State>();
    let s = &mut *st;
    let vm = &mut *(s.vm as *mut EbpfVm<C>);
    let exe = &*(s.exe as *const Executable<C>);
    let t = &*(s.tables as *const Tables);
    let frames = std::slice::from_raw_parts_mut(s.frames as *mut CallFrame, s.nframes as usize);
    let pc = if s.ra != 0 { pc_after(t, s.code, s.ra) - 1 } else { s.s[PC] };
    let from_call = s.ra != 0;
    if sysc::on(sysc::COUNT) {
        sysc::count(if from_call { 144 } else { 145 }, 1);
        let prog = exe.get_text_bytes().1;
        if (pc as usize) < prog.len() / ebpf::INSN_SIZE {
            let i = ebpf::get_insn_unchecked(prog, pc as usize);
            sysc::count(match i.opc { ebpf::CALL_REG => 146, ebpf::CALL_IMM => 147, ebpf::EXIT => 149, _ => 148 }, 1);
        }
    }
    let start = ebpf::MM_STACK_START;
    let depth = (s.s[REG + 10] - start) / 4096 - 1;
    let mut sp = s.gsp as *const u64;
    for i in (0..depth as usize).rev() {
        frames[i].caller_saved_registers = [*sp.add(3), *sp.add(2), *sp.add(1), *sp];
        frames[i].frame_pointer = start + 4096 * (i as u64 + 1);
        frames[i].target_pc = pc_after(t, s.code, *sp.add(4));
        sp = sp.add(5);
    }
    vm.call_depth = depth;
    vm.due_insn_count = vm.previous_instruction_meter - s.s[UNITS];
    let mut regs = [0u64; 12];
    regs[..11].copy_from_slice(&s.s[REG..REG + 11]);
    regs[11] = pc;
    prof::sh(H_BUDGET, 1);
    let prev = if prof::PROF { prof::enter(6) } else { 0 };
    let mut it = Interpreter::new(vm, exe, regs, frames);
    let mut deep = it.vm.call_depth;
    let mut n = 1;
    let t = prof::tick();
    while one_step(&mut it) { n += 1; deep = deep.max(it.vm.call_depth); }
    if prof::PROF { prof::switch(prev); }
    prof::tock(18, t);
    if sysc::on(sysc::COUNT) { sysc::count(if from_call { 154 } else { 155 }, n); }
    prof::sh(H_WSTEPS, n);
    if prof::COUNT {
        let text = exe.get_text_bytes().1;
        let op = if s.ra != 0 { text[pc as usize * 8] as u32 | 1 << 16 } else { text[pc as usize * 8] as u32 };
        let k = (op, exe.get_sbpf_version() as u32, prof::key(text), pc);
        let mut f = FIN.lock().unwrap();
        let e = f.entry(k).or_insert((0u64, 0u64));
        e.0 += 1;
        e.1 += n;
    }
    s.s[DEEP] = s.s[DEEP].max(start + 4096 * (deep.min(63) + 1));
    s.failed = 1;
    1
}

/// what the guest code may rely on whenever it is entered or resumed (checking build)
unsafe fn nat_contract<C: ContextObject>(st: *mut State, vm: &mut EbpfVm<C>) {
    let s = &*st;
    macro_rules! ok { ($c:expr, $w:expr) => { if !$c { bad($w, s.ra, s.s[REG + 10], s.s[DEEP]); } } }
    let start = ebpf::MM_STACK_START;
    ok!(st as usize % 64 == 0, "N1 state block aligned");
    ok!(s.s[DEEP] >= start + 4096 && s.s[DEEP] % 4096 == 0 && s.s[DEEP] <= s.limit, "N2 deepest frame");
    let m = vm.memory();
    let regs = m.get_regions();
    ok!(s.gen == m.generation, "N3 mapping not refreshed");
    let sr = &regs[1];
    ok!(sr.vm_addr_range().start == start && sr.host_buffer().is_mutable() && sr.host_buffer().len() as u64 == 64 * 4096 && s.s[DELTA].wrapping_add(start) == sr.host_buffer().ptr().cast::<u8>() as u64, "N4 stack");
    ok!(s.s[BOUND] == 5 << 32, "N5 bound");
    let want = |r: usize, i: usize, w: u64| { let g = &regs[i]; let h = g.host_buffer(); let mut x = [0u64; 12]; put(&mut x, g.vm_addr_range().start, h.ptr().cast::<u8>() as u64, h.len() as u64, if h.is_mutable() { w.min(h.len() as u64) } else { 0 }); s.rows[r][..10] == x[..10] };
    ok!(s.rows[0][2..10].iter().chain(&s.rows[1][2..10]).all(|x| *x == 0), "N6 sentinel rows");
    ok!(want(R_RO, 0, 0) && s.rows[R_RO][10] == cell(st, (regs[0].vm_addr_range().start >> 32) as usize), "N7 read-only row");
    ok!(want(R_STACK, 1, 4096 * (deepest(s) + 1)) && s.rows[R_STACK][10] == cell(st, 2), "N8 stack row");
    ok!(want(R_HEAP, 2, u64::MAX) && s.rows[R_HEAP][10] == cell(st, 3), "N9 heap row");
    let mut r = R_IN;
    for i in 3..regs.len() { if regs[i].host_buffer().len() > 0 { ok!(want(r, i, u64::MAX) && s.rows[r][10] == cell(st, 4), "N10 input row"); r += 1; } }
    ok!(r == s.nrows && s.rows[r][2..10].iter().all(|x| *x == 0), "N11 end of the rows");
    let ix = index(st);
    if CHECKED != (st, s.builds) { CHECKED = (st, s.builds); for a in 0..5u64 { for p in 0..(s.npages.max(s.ropages).max(32) + 2) as u64 {
        let e = *ix.add(((a << (32 - PAGE)) + p) as usize) as usize;
        ok!(e % ROW == 0 && e / ROW <= s.nrows, "N12 index entry is a row");
        if a == 4 { let at = (4 << 32) + (p << PAGE);
            let w = (R_IN..s.nrows).find(|r| s.rows[*r][0] + s.rows[*r][2] > at).unwrap_or(0) * ROW;
            ok!(e == w, "N13 index of the input area"); }
    } } }
    for a in 0..8 { let c = s.s[CACHE + a]; let o = c.wrapping_sub(row(st, 0)) as usize; ok!(o % ROW == 0 && o / ROW < ROWS, "N14 cache cell points to a row");
        if o / ROW >= ROWS { continue; }
        let r = &s.rows[o / ROW]; if r[2] != 0 { ok!(r[10] == cell(st, a), "N15 cached row of another area");
            ok!(m.probe(r[0], 1, false) == Some(r[0].wrapping_add(r[1])) && m.probe(r[0] + r[2] - 1, 1, false).is_some(), "N16 cached row is live"); } }
}

#[inline(never)]
fn run_nat<C: ContextObject>(p: &JitProgram, t: &Tables, vm: &mut EbpfVm<C>, exe: &Executable<C>) {
    unsafe {
        if prof::OPEN.load(std::sync::atomic::Ordering::Relaxed) { prof::freeze(); }
        let prev = if prof::PROF { prof::enter(4) } else { 0 };
        let st = POOL.pop().unwrap_or_else(|| fresh());
        let s = &mut *st;
        prof::sh(H_VM, 1);
        vm.tlb_gen = u64::MAX;
        let depth = exe.get_config().max_call_depth;
        assert!(depth <= 64);
        let start = ebpf::MM_STACK_START;
        s.nat = 1;
        s.vm = &raw mut *vm as u64;
        s.failed = 0;
        s.exe = &raw const *exe as u64;
        s.tables = &raw const *t as u64;
        s.code = p.base as u64;
        s.s[RETTAB] = p.pc_section().as_ptr() as u64;
        s.s[DEEP] = start + 4096;
        s.limit = start + 4096 * depth as u64;
        s.s[FNTAB] = t.fntab.as_ptr() as u64;
        s.s[DELTA] = (vm.memory().get_regions()[1].host_buffer().ptr().cast::<u8>() as u64).wrapping_sub(start);
        for i in 0..11 { s.s[REG + i] = vm.registers[i]; }
        debug_assert!(s.s[REG + 10] == start + 4096);
        s.s[UNITS] = vm.previous_instruction_meter;
        for a in 0..8 { s.s[CACHE + a] = row(st, 0); }
        let t0 = prof::tick();
        if !(wide() && build_wide(st, vm.memory())) { build(st, vm.memory(), true); } else if sysc::on(sysc::VERIFY) { verify_rows(st, vm.memory()); }
        prof::tock(4, t0);
        s.s[CACHE + 2] = row(st, R_STACK);
        s.s[CACHE + (s.rows[R_RO][0] >> 32) as usize] = row(st, R_RO);
        s.s[CACHE + 4] = row(st, R_IN);
        if prof::CHECK { nat_contract(st, vm); }
        prof::sh(H_ENTER, 1);
        let seq = SEQ;
        SEQ += 1;
        // first 8 bytes and length of the instruction data (r2 points to it when that feature is on)
        let mut ix = (0u32, 0u32, u32::MAX);
        if prof::BTRACE {
            let a = vm.registers[2];
            if a >> 32 == 4 {
                if let Some(h) = vm.memory().probe(a - 8, 8, false) {
                    let n = (h as *const u64).read_unaligned();
                    let mut b = [0u8; 8];
                    for i in 0..n.min(8) { if let Some(h) = vm.memory().probe(a + i, 1, false) { b[i as usize] = *(h as *const u8); } }
                    ix = (u32::from_le_bytes(b[..4].try_into().unwrap()), u32::from_le_bytes(b[4..].try_into().unwrap()), n as u32);
                }
            }
        }
        if prof::BTRACE && s.trace == 0 { s.trace = Box::leak(vec![0u64; TRB / 8].into_boxed_slice()).as_mut_ptr() as u64; }
        plan_fetch(seq as u64);
        let f: extern "sysv64" fn(*mut u8) = std::mem::transmute(p.base.add(t.common));
        if prof::PROF { prof::enter(2); }
        f(st.cast::<u8>().add(BIAS));
        if prof::PROF { prof::switch(4); }
        if prof::BTRACE {
            let at = TRV.len();
            TRV.extend_from_slice(&[seq as u32, t.key as u32, (t.key >> 32) as u32, 0, ix.0, ix.1, ix.2]);
            for (i, x) in std::slice::from_raw_parts_mut(s.trace as *mut u64, TRB / 8).iter_mut().enumerate() {
                let mut v = *x;
                *x = 0;
                while v != 0 { TRV.push(i as u32 * 64 + v.trailing_zeros()); v &= v - 1; }
            }
            TRV[at + 3] = (TRV.len() - at - 7) as u32;
        }
        if std::ptr::read_volatile(&s.failed) == 0 {
            prof::sh(H_EXIT, 1);
            vm.program_result = ProgramResult::Ok(s.s[REG]);
            vm.due_insn_count = vm.previous_instruction_meter - s.s[UNITS];
        }
        // what lazy clearing has to clear
        vm.max_fp = s.s[DEEP];
        if s.s[CACHE + 3] != row(st, 0) { let m = vm.memory(); let l = m.get_regions()[2].host_buffer().len() as u64; m.hw[1].set(l); }
        if prof::COUNT { for i in 0..24 { prof::SH[H_CODE + i] += s.cnt[i]; s.cnt[i] = 0; } }
        s.nat = 0;
        POOL.push(st);
        if prof::PROF { prof::switch(prev); }
    }
}

pub(crate) fn run<C: ContextObject>(p: &JitProgram, vm: &mut EbpfVm<C>, exe: &Executable<C>, frames: &mut [CallFrame]) {
    if p.shape.as_ref().unwrap().nat { return run_nat(p, p.shape.as_ref().unwrap(), vm, exe); }
    unsafe {
        let t: &Tables = p.shape.as_ref().unwrap();
        let prev = if prof::PROF { prof::enter(2) } else { 0 };
        let st = POOL.pop().unwrap_or_else(|| fresh());
        let s = &mut *st;
        prof::sh(H_VM, 1);
        vm.tlb_gen = u64::MAX;
        let depth = exe.get_config().max_call_depth;
        assert!(frames.len() >= depth);
        let base = frames.as_mut_ptr() as u64;
        s.vm = &raw mut *vm as u64;
        s.failed = 0;
        s.returned = 0;
        (s.s[FRAME], s.s[DEEP], s.s[BASE], s.limit) = (base, base, base, base + 48 * (depth as u64 - 1));
        s.s[RETTAB] = t.rettab.as_ptr() as u64;
        s.s[FNTAB] = t.fntab.as_ptr() as u64;
        s.s[DELTA] = (vm.memory().get_regions()[1].host_buffer().ptr().cast::<u8>() as u64).wrapping_sub(ebpf::MM_STACK_START);
        for i in 0..11 { s.s[REG + i] = vm.registers[i]; }
        if t.hostfp { s.s[REG + 10] = s.s[REG + 10].wrapping_add(s.s[DELTA]); }
        s.s[UNITS] = vm.previous_instruction_meter;
        for a in 0..8 { s.s[CACHE + a] = row(st, 0); }
        for k in [R_HEAP, R_IN] { s.rows[ROWS - 8 + k][2..10].fill(0); }
        let t0 = prof::tick();
        build(st, vm.memory(), t.rows);
        prof::tock(4, t0);
        s.s[CACHE + 2] = row(st, R_STACK);
        s.s[CACHE + (s.rows[R_RO][0] >> 32) as usize] = row(st, R_RO);
        if t.look { s.s[CACHE + 4] = row(st, R_IN); }
        let n = exe.get_text_bytes().1.len() / 8;
        let code = p.base;
        let mut pc = vm.registers[11] as usize;
        loop {
            let e = t.tab[pc][0] as usize;
            if e == 0 {
                match steps(st, vm, exe, frames, t, pc, false) { Some(x) => { pc = x; continue; } None => break }
            }
            if prof::CHECK { contract(st, vm, t, pc, frames, n); }
            prof::sh(H_ENTER, 1);
            let f: extern "sysv64" fn(*mut u8) = if prof::shape(prof::S_ENTRY) { std::mem::transmute(code.add(e - 1)) } else {
                s.target = code.add(e - 1) as u64;
                std::mem::transmute(code.add(t.common))
            };
            let t0 = prof::tick();
            let before = s.s[UNITS];
            f(st.cast::<u8>().add(BIAS));
            prof::tock(5, t0);
            pc = std::ptr::read_volatile(&s.s[PC]) as usize;
            let left = s.s[UNITS];
            prof::sh(H_UNITS, before.wrapping_sub(left));
            if s.failed != 0 { break; }
            if left as i64 <= 0 {
                // the interpreter stops here: nothing left
                prof::sh(H_BUDGET, 1);
                vm.registers[11] = pc as u64;
                vm.program_result = ProgramResult::Err(EbpfError::ExceededMaxInstructions);
                vm.due_insn_count = vm.previous_instruction_meter;
                break;
            }
            let k = t.tab[pc][1] as usize;
            if k >= 2 {
                prof::sh(H_SYS, 1);
                let t0 = prof::tick();
                if !syscall(st, vm, *t.sys.get_unchecked(k - 2), pc as u64, left - 1) { break; }
                prof::tock(6, t0);
                pc += 1;
                continue;
            }
            if k == 1 && s.s[FRAME] == base {
                prof::sh(H_EXIT, 1);
                vm.program_result = ProgramResult::Ok(s.s[REG]);
                vm.due_insn_count = vm.previous_instruction_meter - left + 1;
                vm.registers[11] = pc as u64;
                break;
            }
            if s.returned != 0 { s.returned = 0; if t.tab[pc][0] != 0 { prof::sh(H_RETELSE, 1); continue; } }
            if prof::COUNT || prof::TIMES { s.why = classify(st, vm, exe, t, pc); }
            let t0 = prof::tick();
            let r = steps(st, vm, exe, frames, t, pc, true);
            if prof::TIMES { prof::tock(8 + s.why, t0); }
            match r { Some(x) => pc = x, None => break }
        }
        // what lazy clearing has to clear
        vm.max_fp = ebpf::MM_STACK_START + 4096 * ((s.s[DEEP] - base) / 48 + 1);
        if s.s[CACHE + 3] != row(st, 0) { let m = vm.memory(); let l = m.get_regions()[2].host_buffer().len() as u64; m.hw[1].set(l); }
        if prof::COUNT {
            for i in 0..24 { prof::SH[H_CODE + i] += s.cnt[i]; s.cnt[i] = 0; }
            prof::sh(H_CPIDEPTH, (s.s[DEEP] - base) / 48);
        }
        POOL.push(st);
        if prof::PROF { prof::switch(prev); }
    }
}

/// Agave's interpreter from `pc` up to the next entry. None: the VM is finished
#[cold]
#[inline(never)]
unsafe fn steps<C: ContextObject>(st: *mut State, vm: &mut EbpfVm<C>, exe: &Executable<C>, frames: &mut [CallFrame], t: &Tables, pc: usize, stopped: bool) -> Option<usize> {
    let s = &mut *st;
    let base = s.s[BASE];
    let gen = vm.memory().generation;
    let mut write1 = false;
    if stopped { write1 = s.why == H_WRITE1; }
    vm.call_depth = (s.s[FRAME] - base) / 48;
    vm.due_insn_count = vm.previous_instruction_meter - s.s[UNITS];
    let mut regs = [0u64; 12];
    regs[..11].copy_from_slice(&s.s[REG..REG + 11]);
    if t.hostfp { regs[10] = regs[10].wrapping_sub(s.s[DELTA]); }
    regs[11] = pc as u64;
    let mut it = Interpreter::new(vm, exe, regs, frames);
    let mut deep = it.vm.call_depth;
    let mut n = 0;
    loop {
        n += 1;
        if !it.step() {
            prof::sh(H_STEPS, n);
            prof::sh(H_STEPEND, 1);
            if write1 { prof::sh(H_WSTEPS, n); }
            let d = it.vm.call_depth.min(63);
            s.s[DEEP] = s.s[DEEP].max(base + 48 * d.max(deep));
            it.vm.registers[11] = it.reg[11];
            return None;
        }
        deep = deep.max(it.vm.call_depth);
        if t.tab[it.reg[11] as usize][0] != 0 { break; }
    }
    prof::sh(H_STEPS, n);
    if write1 { prof::sh(H_WSTEPS, n); }
    let regs = it.reg;
    s.s[REG..REG + 11].copy_from_slice(&regs[..11]);
    if t.hostfp { s.s[REG + 10] = s.s[REG + 10].wrapping_add(s.s[DELTA]); }
    s.s[UNITS] = vm.previous_instruction_meter - vm.due_insn_count;
    s.s[FRAME] = base + 48 * vm.call_depth;
    let d = base + 48 * deep;
    if d > s.s[DEEP] {
        for k in 0..4 { s.rows[R_STACK][6 + k] += (d - s.s[DEEP]) / 48 * 4096; }
        s.s[DEEP] = d;
    }
    let _ = gen;
    refresh(st, vm, H_REFSTEP);
    Some(regs[11] as usize)
}

/// reason of a stop, only for the counts
unsafe fn classify<C: ContextObject>(st: *mut State, vm: &mut EbpfVm<C>, exe: &Executable<C>, t: &Tables, pc: usize) -> usize {
    let s = &*st;
    let prog = exe.get_text_bytes().1;
    if pc * 8 >= prog.len() { prof::sh(H_OTHER, 1); return H_OTHER; }
    let i = ebpf::get_insn_unchecked(prog, pc);
    let reg = |r: u8| s.s[REG + r as usize].wrapping_sub(if r == 10 && t.hostfp { s.s[DELTA] } else { 0 });
    let mem = match i.opc & 7 { 1 => Some((reg(i.src), false)), 2 | 3 => Some((reg(i.dst), true)), _ => None };
    let why = if let (Some((a, store)), 0x60) = (mem, i.opc & 0xe0) {
        let len = [4, 2, 1, 8][(i.opc >> 3 & 3) as usize];
        let addr = a.wrapping_add(i.off as i64 as u64);
        let m = vm.memory();
        if m.probe(addr, len, store).is_some() {
            if prof::SH[H_MAPPED] % 100 == 0 { eprintln!("SHAPEMAP pc {pc} addr {addr:x} len {len} store {store} deep {} frame {}", (s.s[DEEP] - s.s[BASE]) / 48, (s.s[FRAME] - s.s[BASE]) / 48); }
            H_MAPPED
        } else if store && m.find_region(addr).is_some_and(|r| r.1.access_violation_handler_payload.is_some()) { H_WRITE1 } else { H_FAULT }
    } else {
        match i.opc {
            ebpf::CALL_REG => H_CALLX,
            ebpf::CALL_IMM => H_CALL,
            ebpf::LE | ebpf::BE => H_SWAP,
            o if matches!(o & 7, 4 | 7) && matches!(o & 0xf0, 0x30 | 0x90) => H_DIV,
            _ => H_RETELSE,
        }
    };
    prof::sh(why, 1);
    why
}
