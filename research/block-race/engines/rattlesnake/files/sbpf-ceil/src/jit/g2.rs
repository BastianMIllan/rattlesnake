//! PROTOTYPE (unproved): generator 2, for v0 and v3 programs.
//! Real calls and returns. Guest r10 is held as a host address. One region check per address value along a path
//! (a check covers all accesses of its block through the same value), checks are short calls outside loops, jumps are as
//! short as possible. Whatever a check does not cover goes to Agave's interpreter, which runs up to the next entry.
//! RS_SHAPE bit 32768 selects it, RS_G2 its parts (default 51): 1 merge inside a block, 2 keep checks along a path,
//! 4 checks as calls outside loops, 8 checks as calls everywhere, 16 short instruction forms, 32 short jumps.
#![allow(missing_docs, static_mut_refs, clippy::all)]
use super::JitCompiler;
use crate::{
    ebpf::{self, Insn},
    elf::Executable,
    error::{EbpfError, ProgramResult, StableResult},
    interpreter::Interpreter,
    memory_region::{AccessType, MemoryMapping, MemoryRegion},
    prof,
    program::{BuiltinFunction, JitProgram},
    vm::{CallFrame, ContextObject, EbpfVm},
};
use std::{collections::HashMap, convert::{TryFrom, TryInto}, mem::offset_of};

const F_MERGE: u32 = 1;
const F_PATH: u32 = 2;
const F_CALLS: u32 = 4;
const F_ALLCALLS: u32 = 8;
const F_FORMS: u32 = 16;
const F_SHORT: u32 = 32;
/// memcpy, memcmp, memset, memmove without leaving the guest code
const F_MEM: u32 = 64;
mod mem;
pub use mem::selftest as mem_selftest;

// ---------------------------------------------------------------- state block, one per VM depth

/// number of the state word at rdi. The 16 words below it and the words 56..63 are reachable with a one-byte displacement,
/// the 8 words from rdi on are a row that never matches (guess 0), at rdi + 124 the guesses start
const ZERO: usize = 48;
pub const BIAS: usize = offset_of!(St, s) + 8 * ZERO;
const REG: usize = 0; // r0..r10
const UNITS: usize = 11;
const SAVE: usize = 12; // rbx rbp r12 r13 r14 r15
const DEEP: usize = 32; // host address of the deepest frame pointer so far
const DELTA: usize = 33; // stack: host minus guest address
const HEAP: usize = 34; // host address of the heap
const FNT: usize = 18; // pc -> offset of an entry with prologue, 0 = none
const CODE: usize = 19; // host address of the code
const VBASE: usize = 20; // guest address of the text
const BOUND: usize = 21; // end of the paged guest addresses
const LIMIT: usize = 22; // frame pointers above it are too deep
const FCPY: usize = 23; // the syscalls memcpy, memcmp, memset, memmove
const SYSR: usize = 27; // the way to a syscall
const COUNTI: usize = 28; // number of instructions of the program
const FIRSTB: usize = 29; // host address of its first block
const MCPY: usize = 35; // their native routines
const MLIM: usize = 39; // longest native call + 1, 0 = none
/// units of a memory syscall below MLIM bytes
const MBASE: i32 = 10;
/// host minus guest address of checked regions: words 40..48 and 56..63
const NTMP: usize = 15;
const fn tmp(i: usize) -> usize { if i < 8 { 40 + i } else { ZERO + i } }
const NS: usize = 64;
/// offsets from rdi: the row to try first for each page of the 35 address bits (4 bytes each: offset of the row from rdi, 0 = none),
/// changed by every miss; and the first row of each page, which changes only with the mapping
const GUESS: i32 = 124;
const FIRST: i32 = 128 + (1 << 24);

/// a row describes one region: start, host minus guest address, limits for spans of 1, 4 and 8 bytes (loads, stores)
const LO: i32 = 0;
const DL: i32 = 8;
const fn lim(j: usize, store: bool) -> i32 { (if store { 40 } else { 16 }) + 8 * j as i32 }
/// limit to compare with and what to add to the distance first
fn form(span: usize) -> (usize, i32) { match span { 1 => (0, 0), 4 => (1, 0), 8 => (2, 0), _ => (0, span as i32 - 1) } }
/// longest span of one check, longest loop with inline checks
pub static mut MAXSPAN: usize = 256;
pub static mut LOOP: usize = 64;
/// how many later accesses of the block a new check looks at, how often the short jumps are tried again
const LOOK: usize = 256;
const ROUNDS: usize = 24;
/// bytes per kind of code, weighted with the uses in RS_HOT
pub static CAT: std::sync::Mutex<[u64; 16]> = std::sync::Mutex::new([0; 16]);
const RW: usize = 8;
const ROW: usize = 8 * RW;
const ROWS: usize = 620;
const R_RO: usize = 2;
const R_STACK: usize = 3;
const R_HEAP: usize = 4;
/// second row of the heap: its written end. Row R_HEAP covers all of it for loads and its written start for stores
const R_HEAP2: usize = 5;
const R_IN: usize = 6;
const PAGE: u32 = 13;
const PAGES: usize = 5 << (32 - PAGE);
const HEAPPAGES: usize = 32;
/// always there and always writable
const HEAP_MIN: u64 = 32 * 1024;

#[repr(C, align(64))]
pub struct St {
    hsp: u64,
    gsp: u64,
    ra: u64,
    kind: u64,
    target: u64,
    info: u64,
    t: [u64; 13],
    cnt: [u64; 32],
    trace: u64,
    vm: u64,
    exe: u64,
    tables: u64,
    frames: u64,
    failed: u64,
    nrows: usize,
    npages: usize,
    ropages: usize,
    vseq: u64,
    gen: u64,
    /// how often this run has left the native code for the interpreter
    slows: u64,
    desc: [[u64; 3]; ROWS],
    rows: [Row; ROWS],
    s: [u64; NS],
}
#[repr(C, align(64))]
#[derive(Clone, Copy)]
struct Row([u64; RW]);
const _: () = assert!(BIAS % 64 == 0 && std::mem::size_of::<St>() == BIAS + 128 && std::mem::size_of::<Row>() == ROW);

const fn slot(i: usize) -> i32 { 8 * (i as i32 - ZERO as i32) }
const fn far(o: usize) -> i32 { o as i32 - BIAS as i32 }

// in-code counters (RS_COUNT), prof::SH[24..]
const N_BLOCK: usize = 0;
const N_INLINE: usize = 1;
const N_CHECK: usize = 2;
const N_USE: usize = 3;
const N_RELOAD: usize = 4;
const N_FRAME: usize = 5;
const N_HEAP: usize = 6;
const N_IMM: usize = 7;
const N_CALL: usize = 8;
const N_MISS: usize = 9;
const N_SECOND: usize = 10;
const N_DEEP: usize = 11;
const N_SPILL: usize = 12;
const N_CALLX: usize = 13;
const N_FPOUT: usize = 14;
// host counters
const H_SLOW: usize = 14;
const H_SLOWSTEPS: usize = 20;
const H_FIN: usize = 7;
const H_FINSTEPS: usize = 23;
const H_BUILD: usize = 15;
const H_ROWS: usize = 16;
const H_NOTRUN: usize = 21;
const H_FIRST: usize = 22;

/// where the slow path is entered: (kind, opcode, version, program, pc) -> (times, steps)
pub static SLOW: std::sync::Mutex<std::collections::BTreeMap<(u64, u8, u32, u64, u32), (u64, u64)>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// A merged check that does not fit sends its block to the interpreter, which costs about 300 ns. A program can be written so that this
/// happens in every round of a loop. After so many times in one run the interpreter finishes the run, and the next runs of the
/// program use a version without merged checks. 0 (tests): always that version, and never back from the interpreter.
pub static mut SLOWMAX: u64 = 1024;
/// up to this many instructions the second version of a program has a way in at every instruction
const ODDMAX: usize = 1 << 17;

/// RS_ODD=1 (tests): the first version has a way in at every instruction
pub static mut ODD: bool = false;
/// second versions made so far, by kind
pub static SECOND: [std::sync::atomic::AtomicU32; 2] = [const { std::sync::atomic::AtomicU32::new(0) }; 2];
impl Tables {
    #[cold]
    fn mark(&self, bit: u8) {
        let m = if self.owner == 0 { &self.marks } else { unsafe { &*(self.owner as *const std::sync::atomic::AtomicU8) } };
        m.fetch_or(bit, std::sync::atomic::Ordering::Relaxed);
    }
    /// the version that the marks ask for; None: it can not be compiled
    #[cold]
    #[inline(never)]
    fn other<C: ContextObject>(&self, exe: &Executable<C>, marks: u8) -> Option<&JitProgram> {
        let odd = marks & 2 != 0;
        self.second[odd as usize].get_or_init(|| {
            SECOND[odd as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut p = JitCompiler::<C>::new(exe).and_then(|c| c.g2_version(true, odd)).ok()?;
            p.g2.as_mut()?.owner = &raw const self.marks as usize;
            Some(Box::new(p))
        }).as_deref()
    }
}
#[derive(Default)]
pub struct Tables {
    /// second versions, made when a run asked for them: without merged checks; the same with a way in at every instruction
    second: [std::sync::OnceLock<Option<Box<JitProgram>>>; 2],
    /// what earlier runs asked for: 1 too many slow accesses, 2 an indirect call to an instruction without a way in
    marks: std::sync::atomic::AtomicU8,
    /// second version: address of the marks of the first version, which owns this one
    owner: usize,
    /// host address of the shared entry (0: the interpreter runs this program), offset of the first block
    enter: usize,
    first: u32,
    /// return offset -> pc after the call, sorted
    rets: Vec<(u32, u32)>,
    /// return offset of a check -> pc, units paid from pc on, sorted
    sites: Vec<(u32, u32, u32)>,
    /// numbered stops: pc, units paid from pc on
    stops: Vec<(u32, u32)>,
    /// blocks that may be entered from outside: pc -> offset, sorted
    ents: Vec<(u32, u32)>,
    /// calls, returns, syscalls: pc -> offset, sorted
    terms: Vec<(u32, u32)>,
    fnt: Vec<u32>,
    /// memcpy, memcmp, memset, memmove (all or none), host address of the way to a syscall
    mem: [usize; 4],
    sysr: usize,
    vbase: u64,
    heap: bool,
    heaphi: u32,
    nodes: usize,
    key: u64,
    /// code offsets: blocks that ran before, in the order of the layout
    hotb: (u32, u32),
    /// code lines (first, number; line 0 holds the first byte of the code) that a kind of instruction usually runs, and per kind its part of the list
    kr: Vec<(u32, u32)>,
    kx: Vec<(u32, u32)>,
}

// ---------------------------------------------------------------- assembler

const RAX: u8 = 0;
const RDX: u8 = 2;
const RBX: u8 = 3;
const RSP: u8 = 4;
const RSI: u8 = 6;
/// state block
const ST: u8 = 7;
/// instruction meter, 32 bits
const MT: u8 = 5;
/// scratch
const S1: u8 = 11;
const S2: u8 = 10;
const FP: u8 = 15;
const MAP: [u8; 11] = [0, 6, 2, 1, 8, 9, 3, 13, 14, 12, 15];

#[derive(Default)]
struct Asm { b: Vec<u8> }
impl Asm {
    fn p(&self) -> usize { self.b.len() }
    fn u8(&mut self, x: u8) { self.b.push(x); }
    fn by(&mut self, x: &[u8]) { self.b.extend_from_slice(x); }
    fn i32(&mut self, x: i32) { self.b.extend_from_slice(&x.to_le_bytes()); }
    fn rex(&mut self, w: bool, r: u8, x: u8, b: u8, force: bool) {
        let v = 0x40 | (w as u8) << 3 | (r >> 3) << 2 | (x >> 3) << 1 | b >> 3;
        if v != 0x40 || force { self.u8(v); }
    }
    /// op r/m, r between registers
    fn rr(&mut self, w: bool, op: &[u8], r: u8, m: u8, force: bool) { self.rex(w, r, 0, m, force); self.by(op); self.u8(0xc0 | (r & 7) << 3 | m & 7); }
    /// mov between registers
    fn mov(&mut self, d: u8, s: u8) { if d != s { self.rr(true, &[0x89], s, d, false); } }
    /// group 1: add 0, or 1, and 4, sub 5, xor 6, cmp 7
    fn ri(&mut self, w: bool, ext: u8, m: u8, v: i32) {
        self.rex(w, 0, 0, m, false);
        if v as i8 as i32 == v { self.by(&[0x83, 0xc0 | ext << 3 | m & 7, v as u8]); }
        else if m == RAX { self.u8(ext << 3 | 5); self.i32(v); }
        else { self.by(&[0x81, 0xc0 | ext << 3 | m & 7]); self.i32(v); }
    }
    /// shl 4, shr 5, sar 7
    fn sh(&mut self, w: bool, ext: u8, m: u8, n: u8) { self.rex(w, 0, 0, m, false); if n == 1 { self.by(&[0xd1, 0xc0 | ext << 3 | m & 7]); } else { self.by(&[0xc1, 0xc0 | ext << 3 | m & 7, n]); } }
    /// opcode with a memory operand [b + x * 2^sc + d]
    fn m(&mut self, w: bool, op: &[u8], r: u8, force: bool, b: u8, x: Option<(u8, u8)>, d: i32) {
        self.rex(w, r, x.map_or(0, |x| x.0), b, force);
        self.by(op);
        let md = if d == 0 && b & 7 != 5 { 0u8 } else if d as i8 as i32 == d { 1 } else { 2 };
        match x {
            None if b & 7 != 4 => self.u8(md << 6 | (r & 7) << 3 | b & 7),
            _ => { let (x, sc) = x.unwrap_or((4, 0)); self.u8(md << 6 | (r & 7) << 3 | 4); self.u8(sc << 6 | (x & 7) << 3 | b & 7); }
        }
        if md == 1 { self.u8(d as u8); } else if md == 2 { self.i32(d); }
    }
    fn ld(&mut self, r: u8, b: u8, d: i32) { self.m(true, &[0x8b], r, false, b, None, d); }
    fn st(&mut self, r: u8, b: u8, d: i32) { self.m(true, &[0x89], r, false, b, None, d); }
    fn lea(&mut self, r: u8, b: u8, d: i32) { if d == 0 { self.mov(r, b); } else { self.m(true, &[0x8d], r, false, b, None, d); } }
    fn movi(&mut self, r: u8, v: u64) {
        if v == 0 { self.rr(false, &[0x31], r, r, false); }
        else if v <= u32::MAX as u64 { self.rex(false, 0, 0, r, false); self.u8(0xb8 | r & 7); self.i32(v as i32); }
        else if v as i64 as i32 as i64 == v as i64 { self.rex(true, 0, 0, r, false); self.by(&[0xc7, 0xc0 | r & 7]); self.i32(v as i32); }
        else { self.rex(true, 0, 0, r, false); self.u8(0xb8 | r & 7); self.by(&v.to_le_bytes()); }
    }
    fn push(&mut self, r: u8) { self.rex(false, 0, 0, r, false); self.u8(0x50 | r & 7); }
    fn pop(&mut self, r: u8) { self.rex(false, 0, 0, r, false); self.u8(0x58 | r & 7); }
    fn ret(&mut self) { self.u8(0xc3); }
    /// the three jump forms with a 32-bit distance, returning the position after it
    fn jcc(&mut self, cc: u8) -> usize { self.by(&[0x0f, 0x80 | cc]); self.i32(0); self.p() }
    fn jmp(&mut self) -> usize { self.u8(0xe9); self.i32(0); self.p() }
    fn call(&mut self) -> usize { self.u8(0xe8); self.i32(0); self.p() }
    fn patch(&mut self, at: usize, to: usize) { let r = (to as i64 - at as i64) as i32; self.b[at - 4..at].copy_from_slice(&r.to_le_bytes()); }
    fn here(&mut self, at: usize) { let p = self.p(); self.patch(at, p); }
    fn jcc_to(&mut self, cc: u8, to: usize) { let a = self.jcc(cc); self.patch(a, to); }
    fn jmp_to(&mut self, to: usize) { let a = self.jmp(); self.patch(a, to); }
    fn cnt(&mut self, i: usize) { if unsafe { prof::COUNT } { self.m(true, &[0x83], 0, false, ST, None, far(offset_of!(St, cnt) + 8 * i)); self.u8(1); } }
    /// a Rust function with rdi = state block; rbp and the caller-saved registers are lost
    fn rust(&mut self, f: usize) {
        self.push(ST);
        self.mov(MT, RSP);
        self.ri(true, 4, RSP, -16);
        self.movi(RAX, f as u64);
        self.by(&[0xff, 0xd0]);
        self.mov(RSP, MT);
        self.pop(ST);
    }
    fn saved(&mut self, load: bool) { for (i, r) in [3u8, 5, 12, 13, 14, 15].iter().enumerate() { if load { self.ld(*r, ST, slot(SAVE + i)); } else { self.st(*r, ST, slot(SAVE + i)); } } }
    fn regs(&mut self, load: bool) {
        for i in 0..11 { if load { self.ld(MAP[i], ST, slot(REG + i)); } else { self.st(MAP[i], ST, slot(REG + i)); } }
        if load { self.m(false, &[0x8b], MT, false, ST, None, slot(UNITS)); } else { self.st(MT, ST, slot(UNITS)); }
    }
    fn push4(&mut self) { for i in 6..10 { self.push(MAP[i]); } }
    fn pop4(&mut self) { for i in (6..10).rev() { self.pop(MAP[i]); } }
}

// ---------------------------------------------------------------- blocks

#[derive(Clone, Copy, Debug, PartialEq)]
enum Term { Fall(usize), Ja, Jcc(usize), Call { target: usize, ret: usize }, Reg { r: usize, ret: usize }, Exit, Stop { pc: usize, next: usize } }
#[derive(Clone, Copy, Debug)]
struct Node { start: usize, end: usize, n: u32, term: Term, taken: Option<usize>, back: bool, sys: bool }

#[derive(Clone, Copy, PartialEq, Debug)]
struct Val { id: u32, c: i64 }
const V_CONST: u32 = 0;
const V_FP: u32 = 1;
#[derive(Clone, Copy)]
struct Fact { id: u32, lo: i64, hi: i64, store: bool, f: u32 }
#[derive(Clone)]
struct Path { v: [Val; 11], facts: Vec<Fact> }
#[derive(Clone, Copy, Debug)]
enum Acc {
    /// [r15 + d]
    Frame(i32),
    /// heap byte d
    Heap(i32),
    /// a load of read-only data
    Imm(u64),
    /// check span `j` from base + m on, then use fact f
    Check { m: i32, j: u16, store: bool, f: u32 },
    Use { f: u32 },
    /// r10 as the base, outside its frame
    FpOut { m: i32, j: u16, store: bool },
}

#[derive(Clone, Copy)]
enum To { Common(u32), Block(u32), Pro(u32), Cold(u32), Hot(u32) }
#[derive(Clone, Copy)]
enum Jump { None, To(u32), Cc(u8, u32, u32) }
#[derive(Clone, Copy)]
struct Out { h: (u32, u32), c: (u32, u32), hr: (u32, u32), cr: (u32, u32), body: u32, jump: Jump }

#[derive(Default)]
struct Common { fail: usize, sysr: usize, slow_ix: usize, slow_ra: usize, fin_ix: usize, finret: usize, deepr: usize, callxr: usize, firstr: usize, entry: usize, chkr: usize, chk: Vec<[usize; 2]> }

struct Gen<'x> {
    prog: &'x [u8],
    fl: u32,
    v3: bool,
    nodes: Vec<Node>,
    node_at: Vec<u32>,
    root: Vec<bool>,
    pro: Vec<bool>,
    inloop: Vec<bool>,
    vbase: u64,
    ro: (u64, &'x [u8]),
    heap: bool,
    /// end of the stores with a constant heap address
    heaphi: u32,
    // analysis
    acc: Vec<Acc>,
    acc_at: Vec<u32>,
    facts: Vec<(bool, u8)>,
    ids: u32,
    // emission
    h: Asm,
    c: Asm,
    hr: Vec<(u32, To)>,
    cr: Vec<(u32, To)>,
    rets: Vec<(u32, u32, u32)>,
    sites: Vec<(bool, u32, u32, u32, u32)>,
    stops: Vec<(u32, u32)>,
    terms: Vec<(u32, u32, u32)>,
    out: Vec<Out>,
    sh: &'static Shared,
    thunks: HashMap<usize, usize>,
    memf: [usize; 4],
    /// blocks in which every access gets its own check
    exact: Vec<bool>,
    bh: usize,
    bc: usize,
    k: usize,
    cur: Option<u32>,
    cat: [u64; 16],
    mark: usize,
}

/// loads and stores: base register, offset, size, is a store
fn mem_of(i: &Insn) -> Option<(usize, i64, u64, bool)> {
    let size = [4u64, 2, 1, 8][(i.opc >> 3 & 3) as usize];
    if i.opc & 0xe0 != 0x60 { return None; }
    match i.opc & 7 { 1 => Some((i.src as usize, i.off as i64, size, false)), 2 | 3 => Some((i.dst as usize, i.off as i64, size, true)), _ => None }
}
fn is_div(o: u8) -> bool { matches!(o, ebpf::DIV32_IMM | ebpf::DIV32_REG | ebpf::MOD32_IMM | ebpf::MOD32_REG | ebpf::DIV64_IMM | ebpf::DIV64_REG | ebpf::MOD64_IMM | ebpf::MOD64_REG) }
fn ilen(i: &Insn) -> usize { if i.opc == ebpf::LD_DW_IMM { 2 } else { 1 } }

impl<'x> Gen<'x> {
    fn on(&self, f: u32) -> bool { self.fl & f != 0 }
    fn insn(&self, pc: usize) -> Insn {
        let mut i = ebpf::get_insn_unchecked(self.prog, pc);
        if i.opc == ebpf::LD_DW_IMM { ebpf::augment_lddw_unchecked(self.prog, &mut i); }
        i
    }

    // ---- which address values are equal up to a constant

    fn fresh(&mut self) -> Val { self.ids += 1; Val { id: self.ids, c: 0 } }
    fn start(&mut self) -> Path { let mut v = [Val { id: V_FP, c: 0 }; 11]; for i in 0..10 { v[i] = self.fresh(); } Path { v, facts: vec![] } }
    fn vn(&mut self, v: &mut [Val; 11], i: &Insn) {
        let (d, s) = (i.dst as usize, i.src as usize);
        let k = |c: i64| Val { id: V_CONST, c };
        match i.opc {
            ebpf::LD_DW_IMM | ebpf::MOV64_IMM => v[d] = k(i.imm),
            ebpf::MOV32_IMM => v[d] = k(i.imm as u32 as i64),
            ebpf::MOV64_REG => v[d] = v[s],
            ebpf::ADD64_IMM => v[d].c = v[d].c.wrapping_add(i.imm),
            ebpf::SUB64_IMM => v[d].c = v[d].c.wrapping_sub(i.imm),
            ebpf::ADD64_REG if v[s].id == V_CONST => v[d].c = v[d].c.wrapping_add(v[s].c),
            ebpf::ADD64_REG if v[d].id == V_CONST => v[d] = Val { id: v[s].id, c: v[s].c.wrapping_add(v[d].c) },
            ebpf::SUB64_REG if v[s].id == V_CONST => v[d].c = v[d].c.wrapping_sub(v[s].c),
            o if matches!(o & 7, 0 | 1 | 4 | 7) => v[d] = self.fresh(),
            _ => {}
        }
    }

    /// decides what every access of block b does; `p` = what is known at its start, then at its end
    fn plan(&mut self, b: usize, p: &mut Path) {
        let nd = self.nodes[b];
        self.acc_at[b] = self.acc.len() as u32;
        // first the values, then the decisions
        let mut list: Vec<(usize, Val, u64, bool, Option<u8>)> = vec![]; // pc, value + offset, size, store; or a loss of the scratch register
        let mut pc = nd.start;
        while pc < nd.end {
            let i = self.insn(pc);
            if i.opc == ebpf::CALL_IMM || i.opc == ebpf::CALL_REG || i.opc == ebpf::EXIT { break; }
            if let Some((r, off, size, store)) = mem_of(&i) {
                let v = p.v[r];
                list.push((pc, Val { id: v.id, c: v.c.wrapping_add(off) }, size, store, Some(r as u8)));
            } else if is_div(i.opc) { list.push((pc, Val { id: 0, c: 0 }, 0, false, None)); }
            let mut v = p.v;
            self.vn(&mut v, &i);
            p.v = v;
            pc += ilen(&i);
        }
        let mut cur: Option<u32> = None;
        for x in 0..list.len() {
            let (pc, v, size, store, base) = list[x];
            let Some(base) = base else { cur = None; continue };
            let (lo, hi) = (v.c, v.c.wrapping_add(size as i64));
            if v.id == V_FP && (-4096..0).contains(&lo) && hi <= 0 { self.acc.push(Acc::Frame(lo as i32)); continue; }
            if v.id == V_CONST && lo > 0 && hi > lo {
                let a = lo as u64;
                if a >= ebpf::MM_HEAP_START && a + size <= ebpf::MM_HEAP_START + HEAP_MIN { self.heap = true; if store { self.heaphi = self.heaphi.max((a - ebpf::MM_HEAP_START + size) as u32); } self.acc.push(Acc::Heap((a - ebpf::MM_HEAP_START) as i32)); cur = None; continue; }
                if !store && a >= self.ro.0 && a + size <= self.ro.0 + self.ro.1.len() as u64 {
                    let o = (a - self.ro.0) as usize;
                    let mut w = [0u8; 8];
                    w[..size as usize].copy_from_slice(&self.ro.1[o..o + size as usize]);
                    self.acc.push(Acc::Imm(u64::from_le_bytes(w)));
                    continue;
                }
            }
            if base == 10 { self.acc.push(Acc::FpOut { m: self.insn(pc).off as i32, j: size as u16, store }); cur = None; continue; }
            if let Some(f) = p.facts.iter().find(|f| f.id == v.id && f.lo <= lo && hi <= f.hi && lo < hi && (f.store || !store)) {
                if cur != Some(f.f) { self.facts[f.f as usize].0 = true; cur = Some(f.f); }
                self.acc.push(Acc::Use { f: f.f });
                continue;
            }
            // a new check: the hull of all later accesses of this block through the same value
            let (mut a, mut z, mut w) = (lo, hi, store);
            if self.on(F_MERGE) && lo < hi && !self.exact[b] {
                for y in list[x + 1..].iter().take(LOOK) {
                    if y.4.is_none() || y.1.id != v.id || y.4 == Some(10) { continue; }
                    let (l2, h2) = (y.1.c, y.1.c.wrapping_add(y.2 as i64));
                    if l2 >= h2 { continue; }
                    let (na, nz) = (a.min(l2), z.max(h2));
                    if (nz as i128 - na as i128) <= unsafe { MAXSPAN } as i128 { a = na; z = nz; w |= y.3; }
                }
            }
            // fewer different spans: start at a multiple of 8 from the register if the span is long
            if z - a > 8 { let d = (a - (lo - self.insn(pc).off as i64)) & 7; if z - a + d <= unsafe { MAXSPAN } as i64 { a -= d; } }
            let j = (z - a) as u16;
            let f = self.facts.len() as u32;
            let s = (f as usize % NTMP) as u8;
            self.facts.push((false, s));
            let fs = &self.facts;
            p.facts.retain(|g| fs[g.f as usize].1 != s);
            p.facts.push(Fact { id: v.id, lo: a, hi: z, store: w, f });
            let m = self.insn(pc).off as i64 + (a - lo);
            self.acc.push(Acc::Check { m: m as i32, j, store: w, f });
            cur = Some(f);
            if !self.on(F_MERGE) { p.facts.clear(); }
        }
    }

    /// walks the trees of blocks that have one way in
    fn analyse(&mut self) {
        let nn = self.nodes.len();
        self.acc_at = vec![u32::MAX; nn];
        let mut stack: Vec<(usize, Path)> = vec![];
        for r in 0..nn {
            if !self.root[r] { continue; }
            let p = self.start();
            stack.push((r, p));
            while let Some((b, mut p)) = stack.pop() {
                self.plan(b, &mut p);
                if !self.on(F_PATH) { p.facts.clear(); }
                let nd = self.nodes[b];
                let mut go = |g: &Self, t: usize| { if t < g.node_at.len() - 2 { let x = g.node_at[t] as usize; if !g.root[x] { stack.push((x, p.clone())); } } };
                match nd.term { Term::Fall(f) | Term::Jcc(f) if !nd.sys => go(self, f), _ => {} }
                if let Some(t) = nd.taken { go(self, t); }
            }
        }
        // left over: blocks in circles that nothing enters; they get their own start
        for b in 0..nn { if self.acc_at[b] == u32::MAX { self.root[b] = true; let mut p = self.start(); self.plan(b, &mut p); } }
    }

    // ---- code of one block

    /// books the bytes since the last call under kind c: 0 prologue 1 budget 2 frame 3 heap 4 constant load 5 check (called)
    /// 6 check (inline) 7 access after a check 8 access of an earlier check 9 lddw 10 alu 11 call 12 syscall 13 exit 14 compare 15 jumps
    fn book(&mut self, c: usize) { let p = self.h.p(); self.cat[c] += (p - self.mark) as u64; self.mark = p; }
    fn stop_ix(&mut self, pc: usize, refund: u32) -> i32 { self.stops.push((pc as u32, refund)); self.stops.len() as i32 - 1 }
    fn hrel(&mut self, at: usize, to: To) { self.hr.push(((at - self.bh) as u32, to)); }
    fn crel(&mut self, at: usize, to: To) { self.cr.push(((at - self.bc) as u32, to)); }
    /// conditional jump to the cold part that is written next
    fn to_cold(&mut self, cc: u8) { let a = self.h.jcc(cc); let c = (self.c.p() - self.bc) as u32; self.hrel(a, To::Cold(c)); }
    fn cold_back(&mut self) { let a = self.c.jmp(); let h = (self.h.p() - self.bh) as u32; self.crel(a, To::Hot(h)); }
    /// guest r10 as a value
    fn fp_to(&mut self, d: u8) { self.h.mov(d, FP); self.h.m(true, &[0x2b], d, false, ST, None, slot(DELTA)); }
    fn hcall(&mut self, to: usize) -> u32 { let a = self.h.call(); self.hrel(a, To::Common(to as u32)); (a - self.bh) as u32 }

    /// r11 = host minus guest address for the span that starts at guest address r11
    fn check(&mut self, j: u16, store: bool, pc: usize, refund: u32) {
        let to = self.sh.cm.chk[2 * j as usize + store as usize];
        let inline = !self.on(F_ALLCALLS) && !(self.on(F_CALLS) && !self.inloop[self.k]);
        if inline {
            self.h.cnt(N_INLINE);
            row_of(&mut self.h);
            let x = row_test(&mut self.h, j, store);
            for a in x.iter().copied().flatten() { let c = (self.c.p() - self.bc) as u32; self.hrel(a, To::Cold(c)); }
            let a = self.c.call();
            self.crel(a, To::Common(to[1] as u32));
            self.sites.push((true, self.k as u32, (a - self.bc) as u32, pc as u32, refund));
            let a = self.c.jmp();
            self.h.m(true, &[0x8b], S1, false, ST, Some((S2, 0)), DL);
            let h = (self.h.p() - self.bh) as u32;
            self.crel(a, To::Hot(h));
            self.book(6);
        } else {
            self.h.cnt(N_CHECK);
            let r = self.hcall(to[0]);
            self.book(5);
            self.sites.push((false, self.k as u32, r, pc as u32, refund));
        }
    }

    /// checking build: compares one host address with Agave's translation
    fn check_site(&mut self, host: (u8, Option<(u8, u8)>, i32), guest: (u8, i32), size: u64, store: bool, pc: usize, fresh: bool) {
        if !unsafe { prof::CHECK } { return; }
        let t = |i: usize| far(offset_of!(St, t) + 8 * i);
        self.h.st(S1, ST, t(0));
        self.h.m(true, &[0x8d], S1, false, host.0, host.1, host.2);
        self.h.st(S1, ST, t(1));
        if guest.0 == FP { self.h.lea(S1, FP, guest.1); self.h.m(true, &[0x2b], S1, false, ST, None, slot(DELTA)); }
        else if guest.0 == ST { self.h.movi(S1, ebpf::MM_HEAP_START + guest.1 as u64); }
        else { self.h.lea(S1, guest.0, guest.1); }
        self.h.st(S1, ST, t(2));
        self.h.m(true, &[0xc7], 0, false, ST, None, far(offset_of!(St, info)));
        self.h.i32((size as i32) | (store as i32) << 4 | (pc as i32 & 0x3ffffff) << 5 | (fresh as i32) << 31);
        self.h.ld(S1, ST, t(0));
        self.hcall(self.sh.cm.chkr);
    }

    fn mem(&mut self, i: &Insn, pc: usize, refund: u32, a: Acc) {
        let (base, off, size, store) = mem_of(i).unwrap();
        let b = MAP[base];
        let d = MAP[i.dst as usize];
        // the operand
        let op: (u8, Option<(u8, u8)>, i32);
        let guest: (u8, i32);
        match a {
            Acc::Imm(v) => { self.h.cnt(N_IMM); self.h.movi(d, v); return; }
            Acc::Frame(o) => { self.h.cnt(N_FRAME); op = (FP, None, o); guest = (FP, o); }
            Acc::Heap(o) => { self.h.cnt(N_HEAP); self.h.ld(S1, ST, slot(HEAP)); self.cur = None; op = (S1, None, o); guest = (ST, o); }
            Acc::FpOut { m, j, store } => {
                self.h.cnt(N_FPOUT);
                self.h.lea(S1, FP, m);
                self.h.m(true, &[0x2b], S1, false, ST, None, slot(DELTA));
                self.check(j, store, pc, refund);
                self.h.rr(true, &[0x01], FP, S1, false);
                self.h.m(true, &[0x2b], S1, false, ST, None, slot(DELTA));
                self.cur = None;
                op = (S1, None, off as i32);
                guest = (FP, off as i32);
            }
            Acc::Check { m, j, store, f } => {
                self.h.lea(S1, b, m);
                self.check(j, store, pc, refund);
                let (spill, s) = self.facts[f as usize];
                if spill { self.h.cnt(N_SPILL); self.h.st(S1, ST, slot(tmp(s as usize))); }
                self.cur = Some(f);
                op = (S1, Some((b, 0)), off as i32);
                guest = (b, off as i32);
            }
            Acc::Use { f } => {
                if self.cur != Some(f) {
                    let (spill, s) = self.facts[f as usize];
                    assert!(spill);
                    self.h.cnt(N_RELOAD);
                    self.h.ld(S1, ST, slot(tmp(s as usize)));
                    self.cur = Some(f);
                } else { self.h.cnt(N_USE); }
                op = (S1, Some((b, 0)), off as i32);
                guest = (b, off as i32);
            }
        }
        self.check_site(op, guest, size, store, pc, matches!(a, Acc::Check { .. } | Acc::FpOut { .. }));
        let h = &mut self.h;
        if !store {
            match size {
                1 => h.m(false, &[0x0f, 0xb6], d, false, op.0, op.1, op.2),
                2 => h.m(false, &[0x0f, 0xb7], d, false, op.0, op.1, op.2),
                4 => h.m(false, &[0x8b], d, false, op.0, op.1, op.2),
                _ => h.m(true, &[0x8b], d, false, op.0, op.1, op.2),
            }
            // the value of the base register may be gone, the difference in r11 is still right
            return;
        }
        if i.opc & 7 == 2 {
            if size == 2 { h.u8(0x66); }
            h.m(size == 8, &[if size == 1 { 0xc6 } else { 0xc7 }], 0, false, op.0, op.1, op.2);
            match size { 1 => h.u8(i.imm as u8), 2 => h.by(&(i.imm as u16).to_le_bytes()), _ => h.i32(i.imm as i32) }
            return;
        }
        let mut s = MAP[i.src as usize];
        if i.src == 10 { self.fp_to(S2); s = S2; }
        let h = &mut self.h;
        if size == 2 { h.u8(0x66); }
        h.m(size == 8, &[if size == 1 { 0x88 } else { 0x89 }], s, size == 1 && (4..8).contains(&s), op.0, op.1, op.2);
    }

    fn div(&mut self, i: &Insn, pc: usize, refund: u32) {
        let w = i.opc & 7 == 7;
        let rem = i.opc & 0xf0 == ebpf::BPF_MOD;
        let d = MAP[i.dst as usize];
        let reg = i.opc & 8 != 0;
        if !reg {
            let v = if w { i.imm as u64 } else { i.imm as u32 as u64 };
            if self.on(F_FORMS) && v.is_power_of_two() {
                let k = v.trailing_zeros() as u8;
                if rem {
                    if v - 1 <= i32::MAX as u64 { if v == 1 { self.h.movi(d, 0); } else { self.h.ri(false, 4, d, (v - 1) as i32); } return; }
                } else {
                    if k > 0 { self.h.sh(w, 5, d, k); } else if !w { self.h.rr(false, &[0x89], d, d, false); }
                    return;
                }
            }
            self.h.movi(S1, v);
        } else {
            let mut s = MAP[i.src as usize];
            if i.src == 10 { self.fp_to(S2); s = S2; }
            self.h.mov(S1, s);
            self.h.rr(w, &[0x85], S1, S1, false);
            self.to_cold(4);
            let x = self.stop_ix(pc, refund);
            self.c.movi_ix(x);
            let a = self.c.jmp();
            self.crel(a, To::Common(self.sh.cm.slow_ix as u32));
        }
        self.cur = None;
        let h = &mut self.h;
        h.push(RAX);
        h.push(RDX);
        h.mov(RAX, d);
        h.rr(false, &[0x31], RDX, RDX, false);
        h.rr(w, &[0xf7], 6, S1, false);
        h.mov(S1, if rem { RDX } else { RAX });
        h.pop(RDX);
        h.pop(RAX);
        h.mov(d, S1);
    }

    /// arithmetic; returns the number of guest instructions taken
    fn alu(&mut self, i: &Insn, pc: usize, end: usize, refund: u32) -> usize {
        let w = i.opc & 7 == 7;
        let d = MAP[i.dst as usize];
        let reg = i.opc & 8 != 0;
        let forms = self.on(F_FORMS);
        let next = if forms && pc + 1 < end { Some(self.insn(pc + 1)) } else { None };
        if is_div(i.opc) { self.div(i, pc, refund); return 1; }
        // mov64 d, s; add64 d, imm
        if i.opc == ebpf::MOV64_REG {
            if let Some(x) = next.as_ref().filter(|x| x.opc == ebpf::ADD64_IMM && x.dst == i.dst && x.imm as i32 as i64 == x.imm) {
                if i.src == 10 { self.h.lea(d, FP, x.imm as i32); self.h.m(true, &[0x2b], d, false, ST, None, slot(DELTA)); }
                else { self.h.lea(d, MAP[i.src as usize], x.imm as i32); }
                return 2;
            }
            if i.src == 10 { self.fp_to(d); } else { self.h.mov(d, MAP[i.src as usize]); }
            return 1;
        }
        // lsh64 d, k; rsh64 or arsh64 d, k
        if i.opc == ebpf::LSH64_IMM {
            if let Some(x) = next.as_ref().filter(|x| x.dst == i.dst && x.imm == i.imm) {
                if x.opc == ebpf::RSH64_IMM { match i.imm {
                    32 => { self.h.rr(false, &[0x89], d, d, false); return 2; }
                    48 => { self.h.rr(false, &[0x0f, 0xb7], d, d, false); return 2; }
                    56 => { self.h.rr(false, &[0x0f, 0xb6], d, d, (4..8).contains(&d)); return 2; }
                    _ => {}
                } }
                if x.opc == ebpf::ARSH64_IMM && i.imm == 32 { self.h.rr(true, &[0x63], d, d, false); return 2; }
            }
        }
        let mut s = 0;
        if reg && !matches!(i.opc, ebpf::BE) { s = MAP[i.src as usize]; if i.src == 10 { self.fp_to(S2); s = S2; } }
        let h = &mut self.h;
        let sx = |h: &mut Asm| h.rr(true, &[0x63], d, d, false);
        match i.opc & 0xf0 {
            ebpf::BPF_ADD | ebpf::BPF_SUB => {
                let sub = i.opc & 0xf0 == ebpf::BPF_SUB;
                if reg { h.rr(w, &[if sub { 0x29 } else { 0x01 }], s, d, false); } else { h.ri(w, if sub { 5 } else { 0 }, d, i.imm as i32); }
                if !w { sx(h); }
            }
            ebpf::BPF_MUL => {
                if reg { h.rr(w, &[0x0f, 0xaf], d, s, false); }
                else {
                    let v = i.imm as i32;
                    let short = v as i8 as i32 == v;
                    h.rr(w, &[if short { 0x6b } else { 0x69 }], d, d, false);
                    if short { h.u8(v as u8); } else { h.i32(v); }
                }
                if !w { sx(h); }
            }
            ebpf::BPF_OR => if reg { h.rr(w, &[0x09], s, d, false); } else { h.ri(w, 1, d, i.imm as i32); if !w && i.imm == 0 { h.rr(false, &[0x89], d, d, false); } },
            ebpf::BPF_XOR => if reg { h.rr(w, &[0x31], s, d, false); } else { h.ri(w, 6, d, i.imm as i32); },
            ebpf::BPF_AND => {
                if reg { h.rr(w, &[0x21], s, d, false); }
                else {
                    let v = i.imm as i32;
                    if forms && v == 0xff { h.rr(false, &[0x0f, 0xb6], d, d, (4..8).contains(&d)); }
                    else if forms && v == 0xffff { h.rr(false, &[0x0f, 0xb7], d, d, false); }
                    else { h.ri(w && !(forms && v >= 0), 4, d, v); }
                }
            }
            ebpf::BPF_MOV => { // 64-bit register moves are above
                if reg { h.rr(false, &[0x89], s, d, false); }
                else { h.movi(d, if w { i.imm as u64 } else { i.imm as u32 as u64 }); }
            }
            ebpf::BPF_LSH | ebpf::BPF_RSH | ebpf::BPF_ARSH => {
                let k = i.opc & 0xf0;
                if reg { // shlx, shrx, sarx
                    let pp = if k == ebpf::BPF_LSH { 1u8 } else if k == ebpf::BPF_RSH { 3 } else { 2 };
                    let hi = (d >> 3) ^ 1;
                    h.by(&[0xc4, hi << 7 | 1 << 6 | hi << 5 | 2, (w as u8) << 7 | (s ^ 15) << 3 | pp, 0xf7, 0xc0 | (d & 7) << 3 | d & 7]);
                } else {
                    let n = i.imm as u8 & if w { 63 } else { 31 };
                    let ext = if k == ebpf::BPF_LSH { 4 } else if k == ebpf::BPF_RSH { 5 } else { 7 };
                    if n != 0 { h.sh(w, ext, d, n); } else if !w { h.rr(false, &[0x89], d, d, false); }
                }
            }
            ebpf::BPF_NEG => h.rr(w, &[0xf7], 3, d, false),
            ebpf::BPF_END => {
                if i.opc == ebpf::LE { match i.imm { 16 => h.rr(false, &[0x0f, 0xb7], d, d, false), 32 => h.rr(false, &[0x89], d, d, false), _ => {} } }
                else {
                    h.rex(i.imm == 64, 0, 0, d, false);
                    h.by(&[0x0f, 0xc8 | d & 7]);
                    if i.imm == 16 { h.sh(false, 5, d, 16); }
                }
            }
            _ => unreachable!("opcode {:x}", i.opc),
        }
        1
    }

    /// flags of a conditional jump; returns the x86 condition
    fn cond(&mut self, i: &Insn) -> u8 {
        let w = i.opc & 7 == 5;
        let reg = i.opc & 8 != 0;
        let mut d = MAP[i.dst as usize];
        if i.dst == 10 { self.fp_to(S2); d = S2; }
        let test = i.opc & 0xf0 == ebpf::BPF_JSET;
        if reg {
            let mut s = MAP[i.src as usize];
            if i.src == 10 { self.fp_to(S2); s = S2; }
            self.h.rr(w, &[if test { 0x85 } else { 0x39 }], s, d, false);
        } else {
            let v = i.imm as i32;
            if test {
                if self.on(F_FORMS) && (1..256).contains(&v) { self.h.rex(false, 0, 0, d, (4..8).contains(&d)); self.h.by(&[0xf6, 0xc0 | d & 7, v as u8]); }
                else { self.h.rr(w, &[0xf7], 0, d, false); self.h.i32(v); }
            } else if v == 0 && self.on(F_FORMS) { self.h.rr(w, &[0x85], d, d, false); }
            else { self.h.ri(w, 7, d, v); }
        }
        match i.opc & 0xf0 {
            ebpf::BPF_JEQ => 4, ebpf::BPF_JGT => 7, ebpf::BPF_JGE => 3, ebpf::BPF_JLT => 2, ebpf::BPF_JLE => 6, ebpf::BPF_JSET | ebpf::BPF_JNE => 5,
            ebpf::BPF_JSGT => 15, ebpf::BPF_JSGE => 13, ebpf::BPF_JSLT => 12, ebpf::BPF_JSLE => 14, _ => unreachable!(),
        }
    }

    fn stop(&mut self, pc: usize) { let x = self.stop_ix(pc, 0); self.h.movi_ix(x); let a = self.h.jmp(); self.hrel(a, To::Common(self.sh.cm.slow_ix as u32)); }
    fn ret_mark(&mut self, pc: usize) { let o = (self.h.p() - self.bh) as u32; self.rets.push((self.k as u32, o, pc as u32)); }

    fn block(&mut self, k: usize, sys: &HashMap<usize, usize>) {
        let nd = self.nodes[k];
        let n = self.prog.len() / 8;
        self.k = k;
        self.bh = self.h.p();
        self.bc = self.c.p();
        self.cur = None;
        let (hr0, cr0) = (self.hr.len() as u32, self.cr.len() as u32);
        if self.pro[k] {
            self.h.cnt(N_CALL);
            self.h.push4();
            self.h.ri(true, 0, FP, 4096);
            self.h.m(true, &[0x3b], FP, false, ST, None, slot(DEEP));
            self.to_cold(7);
            let a = self.c.call();
            self.crel(a, To::Common(self.sh.cm.deepr as u32));
            self.cold_back();
        }
        let body = (self.h.p() - self.bh) as u32;
        self.cat = [0; 16];
        self.mark = self.bh;
        self.book(0);
        self.h.cnt(N_BLOCK);
        if unsafe { prof::BTRACE } {
            self.h.ld(S1, ST, far(offset_of!(St, trace)));
            self.h.m(false, &[0x80], 1, false, S1, None, k as i32 / 8);
            self.h.u8(1 << (k % 8));
        }
        if nd.n > 0 {
            self.h.ri(false, 5, MT, nd.n as i32);
            if nd.back || self.pro[k] {
                self.to_cold(8);
                let x = self.stop_ix(nd.start, nd.n);
                self.c.movi_ix(x);
                let a = self.c.jmp();
                self.crel(a, To::Common(self.sh.cm.fin_ix as u32));
            }
        }
        self.book(1);
        let mut ai = self.acc_at[k] as usize;
        let mut pc = nd.start;
        let mut left = nd.n; // instructions of this block from pc on
        let mut jump = Jump::None;
        let at = |g: &Self, pc: usize| g.node_at[pc];
        while pc < nd.end {
            let i = self.insn(pc);
            let l = ilen(&i);
            if mem_of(&i).is_some() {
                let a = self.acc[ai];
                ai += 1;
                self.mem(&i, pc, left, a);
                self.book(match a { Acc::Frame(_) => 2, Acc::Heap(_) => 3, Acc::Imm(_) => 4, Acc::Use { .. } => 8, _ => 7 });
            } else if i.opc == ebpf::LD_DW_IMM { self.h.movi(MAP[i.dst as usize], i.imm as u64); }
            else if matches!(i.opc & 7, 4 | 7) {
                let k = self.alu(&i, pc, nd.end, left);
                if k == 2 { pc += 1; left -= 1; }
            } else if i.opc == ebpf::JA { /* below */ }
            else if i.opc == ebpf::CALL_IMM && nd.sys {
                self.terms.push((pc as u32, k as u32, (self.h.p() - self.bh) as u32));
                let f = sys[&pc];
                if let Some(i) = self.memf.iter().position(|x| *x == f) { self.h.by(&[0xff, 0x57, slot(MCPY + i) as i8 as u8]); }
                else { let o = self.thunks[&f]; self.hcall(o); }
                self.ret_mark(pc + 1);
            } else if matches!(i.opc, ebpf::CALL_IMM | ebpf::CALL_REG | ebpf::EXIT) {
                self.terms.push((pc as u32, k as u32, (self.h.p() - self.bh) as u32));
            } else {
                let cc = self.cond(&i);
                let Term::Jcc(f) = nd.term else { unreachable!() };
                let t = nd.taken.unwrap();
                jump = Jump::Cc(cc, at(self, t), if f < n { at(self, f) } else { u32::MAX });
            }
            if mem_of(&i).is_none() { self.book(if i.opc == ebpf::LD_DW_IMM { 9 } else if matches!(i.opc & 7, 4 | 7) { 10 } else if nd.sys { 12 } else { 14 }); }
            pc += l;
            left -= 1;
        }
        match nd.term {
            Term::Fall(f) => { if f >= n { self.stop(f); } else { jump = Jump::To(at(self, f)); } }
            Term::Ja => jump = Jump::To(at(self, nd.taken.unwrap())),
            Term::Jcc(f) => if f >= n {
                // the program ends behind a conditional jump
                let Jump::Cc(cc, t, _) = jump else { unreachable!() };
                let a = self.h.jcc(cc);
                self.hrel(a, To::Block(t));
                self.stop(f);
                jump = Jump::None;
            },
            Term::Stop { pc, .. } => self.stop(pc),
            Term::Call { target, ret } => {
                let a = self.h.call();
                self.hrel(a, To::Pro(at(self, target)));
                self.ret_mark(ret);
                if ret >= n { self.stop(ret); } else { jump = Jump::To(at(self, ret)); }
            }
            Term::Reg { r, ret } => {
                self.h.cnt(N_CALLX);
                if r == 10 { self.fp_to(S1); } else { self.h.mov(S1, MAP[r]); }
                self.hcall(self.sh.cm.callxr);
                self.ret_mark(ret);
                if ret >= n { self.stop(ret); } else { jump = Jump::To(at(self, ret)); }
            }
            Term::Exit => {
                self.h.pop4();
                self.h.ri(true, 5, FP, 4096);
                self.h.ret();
            }
        }
        self.book(if matches!(nd.term, Term::Exit) { 13 } else { 11 });
        self.out[k] = Out {
            h: (self.bh as u32, self.h.p() as u32), c: (self.bc as u32, self.c.p() as u32),
            hr: (hr0, self.hr.len() as u32), cr: (cr0, self.cr.len() as u32), body, jump,
        };
    }
}
impl Asm {
    fn movi_ix(&mut self, x: i32) { self.by(&[0x41, 0xbb]); self.i32(x); }
}

/// r10 = the guess for the page of guest address r11: a row, as an offset from rdi
fn row_of(a: &mut Asm) {
    a.by(&[0xc4, 0x43, 0xfb, 0xf0, 0xd3, PAGE as u8]); // rorx r10, r11, PAGE
    a.ri(false, 4, S2, (1 << 22) - 1);
    a.m(true, &[0x63], S2, false, ST, Some((S2, 2)), GUESS);
}
/// r11 = guest address of the span -> r11 = distance of its last byte (first byte for 1, 4, 8) from the start of row r10;
/// jumps away if the span is not inside the region
fn row_test(a: &mut Asm, j: u16, store: bool) -> [Option<usize>; 2] {
    let (l, add) = form(j as usize);
    a.m(true, &[0x2b], S1, false, ST, Some((S2, 0)), LO);
    let c = if add != 0 { a.ri(true, 0, S1, add); Some(a.jcc(2)) } else { None };
    a.m(true, &[0x3b], S1, false, ST, Some((S2, 0)), lim(l, store));
    [c, Some(a.jcc(3))]
}
/// takes row_test back: r11 = guest address
fn row_undo(a: &mut Asm, j: u16) {
    let (_, add) = form(j as usize);
    if add != 0 { a.ri(true, 5, S1, add); }
    a.m(true, &[0x03], S1, false, ST, Some((S2, 0)), LO);
}

/// The routines that all programs use: once per process, at the start of the arena, so that every program reaches them with a 32-bit distance.
struct Shared { base: usize, cm: Common, thunks: std::sync::Mutex<HashMap<usize, usize>> }
fn shared<C: ContextObject>(known: impl Iterator<Item = usize>) -> Option<&'static Shared> {
    static ALL: std::sync::Mutex<Vec<([usize; 5], &'static Shared)>> = std::sync::Mutex::new(vec![]);
    let key = [g2_sys::<C> as usize, g2_slow::<C> as usize, g2_finish::<C> as usize, g2_first::<C> as usize, g2_check::<C> as usize];
    let mut all = ALL.lock().unwrap();
    if let Some(x) = all.iter().find(|x| x.0 == key) { return Some(x.1); }
    let mut a = Asm::default();
    let mut cm = common::<C>(&mut a);
    let mut th = HashMap::new();
    for f in known { th.entry(f).or_insert_with(|| { let at = a.p(); a.thunk(f); a.jmp_to(cm.sysr); a.u8(0xcc); at }); }
    let (base, code) = prof::arena2(a.p(), |_, to| to.copy_from_slice(&a.b))?;
    std::mem::forget(code);
    let base = base as usize;
    if unsafe { prof::PROF || prof::CHECK } { prof::MAPS.lock().unwrap().push(prof::Map { base, len: a.p(), first: a.p(), tail: a.p(), anchors: vec![], pcs: vec![], ops: vec![] }); }
    cm.chk.shrink_to_fit();
    let s: &'static Shared = Box::leak(Box::new(Shared { base, cm, thunks: th.into() }));
    all.push((key, s));
    Some(s)
}
impl Shared {
    /// the way to syscall f, as a distance from `base`
    fn thunk(&self, f: usize) -> Option<usize> {
        let mut all = self.thunks.lock().unwrap();
        if let Some(x) = all.get(&f) { return Some(*x); }
        let (p, code) = prof::arena2(16, |p, to| {
            let mut a = Asm::default();
            a.thunk(f);
            a.jmp();
            let at = a.p();
            a.b[at - 4..].copy_from_slice(&i32::try_from((self.base + self.cm.sysr) as i64 - (p + at) as i64).unwrap().to_le_bytes());
            a.u8(0xcc);
            to.copy_from_slice(&a.b);
        })?;
        std::mem::forget(code);
        all.insert(f, p as usize - self.base);
        Some(p as usize - self.base)
    }
}
impl Asm {
    /// 10 bytes, a jump follows
    fn thunk(&mut self, f: usize) { self.rex(true, 0, 0, S2, false); self.u8(0xb8 | S2 & 7); self.by(&(f as u64).to_le_bytes()); }
}
fn common<C: ContextObject>(a: &mut Asm) -> Common {
    let mut m = Common::default();
    let o = |x: usize| far(x);
    let store32 = |a: &mut Asm, d: i32, v: i32| { a.m(false, &[0xc7], 0, false, ST, None, d); a.i32(v); };
    let ud2 = |a: &mut Asm| { while a.p() % 16 != 0 { a.u8(0xcc); } };
    // a handler has set the result: drop the guest frames
    m.fail = a.p();
    a.ld(RSP, ST, o(offset_of!(St, hsp)));
    a.saved(true);
    a.ret();
    ud2(a);
    // syscall: r10 = function, return address on top
    m.sysr = a.p();
    a.ld(S1, RSP, 0);
    a.st(S1, ST, o(offset_of!(St, ra)));
    for i in 1..6 { a.st(MAP[i], ST, slot(REG + i)); }
    a.st(MT, ST, slot(UNITS));
    a.mov(RSI, S2);
    a.rust(g2_sys::<C> as usize);
    a.rr(false, &[0x85], RAX, RAX, false);
    a.jcc_to(5, m.fail);
    for i in 0..6 { a.ld(MAP[i], ST, slot(REG + i)); }
    a.m(false, &[0x8b], MT, false, ST, None, slot(UNITS));
    a.ret();
    ud2(a);
    // the interpreter up to the next entry: r11 = number of the stop, or the return address of a check
    m.slow_ix = a.p();
    store32(a, o(offset_of!(St, kind)), 0);
    let j = a.jmp();
    m.slow_ra = a.p();
    store32(a, o(offset_of!(St, kind)), 1);
    a.here(j);
    a.st(S1, ST, o(offset_of!(St, ra)));
    a.regs(false);
    a.st(RSP, ST, o(offset_of!(St, gsp)));
    a.rust(g2_slow::<C> as usize);
    a.rr(false, &[0x85], RAX, RAX, false);
    a.jcc_to(5, m.fail);
    a.regs(true);
    a.m(false, &[0xff], 4, false, ST, None, o(offset_of!(St, target)));
    ud2(a);
    // the interpreter to the end: r11 = number of the stop, or from the call whose return address is on top
    m.fin_ix = a.p();
    store32(a, o(offset_of!(St, kind)), 2);
    let j = a.jmp();
    m.finret = a.p();
    a.pop(S1);
    store32(a, o(offset_of!(St, kind)), 3);
    a.here(j);
    a.st(S1, ST, o(offset_of!(St, ra)));
    a.regs(false);
    a.st(RSP, ST, o(offset_of!(St, gsp)));
    a.rust(g2_finish::<C> as usize);
    a.jmp_to(m.fail);
    ud2(a);
    // a new deepest frame, called from a prologue
    m.deepr = a.p();
    a.cnt(N_DEEP);
    a.m(true, &[0x3b], FP, false, ST, None, slot(LIMIT));
    let full = a.jcc(7);
    a.st(FP, ST, slot(DEEP));
    for k in 0..3 { a.m(true, &[0x81], 0, false, ST, None, far(offset_of!(St, rows) + R_STACK * ROW) + lim(k, true)); a.i32(4096); }
    a.ret();
    a.here(full);
    a.ri(true, 0, RSP, 8);
    a.ri(true, 5, FP, 4096);
    a.pop4();
    a.jmp_to(m.finret);
    ud2(a);
    // callx: r11 = guest address, return address on top
    m.callxr = a.p();
    a.m(true, &[0x2b], S1, false, ST, None, slot(VBASE));
    a.sh(true, 5, S1, 3);
    a.m(true, &[0x3b], S1, false, ST, None, slot(COUNTI));
    a.jcc_to(3, m.finret);
    a.ld(S2, ST, slot(FNT));
    a.m(false, &[0x8b], S2, false, S2, Some((S1, 2)), 0);
    a.rr(false, &[0x85], S2, S2, false);
    a.jcc_to(4, m.finret);
    a.m(true, &[0x03], S2, false, ST, None, slot(CODE));
    a.rr(false, &[0xff], 4, S2, false);
    ud2(a);
    if unsafe { prof::CHECK } {
        m.chkr = a.p();
        const V: [u8; 9] = [0, 1, 2, 6, 8, 9, 10, 11, 5];
        for (i, r) in V.iter().enumerate() { a.st(*r, ST, far(offset_of!(St, t) + 8 * (3 + i))); }
        a.rust(g2_check::<C> as usize);
        for (i, r) in V.iter().enumerate() { a.ld(*r, ST, far(offset_of!(St, t) + 8 * (3 + i))); }
        a.ret();
        ud2(a);
    }
    // a store that the region does not allow yet: r11 = guest address, [kind] = span -> r11 = host minus guest address, 0 = no
    m.firstr = a.p();
    const W: [u8; 7] = [0, 1, 2, 6, 8, 9, 5];
    for (i, r) in W.iter().enumerate() { a.st(*r, ST, far(offset_of!(St, t) + 8 * (3 + i))); }
    a.mov(RSI, S1);
    a.m(false, &[0x8b], RDX, false, ST, None, o(offset_of!(St, kind)));
    a.rust(g2_first::<C> as usize);
    a.mov(S1, RAX);
    for (i, r) in W.iter().enumerate() { a.ld(*r, ST, far(offset_of!(St, t) + 8 * (3 + i))); }
    a.rr(true, &[0x85], S1, S1, false);
    a.ret();
    ud2(a);
    m.chk = vec![[0; 2]; 2];
    for (j, store) in (1..=unsafe { MAXSPAN } as u16).flat_map(|j| [(j, false), (j, true)]) {
        // r11 = guest address of the span -> r11 = host minus guest address
        while a.p() % 64 != 0 { a.u8(0xcc); }
        let chk = a.p();
        row_of(a);
        let x = row_test(a, j, store);
        a.m(true, &[0x8b], S1, false, ST, Some((S2, 0)), DL);
        a.ret();
        ud2(a);
        // the guess was wrong: the first row of the page, then the next one
        let miss = a.p();
        for x in x.iter().copied().flatten() { a.here(x); }
        a.cnt(N_MISS);
        row_undo(a, j);
        a.m(true, &[0x3b], S1, false, ST, None, slot(BOUND));
        let b0 = a.jcc(3);
        a.push(RAX);
        a.mov(RAX, S1);
        a.sh(true, 5, RAX, PAGE as u8);
        a.m(true, &[0x63], S2, false, ST, Some((RAX, 2)), FIRST);
        a.rr(false, &[0x85], S2, S2, false);
        let e0 = a.jcc(4);
        let x = row_test(a, j, store);
        let hit = a.p();
        a.m(false, &[0x89], S2, false, ST, Some((RAX, 2)), GUESS);
        a.pop(RAX);
        a.m(true, &[0x8b], S1, false, ST, Some((S2, 0)), DL);
        a.ret();
        for x in x.iter().copied().flatten() { a.here(x); }
        a.cnt(N_SECOND);
        row_undo(a, j);
        a.ri(true, 0, S2, ROW as i32);
        let x = row_test(a, j, store);
        a.jmp_to(hit);
        for x in x.iter().copied().flatten() { a.here(x); }
        row_undo(a, j);
        a.here(e0);
        a.pop(RAX);
        a.here(b0);
        if store {
            store32(a, o(offset_of!(St, kind)), j as i32);
            let c = a.call();
            a.patch(c, m.firstr);
            let no = a.jcc(4);
            a.ret();
            a.here(no);
        }
        a.pop(S1);
        a.jmp_to(m.slow_ra);
        ud2(a);
        m.chk.push([chk, miss]);
    }
    m.entry = a.p();
    a.saved(false);
    a.st(RSP, ST, o(offset_of!(St, hsp)));
    a.regs(true);
    let first = a.call();
    a.st(MAP[0], ST, slot(REG));
    a.st(MT, ST, slot(UNITS));
    a.saved(true);
    a.ret();
    a.here(first);
    a.push4();
    a.m(false, &[0xff], 4, false, ST, None, slot(FIRSTB));
    ud2(a);
    m
}

// ---------------------------------------------------------------- the compiler

impl<'a, C: ContextObject> JitCompiler<'a, C> {
    /// no code: the interpreter runs this program
    fn g2_nothing(mut self) -> Result<JitProgram, EbpfError> {
        self.result.text_section_mut()[0] = 0xcc;
        let mut p = self.result.seal(1)?;
        p.g2 = Some(Box::default());
        Ok(p)
    }
    pub(super) fn g2_compile(self) -> Result<JitProgram, EbpfError> { let (x, odd) = unsafe { (SLOWMAX == 0, ODD) }; self.g2_version(x || odd, odd) }

    /// `exact`: no check covers more than its own access
    /// `every`: a way in at every instruction, for programs that call odd addresses
    fn g2_version(mut self, exact: bool, every: bool) -> Result<JitProgram, EbpfError> {
        self.fast = true;
        let v = self.executable.get_sbpf_version();
        let v3 = v.enable_jmp32();
        let prog = self.program;
        let n = prog.len() / 8;
        let entry_pc = self.executable.get_entrypoint_instruction_offset();
        let is_jmp = |o: u8| (o & 7 == 5) && o != 0x85 && o != 0x8d && o != 0x95 && o != 0x9d || v3 && o & 7 == 6;
        let get = |pc: usize| ebpf::get_insn_unchecked(prog, pc);
        let mut begins = vec![false; n + 2]; // false: the second half of lddw
        let mut pc = 0;
        let mut odd = false;
        while pc < n {
            let i = get(pc);
            begins[pc] = true;
            odd |= i.opc == ebpf::CALL_IMM && matches!(self.shape_call(&i, pc, v), (Some(_), Some(_)));
            pc += ilen(&i);
        }
        if odd || !begins[entry_pc] {
            return self.g2_nothing(); // the interpreter reports it
        }
        let is_stop = |s: &Self, i: &Insn, pc: usize| -> bool {
            s.shape_is_stop(i, pc)
                || i.opc == ebpf::CALL_IMM && s.shape_call(i, pc, v).1.is_some_and(|t| !begins[t])
                || matches!(i.opc, ebpf::LE | ebpf::BE) && !matches!(i.imm, 16 | 32 | 64)
                || is_div(i.opc) && i.opc & 8 == 0 && i.imm == 0
        };
        // leaders
        let mut lead = vec![false; n + 2];
        lead[0] = true;
        let mut wanted = vec![false; n + 2]; // called from somewhere or known by name
        for (_, (_, t)) in self.executable.get_function_registry().iter() { if t < n { lead[t] = true; wanted[t] = true; } }
        lead[entry_pc] = true;
        let mut pc = 0;
        while pc < n {
            let i = get(pc);
            let l = ilen(&i);
            if is_jmp(i.opc) { lead[(pc as isize + i.off as isize + 1) as usize] = true; lead[pc + 1] = true; }
            else if matches!(i.opc, ebpf::EXIT | ebpf::CALL_IMM | ebpf::CALL_REG) || is_stop(&self, &i, pc) { lead[pc + l] = true; }
            if v3 && i.opc == ebpf::CALL_IMM && i.src == 1 { let c = pc as i64 + i.imm + 1; if c >= 0 && (c as usize) < n { lead[c as usize] = true; } }
            pc += l;
        }
        // the version for programs that call odd addresses: every instruction can be called
        if every && n <= ODDMAX && (0..n).any(|pc| begins[pc] && prog[8 * pc] == ebpf::CALL_REG) {
            for pc in 0..n { if begins[pc] { lead[pc] = true; wanted[pc] = true; } }
        }
        let mut nodes: Vec<Node> = vec![];
        let mut node_at = vec![u32::MAX; n + 2];
        let mut sys: HashMap<usize, usize> = HashMap::new();
        let mut sysf: Vec<usize> = vec![];
        let (mut pc, mut start, mut m) = (0, 0, 0u32);
        while pc < n {
            let i = get(pc);
            let next = pc + ilen(&i);
            let stop = is_stop(&self, &i, pc);
            if !stop { m += 1; }
            if next >= n || lead[next] || stop {
                let t = (pc as isize + i.off as isize + 1) as usize;
                let (mut term, mut taken, mut back, mut sc) = (Term::Fall(next), None, false, false);
                if stop { term = Term::Stop { pc, next }; }
                else if i.opc == ebpf::JA { term = Term::Ja; taken = Some(t); back = t <= pc; }
                else if is_jmp(i.opc) { term = Term::Jcc(next); taken = Some(t); back = t <= pc; }
                else if i.opc == ebpf::EXIT { term = Term::Exit; }
                else if i.opc == ebpf::CALL_REG { term = Term::Reg { r: if v.callx_uses_dst_reg() { i.dst as usize } else { i.imm as usize }, ret: next }; }
                else if i.opc == ebpf::CALL_IMM {
                    match self.shape_call(&i, pc, v) {
                        (None, Some(target)) => term = Term::Call { target, ret: next },
                        (Some(f), None) => { sc = true; sys.insert(pc, f as usize); sysf.push(f as usize); }
                        _ => unreachable!(),
                    }
                }
                node_at[start] = nodes.len() as u32;
                nodes.push(Node { start, end: if stop { pc } else { next }, n: m, term, taken, back, sys: sc });
                m = 0;
                start = next;
            }
            pc = next;
        }
        let nn = nodes.len();
        let nat = |pc: usize| node_at[pc] as usize;
        // ways in
        let mut ways = vec![0u32; nn];
        let mut root = vec![false; nn];
        let mut called = vec![false; nn];
        for (k, b) in nodes.iter().enumerate() {
            let mut way = |t: usize| if t < n { ways[nat(t)] += 1; };
            match b.term {
                Term::Fall(f) | Term::Jcc(f) => { way(f); if b.sys && f < n { root[nat(f)] = true; } }
                Term::Call { target, ret } => { called[nat(target)] = true; way(ret); if ret < n { root[nat(ret)] = true; } }
                Term::Reg { ret, .. } => { way(ret); if ret < n { root[nat(ret)] = true; } }
                Term::Stop { next, .. } => { way(next); if next < n { root[nat(next)] = true; } }
                _ => {}
            }
            if let Some(t) = b.taken { way(t); if b.back { root[nat(t)] = true; } }
            if wanted[b.start] { called[k] = true; }
        }
        // text addresses in constants: possible targets of callx
        let base = self.program_vm_addr;
        let ror = self.executable.get_ro_region();
        let ro: &[u8] = unsafe { let h = ror.host_buffer(); std::slice::from_raw_parts(h.ptr().cast::<u8>(), h.len()) };
        {
            let mut take = |w: u64| { let o = w.wrapping_sub(base); if o < 8 * n as u64 && o % 8 == 0 && node_at[o as usize / 8] != u32::MAX { called[node_at[o as usize / 8] as usize] = true; } };
            for w in ro.chunks_exact(8) { take(u64::from_le_bytes(w.try_into().unwrap())); }
            for pc in 0..n.saturating_sub(1) { if prog[8 * pc] == ebpf::LD_DW_IMM { take(get(pc).imm as u32 as u64 | (get(pc + 1).imm as u64) << 32); } }
        }
        for k in 0..nn { if ways[k] != 1 || called[k] || nodes[k].start == entry_pc { root[k] = true; } if ways[k] == 0 { called[k] = true; } }
        // blocks between a backward jump and its target
        let mut inloop = vec![0i32; nn + 1];
        for (k, b) in nodes.iter().enumerate() { if let (true, Some(t)) = (b.back && b.end - b.taken.unwrap() <= unsafe { LOOP }, b.taken) { inloop[nat(t)] += 1; inloop[k + 1] -= 1; } }
        let mut s = 0;
        let inloop: Vec<bool> = inloop[..nn].iter().map(|x| { s += x; s > 0 }).collect();
        let Some(sh) = shared::<C>(self.executable.get_loader().get_function_registry().iter().map(|x| x.1 .1 .0 as usize)) else { return self.g2_nothing() };
        let mut g = Gen {
            prog, fl: unsafe { prof::G2 }, v3, nodes, node_at, root, pro: called, inloop, vbase: base, ro: (ror.vm_addr_range().start, ro), heap: false, heaphi: 0,
            acc: vec![], acc_at: vec![], facts: vec![], ids: 1, h: Asm::default(), c: Asm::default(), hr: vec![], cr: vec![], rets: vec![], sites: vec![], stops: vec![],
            terms: vec![], out: vec![Out { h: (0, 0), c: (0, 0), hr: (0, 0), cr: (0, 0), body: 0, jump: Jump::None }; nn], sh, thunks: HashMap::new(), memf: [0; 4], exact: vec![], bh: 0, bc: 0, k: 0, cur: None, cat: [0; 16], mark: 0,
        };
        if g.on(F_MEM) {
            let reg = self.executable.get_loader().get_function_registry();
            let f = mem::NAMES.map(|x| reg.lookup_by_key(ebpf::hash_symbol_name(x)).map_or(0, |x| x.1 .0 as usize));
            if f.iter().all(|x| *x != 0) { g.memf = f; }
        }
        let failed = prof::SPLIT.lock().unwrap().get(&prof::key(prog)).cloned().unwrap_or_default();
        g.exact = g.nodes.iter().map(|b| exact || failed.iter().any(|p| (b.start..b.end).contains(&(*p as usize)))).collect();
        g.analyse();
        let mut a = Asm::default();
        // offset 0 means "no entry" in `fnt`
        a.by(&[0xcc; 64]);
        for f in &sysf {
            if g.thunks.contains_key(f) { continue; }
            let Some(x) = g.sh.thunk(*f) else { return self.g2_nothing() };
            g.thunks.insert(*f, x);
        }
        let key = prof::key(prog);
        let reg = self.executable.get_loader().get_function_registry();
        let never: Vec<usize> = [&b"abort"[..], b"sol_panic_"].iter().filter_map(|x| reg.lookup_by_key(ebpf::hash_symbol_name(x)).map(|x| x.1 .0 as usize)).collect();
        let aborts: Vec<bool> = g.nodes.iter().map(|b| b.sys && sys.get(&(b.end - 1)).is_some_and(|f| never.contains(f))).collect();
        let (order, nhot) = layout(&g, key, entry_pc, &aborts);
        let uses = if unsafe { prof::COUNT } { prof::HOT.lock().unwrap().get(&key).filter(|c| c.len() == nn).cloned() } else { None };
        for k in &order {
            g.block(*k, &sys);
            if let Some(u) = &uses { let mut c = CAT.lock().unwrap(); for i in 0..16 { c[i] += g.cat[i] * u[*k] as u64; } }
        }
        // ---- positions: common code, blocks that ran, their cold parts, the other blocks, their cold parts
        let short = g.on(F_SHORT);
        let mut long = vec![[!short; 2]; nn]; // the conditional and the unconditional jump
        let mut ph = vec![0u32; nn];
        let mut pcold = vec![0u32; nn];
        // what a block ends with, given the block behind it: condition and target, then an optional second jump
        let ends = |j: usize| -> (Option<(u8, u32)>, Option<u32>) {
            let k = order[j];
            let follow = if j + 1 < nn && j + 1 != nhot && !g.pro[order[j + 1]] { order[j + 1] as u32 } else { u32::MAX - 1 };
            match g.out[k].jump {
                Jump::None => (None, None),
                Jump::To(t) => (None, if t == follow { None } else { Some(t) }),
                Jump::Cc(cc, t, f) => if f == follow { (Some((cc, t)), None) } else if t == follow { (Some((cc ^ 1, f)), None) } else { (Some((cc, t)), Some(f)) },
            }
        };
        let e: Vec<_> = (0..nn).map(ends).collect();
        let size = |j: usize, l: &[bool; 2]| -> u32 { (if e[j].0.is_some() { if l[0] { 6 } else { 2 } } else { 0 }) + if e[j].1.is_some() { if l[1] { 5 } else { 2 } } else { 0 } };
        let mut end;
        let mut round = 0;
        loop {
            round += 1;
            if round == ROUNDS { long.fill([true; 2]); }
            let mut p = a.p() as u32;
            for (from, to) in [(0, nhot), (nhot, nn)] {
                for j in from..to { let k = order[j]; ph[k] = p; p += g.out[k].h.1 - g.out[k].h.0 + size(j, &long[k]); }
                for j in from..to { let k = order[j]; pcold[k] = p; p += g.out[k].c.1 - g.out[k].c.0; }
            }
            end = p;
            let mut again = false;
            for j in 0..nn {
                let k = order[j];
                let at = ph[k] + g.out[k].h.1 - g.out[k].h.0;
                let dist = |t: u32, at: u32| (ph[t as usize] + g.out[t as usize].body) as i64 - at as i64;
                if let Some((_, t)) = e[j].0 { if !long[k][0] && dist(t, at + 2) as i8 as i64 != dist(t, at + 2) { long[k][0] = true; again = true; } }
                let at2 = at + size(j, &long[k]);
                if let Some(t) = e[j].1 { if !long[k][1] && dist(t, at2) as i8 as i64 != dist(t, at2) { long[k][1] = true; again = true; } }
            }
            if !again { break; }
        }
        if let Some(u) = &uses { let mut c = CAT.lock().unwrap(); for j in 0..nn { c[15] += size(j, &long[order[j]]) as u64 * u[order[j]] as u64; } }
        // ---- put together
        let len = end as usize;
        let mut code = std::mem::take(&mut a.b);
        let com = code.len();
        code.resize(len, 0xcc);
        let pos = |to: To, k: usize| -> u32 { match to { To::Common(_) => unreachable!(), To::Block(b) => ph[b as usize] + g.out[b as usize].body, To::Pro(b) => ph[b as usize], To::Cold(o) => pcold[k] + o, To::Hot(o) => ph[k] + o } };
        let fix = |code: &mut Vec<u8>, at: u32, to: u32| { let at = at as usize; code[at - 4..at].copy_from_slice(&(to as i64 - at as i64).to_le_bytes()[..4]); };
        // places that lead to a shared routine, with its distance from the start of the shared code
        let mut ext: Vec<(u32, u32)> = vec![];
        for j in 0..nn {
            let k = order[j];
            let o = g.out[k];
            let mut p = ph[k];
            let l = o.h.1 - o.h.0;
            code[p as usize..(p + l) as usize].copy_from_slice(&g.h.b[o.h.0 as usize..o.h.1 as usize]);
            for (at, to) in &g.hr[o.hr.0 as usize..o.hr.1 as usize] { if let To::Common(o) = to { ext.push((p + at, *o)); } else { fix(&mut code, p + at, pos(*to, k)); } }
            let q = pcold[k];
            code[q as usize..(q + o.c.1 - o.c.0) as usize].copy_from_slice(&g.c.b[o.c.0 as usize..o.c.1 as usize]);
            for (at, to) in &g.cr[o.cr.0 as usize..o.cr.1 as usize] { if let To::Common(o) = to { ext.push((q + at, *o)); } else { fix(&mut code, q + at, pos(*to, k)); } }
            p += l;
            if let Some((cc, t)) = e[j].0 {
                let t = pos(To::Block(t), k);
                if long[k][0] { code[p as usize..p as usize + 2].copy_from_slice(&[0x0f, 0x80 | cc]); p += 6; fix(&mut code, p, t); }
                else { p += 2; code[p as usize - 2] = 0x70 | cc; code[p as usize - 1] = (t as i64 - p as i64) as i8 as u8; }
            }
            if let Some(t) = e[j].1 {
                let t = pos(To::Block(t), k);
                if long[k][1] { code[p as usize] = 0xe9; p += 5; fix(&mut code, p, t); }
                else { p += 2; code[p as usize - 2] = 0xeb; code[p as usize - 1] = (t as i64 - p as i64) as i8 as u8; }
            }
        }
        let first = pos(To::Block(g.node_at[entry_pc]), 0);
        let mut rets: Vec<(u32, u32)> = g.rets.iter().map(|x| (ph[x.0 as usize] + x.1, x.2)).collect();
        rets.sort_unstable();
        let mut sites: Vec<(u32, u32, u32)> = g.sites.iter().map(|x| (if x.0 { pcold[x.1 as usize] } else { ph[x.1 as usize] } + x.2, x.3, x.4)).collect();
        sites.sort_unstable();
        let ents: Vec<(u32, u32)> = (0..nn).filter(|k| g.root[*k]).map(|k| (g.nodes[k].start as u32, ph[k] + g.out[k].body)).collect();
        let mut terms: Vec<(u32, u32)> = g.terms.iter().map(|x| (x.0, ph[x.1 as usize] + x.2)).collect();
        terms.sort_unstable();
        let mut fnt = vec![0u32; n];
        for k in 0..nn { if g.pro[k] { fnt[g.nodes[k].start] = ph[k]; } }
        prof::cs(0, order[..nhot].iter().map(|k| (g.out[*k].h.1 - g.out[*k].h.0) as u64).sum());
        prof::cs(1, order[nhot..].iter().map(|k| (g.out[*k].h.1 - g.out[*k].h.0) as u64).sum::<u64>() + g.c.p() as u64);
        prof::cs(2, len as u64);
        prof::cs(3, n as u64);
        if len + 64 > self.result.text_section().len() { return Err(EbpfError::ExhaustedTextSegment(n)); }
        self.result.text_section_mut()[..len].copy_from_slice(&code);
        let mut p = self.result.seal(len)?;
        p.fast = true;
        let code_ = prof::arena2(len, |base, to| {
            to.copy_from_slice(&code);
            for (at, o) in &ext {
                let d = (g.sh.base + *o as usize) as i64 - (base + *at as usize) as i64;
                to[*at as usize - 4..*at as usize].copy_from_slice(&i32::try_from(d).expect("the shared code is out of reach").to_le_bytes());
            }
        });
        let Some((b, c)) = code_ else { p.g2 = Some(Box::default()); return Ok(p); }; // no memory left: the interpreter runs this program
        (p.base, p.code) = (b, Some(c));
        if unsafe { prof::PROF || prof::CHECK } {
            let mut pcs = vec![0u32; n];
            for k in 0..nn { pcs[g.nodes[k].start] = ph[k]; }
            prof::MAPS.lock().unwrap().push(prof::Map { base: p.base as usize, len, first: com, tail: len, anchors: vec![], pcs, ops: prog.chunks_exact(8).map(|c| c.try_into().unwrap()).collect() });
        }
        if let Ok(d) = std::env::var("RS_DUMP") {
            use std::io::Write;
            let mut f = std::io::BufWriter::new(std::fs::File::create(format!("{d}/{key:016x}.g2")).unwrap());
            for x in [n as u32, nn as u32, com as u32, len as u32] { f.write_all(&x.to_le_bytes()).unwrap(); }
            for k in 0..nn { let o = g.out[k]; for x in [g.nodes[k].start as u32, g.nodes[k].end as u32, ph[k], o.h.1 - o.h.0, pcold[k], o.c.1 - o.c.0] { f.write_all(&x.to_le_bytes()).unwrap(); } }
            for (at, o) in &ext { code[*at as usize - 4..*at as usize].copy_from_slice(&o.to_le_bytes()); }
            f.write_all(&code).unwrap();
        }
        if unsafe { prof::BTRACE || prof::PLANF.is_some() } {
            let mut rng = vec![(0u32, 0u32); nn];
            for j in 0..nn { let k = order[j]; rng[k] = (ph[k], ph[k] + g.out[k].h.1 - g.out[k].h.0 + size(j, &long[k])); }
            super::shape::ALL.lock().unwrap().push((key, p.base as usize, rng, g.nodes.iter().map(|b| (b.start as u32, b.end as u32, b.n)).collect(), prog.to_vec()));
        }
        let hotb = (ph[order[0]], if nhot < nn { ph[order[nhot]] } else { end });
        let (mut kr, mut kx): (Vec<(u32, u32)>, Vec<(u32, u32)>) = (vec![], vec![(0u32, 0u32); 257]);
        if let Some(q) = prof::KINDS.lock().unwrap().get(&key).filter(|q| q.bits.len() == nn) {
            let o = p.base as usize & 63;
            let mut at = vec![0; nn];
            for j in 0..nn { at[order[j]] = j; }
            for (i, (kind, _)) in q.list.iter().enumerate() {
                let from = kr.len();
                if unsafe { prof::KF } & 32 != 0 {
                    let mut seen = vec![false; (o + len) / 64 + 1];
                    for k in first_use(&g, &order[..nhot], g.node_at[entry_pc] as usize, |k| q.bits[k] >> i & 1 != 0) {
                        let l = g.out[k].h.1 - g.out[k].h.0 + size(at[k], &long[k]);
                        if l == 0 { continue; }
                        for x in (o + ph[k] as usize) >> 6..=(o + (ph[k] + l) as usize - 1) >> 6 {
                            if std::mem::replace(&mut seen[x], true) { continue; }
                            match kr[from..].last_mut() { Some(z) if (z.0 + z.1) as usize == x => z.1 += 1, _ => kr.push((x as u32, 1)) }
                        }
                    }
                    kx[*kind as usize] = (from as u32, (kr.len() - from) as u32);
                    continue;
                }
                for j in 0..nhot {
                    let k = order[j];
                    let l = g.out[k].h.1 - g.out[k].h.0 + size(j, &long[k]);
                    if q.bits[k] >> i & 1 == 0 || l == 0 { continue; }
                    let (x, y) = (((o + ph[k] as usize) >> 6) as u32, ((o + (ph[k] + l) as usize - 1) >> 6) as u32 + 1);
                    if kr.len() > from { let z: &mut (u32, u32) = kr.last_mut().unwrap(); if x >= z.0 && x <= z.0 + z.1 + 1 { z.1 = z.1.max(y - z.0); continue; } }
                    kr.push((x, y - x));
                }
                kx[*kind as usize] = (from as u32, (kr.len() - from) as u32);
            }
        }
        p.g2 = Some(Box::new(Tables { second: Default::default(), marks: Default::default(), owner: 0, kr, kx, hotb, enter: g.sh.base + g.sh.cm.entry, first, mem: g.memf, sysr: g.sh.base + g.sh.cm.sysr, rets, sites, stops: std::mem::take(&mut g.stops), ents, terms, fnt, vbase: base, heap: g.heap, heaphi: g.heaphi, nodes: nn, key }));
        Ok(p)
    }
}

/// The usual blocks of a kind in about the order in which they run for the first time: into every call, and the way without a jump first.
fn first_use(g: &Gen, hot: &[usize], entry: usize, usual: impl Fn(usize) -> bool) -> Vec<usize> {
    let at = |pc: usize| g.node_at.get(pc).copied().filter(|x| *x != u32::MAX).map(|x| x as usize);
    let (mut done, mut out, mut stack) = (vec![false; g.nodes.len()], vec![], vec![entry]);
    while let Some(s) = stack.pop() {
        let mut next = Some(s);
        while let Some(i) = next.filter(|i| usual(*i) && !done[*i]) {
            done[i] = true;
            out.push(i);
            let b = g.nodes[i];
            let taken = b.taken.and_then(&at);
            next = match b.term {
                Term::Call { target, ret } => { stack.extend(at(ret)); at(target) }
                Term::Fall(f) | Term::Reg { ret: f, .. } | Term::Stop { next: f, .. } => at(f),
                Term::Jcc(f) => { stack.extend(taken); at(f) }
                Term::Ja => taken,
                Term::Exit => None,
            };
        }
    }
    // reached through a register only
    out.extend(hot.iter().copied().filter(|i| usual(*i) && !done[*i]));
    out
}

/// Blocks from which no `exit` can be reached: they end in a call of `abort` or of a function that does not come back.
/// Only a guess about what runs often, the code is right with any answer.
fn dead_ends(g: &Gen, aborts: &[bool]) -> Vec<bool> {
    let nn = g.nodes.len();
    let at = |pc: usize| g.node_at.get(pc).copied().filter(|x| *x != u32::MAX).map(|x| x as usize);
    let mut back = vec![false; nn];
    for _ in 0..64 {
        let mut news = false;
        for k in (0..nn).rev() {
            if back[k] { continue; }
            let b = g.nodes[k];
            let to = |pc: usize| at(pc).is_some_and(|x| back[x]);
            let taken = b.taken.is_some_and(&to);
            let r = match b.term {
                Term::Exit => true,
                Term::Fall(f) => !aborts[k] && to(f),
                Term::Ja => taken,
                Term::Jcc(f) => taken || to(f),
                Term::Call { target, ret } => to(target) && to(ret),
                Term::Reg { ret, .. } => to(ret),
                Term::Stop { .. } => false,
            };
            if r { back[k] = true; news = true; }
        }
        if !news { return back.iter().map(|x| !x).collect(); }
    }
    vec![false; nn]
}

/// order of the blocks and how many of them count as used
fn layout(g: &Gen, key: u64, entry_pc: usize, aborts: &[bool]) -> (Vec<usize>, usize) {
    let nn = g.nodes.len();
    let known = prof::HOT.lock().unwrap().get(&key).filter(|c| c.len() == nn).cloned(); // the same text can have other blocks: entry, functions
    let guess = known.is_none() && unsafe { prof::GUESS } & 1 != 0;
    if known.is_none() && !guess { return ((0..nn).collect(), nn); }
    let cnt = known.unwrap_or_else(|| dead_ends(g, aborts).into_iter().map(|d| !d as u32).collect());
    let at = |pc: usize| g.node_at.get(pc).copied().filter(|x| *x != u32::MAX).map(|x| x as usize);
    let first = at(entry_pc).unwrap();
    let runs = cnt[first].max(1);
    let kinds = prof::KINDS.lock().unwrap().get(&key).filter(|k| k.bits.len() == nn).cloned();
    // with RS_KIND: blocks of several kinds that make up half of the runs, then kind after kind (the most used first), then other blocks that ran
    let (of, nc): (Vec<u32>, usize) = match &kinds {
        Some(k) => {
            let total: u64 = k.list.iter().map(|x| x.1 as u64).sum();
            let m = k.list.len();
            ((0..nn).map(|i| {
                let b = k.bits[i];
                if b == 0 { return if cnt[i] > 0 { m as u32 + 1 } else { m as u32 + 2 }; }
                let w: u64 = (0..m).filter(|j| b >> j & 1 != 0).map(|j| k.list[j].1 as u64).sum();
                if b.count_ones() > 1 && w * 2 >= total { 0 } else { 1 + b.trailing_zeros() }
            }).collect(), m + 2)
        }
        None if guess => (cnt.iter().map(|c| 1 - *c).collect(), 1),
        None => ((0..nn).map(|i| if cnt[i] as u64 * 2 >= runs as u64 { 0 } else if cnt[i] > 0 { 1 } else { 2 }).collect(), 2),
    };
    let mut by = vec![vec![]; nc + 1];
    for i in (0..nn).rev() { by[of[i] as usize].push(i); }
    let class = |i: usize| of[i] as usize;
    let mut done = vec![false; nn];
    let mut order = Vec::with_capacity(nn);
    for c in 0..nc {
        let mut stack: Vec<usize> = std::mem::take(&mut by[c]);
        stack.push(first);
        while let Some(s) = stack.pop() {
            let mut i = s;
            let mut calls = vec![];
            while !done[i] && class(i) == c {
                done[i] = true;
                order.push(i);
                let b = g.nodes[i];
                let mut cand: Vec<(u32, usize)> = vec![];
                match b.term {
                    Term::Fall(f) | Term::Reg { ret: f, .. } | Term::Stop { next: f, .. } => if let Some(x) = at(f) { cand.push((u32::MAX, x)); },
                    Term::Call { target, ret } => {
                        if let Some(x) = at(ret) { cand.push((u32::MAX, x)); }
                        if let Some(x) = at(target) { calls.push(x); }
                    }
                    Term::Jcc(f) => if let Some(x) = at(f) { cand.push((cnt[x], x)); },
                    _ => {}
                }
                if let Some(x) = b.taken.and_then(|t| at(t)) { cand.push((cnt[x], x)); }
                cand.sort_by(|a, b| b.0.cmp(&a.0));
                for x in cand.iter().skip(1) { if !done[x.1] && class(x.1) == c { calls.push(x.1); } }
                match cand.into_iter().find(|x| !done[x.1] && class(x.1) == c) { Some(x) => i = x.1, None => break }
            }
            calls.reverse();
            stack.extend(calls);
        }
    }
    let nhot = order.len();
    for i in 0..nn { if !done[i] { order.push(i); } }
    assert_eq!(order.len(), nn);
    (order, nhot)
}

// ---------------------------------------------------------------- host side

std::thread_local! { static POOL: std::cell::RefCell<Vec<*mut St>> = const { std::cell::RefCell::new(Vec::new()) }; }
const TRB: usize = 1 << 16;

unsafe fn guess(st: *mut St) -> *mut i32 { st.cast::<u8>().add(BIAS).offset(GUESS as isize).cast::<i32>() }
unsafe fn firsts(st: *mut St) -> *mut i32 { st.cast::<u8>().add(BIAS).offset(FIRST as isize).cast::<i32>() }
/// a row as an offset from rdi, and back (0: none)
const fn roff(r: usize) -> i32 { if r < R_RO { 0 } else { (offset_of!(St, rows) + r * ROW) as i32 - BIAS as i32 } }
const fn rnum(o: i32) -> usize { if o == 0 { 0 } else { ((o + BIAS as i32) as usize - offset_of!(St, rows)) / ROW } }

unsafe fn fresh() -> *mut St {
    let len = BIAS + FIRST as usize + PAGES * 4;
    let p = libc::mmap(std::ptr::null_mut(), len, 3, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0);
    assert!(p as isize != -1);
    let st = p.cast::<St>();
    // the guesses for the heap stay 0 between runs: the first access to each of its pages goes through a miss and marks it
    for a in [R_STACK, R_HEAP] { for i in 0..HEAPPAGES { *firsts(st).add(((a - 1) << (32 - PAGE)) + i) = roff(a); } }
    for i in 0..HEAPPAGES { *guess(st).add(((R_STACK - 1) << (32 - PAGE)) + i) = roff(R_STACK); }
    let s = &mut *st;
    s.s[BOUND] = 5 << 32;
    s.s[MCPY..MCPY + 4].copy_from_slice(&mem::routines());
    s.nrows = R_IN;
    s.frames = Box::leak(vec![CallFrame::default(); 64].into_boxed_slice()).as_mut_ptr() as u64;
    st
}

/// len = readable bytes, w = writable bytes
#[inline(always)]
fn put(r: &mut Row, lo: u64, host: u64, len: u64, w: u64) {
    let s = |x: u64, y: u64| x.saturating_sub(y);
    r.0 = [lo, host.wrapping_sub(lo), len, s(len, 3), s(len, 7), w, s(w, 3), s(w, 7)];
}
#[inline(always)]
fn desc(r: &MemoryRegion) -> [u64; 3] { let h = r.host_buffer(); [r.vm_addr_range().start, h.ptr().cast::<u8>() as u64, (h.len() as u64) << 1 | h.is_mutable() as u64] }

/// rows and page index of the current mapping. False: a mapping this generator does not know
#[inline(never)]
unsafe fn build(st: *mut St, m: &MemoryMapping, first: bool) -> bool {
    let prev = if prof::PROF { prof::enter(5) } else { 0 };
    let s = &mut *st;
    s.gen = m.generation;
    prof::sh(H_BUILD, 1);
    let regs = m.get_regions();
    if first {
        if regs.len() < 3 { return false; }
        let (r, k, h) = (desc(&regs[0]), desc(&regs[1]), desc(&regs[2]));
        if r[0] >> 33 != 0 || k[0] != ebpf::MM_STACK_START || k[2] != 64 * 4096 << 1 | 1 || h[0] != ebpf::MM_HEAP_START { return false; }
        put(&mut s.rows[R_RO], r[0], r[1], r[2] >> 1, 0);
        let ro = (((r[0] & 0xffff_ffff) + (r[2] >> 1) + (1 << PAGE) - 1) >> PAGE) as usize;
        if s.ropages < ro { for ix in [guess(st), firsts(st)] { for a in 0..2 { for i in s.ropages..ro { *ix.add((a << (32 - PAGE)) + i) = roff(R_RO); } } } s.ropages = ro; }
        put(&mut s.rows[R_STACK], k[0], k[1], 64 * 4096, 4096);
        put(&mut s.rows[R_HEAP], h[0], h[1], h[2] >> 1, if h[2] & 1 != 0 { h[2] >> 1 } else { 0 });
        s.s[DELTA] = k[1].wrapping_sub(k[0]);
        s.s[HEAP] = h[1];
    }
    let (mut r, mut moved) = (R_IN, false);
    for g in &regs[3..] {
        let d = desc(g);
        if d[2] >> 1 == 0 { continue; }
        let o = &mut s.desc[r];
        // word by word: `*o != d` compares 16 bytes at once and reads `d`, just written in two halves, back from the stack: a stall
        if (o[0] ^ d[0]) | (o[1] ^ d[1]) | (o[2] ^ d[2]) != 0 {
            moved |= o[0] != d[0] || o[2] >> 1 != d[2] >> 1;
            *o = d;
            put(&mut s.rows[r], d[0], d[1], d[2] >> 1, if d[2] & 1 != 0 { d[2] >> 1 } else { 0 });
            prof::sh(H_ROWS, 1);
        }
        r += 1;
    }
    assert!(r + 1 < ROWS);
    // rows that are gone
    for k in r..s.nrows.max(r + 1) { if s.desc[k][2] != 0 { s.desc[k] = [0; 3]; s.rows[k].0.fill(0); moved = true; } }
    if moved || r != s.nrows {
        let inp = firsts(st).add(4 << (32 - PAGE));
        let mut np = 0usize;
        for k in R_IN..r {
            let d = &s.desc[k];
            let end = ((d[0] - (4 << 32) + (d[2] >> 1) + (1 << PAGE) - 1) >> PAGE) as usize;
            assert!(end <= 1 << (32 - PAGE));
            while np < end { *inp.add(np) = roff(k); np += 1; }
        }
        if np < s.npages { std::slice::from_raw_parts_mut(inp.add(np), s.npages - np).fill(0); }
        std::ptr::copy_nonoverlapping(inp, guess(st).add(4 << (32 - PAGE)), np.max(s.npages));
        s.npages = np;
        s.nrows = r;
    }
    if prof::PROF { prof::switch(prev); }
    true
}

pub static mut SIM: bool = false;
/// misses of ways to guess the row of a check
pub static mut SIMN: [u64; 32] = [0; 32];
#[derive(Default)]
struct SimVm { seq: u64, area: [u32; 8], h: [Vec<u32>; 4], page: HashMap<u32, u32> }
static mut SIMV: Option<(HashMap<usize, SimVm>, HashMap<(u64, u32), [u32; 2]>)> = None;
unsafe fn simulate(st: &mut St, addr: u64, pc: u32) {
    let p = st as *mut St;
    let a = (addr >> 32) as usize;
    if a >= 5 { return; }
    let pg = (addr >> PAGE) as u32;
    let first = rnum(*firsts(p).add(pg as usize));
    let mut r = first;
    if addr.wrapping_sub(st.rows[r].0[0]) >= st.rows[r].0[2] { r += 1; }
    let r = r as u32;
    let first = first as u32;
    let key = (*(st.tables as *const Tables)).key;
    let (vms, sites) = SIMV.get_or_insert_with(Default::default);
    let v = vms.entry(p as usize).or_default();
    if v.seq != st.vseq {
        *v = SimVm { seq: st.vseq, area: [0, R_RO as u32, R_STACK as u32, 0, R_IN as u32, 0, 0, 0], ..Default::default() };
        for (i, n) in [8usize, 16, 32, 64].iter().enumerate() { v.h[i] = (0..*n).map(|k| rnum(*firsts(p).add((4 << (32 - PAGE)) + k)) as u32).collect(); }
    }
    let n = &mut SIMN;
    n[0] += 1;
    n[1] += (a == 4) as u64;
    let am = v.area[a] != r;
    n[2] += am as u64;
    // a slot per site, kept from VM to VM
    let s = sites.entry((key, pc)).or_insert([0, 0]);
    let sm = s[0] != r;
    n[3] += sm as u64;
    n[4] += (sm && am) as u64;
    // row of the page that the site used last: first or second
    let two = (r != first) as u32;
    n[5] += (s[1] != two) as u64;
    s[0] = r;
    s[1] = two;
    v.area[a] = r;
    for i in 0..4 {
        if a == 4 { let k = pg as usize & (v.h[i].len() - 1); n[6 + i] += (v.h[i][k] != r) as u64; v.h[i][k] = r; } else { n[6 + i] += am as u64; }
    }
    // the page index itself: first row, or the row used last
    n[10] += (first != r) as u64;
    let e = v.page.entry(pg).or_insert(first);
    n[11] += (*e != r) as u64;
    *e = r;
    if a != 4 { n[12] += am as u64; }
}

unsafe extern "sysv64" fn g2_check<C: ContextObject>(p: *mut u8) -> u64 {
    let st = &mut *p.sub(BIAS).cast::<St>();
    let vm = &mut *(st.vm as *mut EbpfVm<C>);
    let (host, addr, info) = (st.t[1], st.t[2], st.info);
    let want = vm.memory().probe(addr, info & 15, info >> 4 & 1 != 0);
    if want != Some(host) { super::shape::bad("g2 access", addr, host, info & 0x7fff_ffff); }
    prof::sh(62, 1);
    if info >> 31 & 1 != 0 && SIM { simulate(st, addr, (info >> 5 & 0x3ffffff) as u32); }
    0
}

fn pc_after(t: &Tables, code: u64, ra: u64) -> u64 {
    let o = (ra - code) as u32;
    let k = t.rets.binary_search_by_key(&o, |x| x.0).expect("return address of the guest code");
    t.rets[k].1 as u64
}

unsafe fn exceeded<C: ContextObject>(st: &mut St, vm: &mut EbpfVm<C>, pc: u64) -> u64 {
    vm.program_result = ProgramResult::Err(EbpfError::ExceededMaxInstructions);
    vm.due_insn_count = vm.previous_instruction_meter;
    vm.registers[11] = pc;
    st.failed = 1;
    1
}

unsafe extern "sysv64" fn g2_sys<C: ContextObject>(p: *mut u8, f: usize) -> u64 {
    let st = p.sub(BIAS).cast::<St>();
    let s = &mut *st;
    let vm = &mut *(s.vm as *mut EbpfVm<C>);
    let t = &*(s.tables as *const Tables);
    prof::sh(2, 1);
    let left = s.s[UNITS] as u32 as i32 as i64;
    if left < 0 { let pc = pc_after(t, s.s[CODE], s.ra) - 1; return exceeded(s, vm, pc); }
    for i in 1..6 { vm.registers[i] = s.s[REG + i]; }
    // a copy into a new part of the heap: the next one there stays native
    if s.s[REG + 1] >> 32 == 3 && t.mem.contains(&f) { heap_grow(s, s.s[REG + 1], s.s[REG + 3]); }
    vm.due_insn_count = vm.previous_instruction_meter.wrapping_sub(left as u64);
    let f: BuiltinFunction<C> = std::mem::transmute(f);
    vm.invoke_function(f);
    vm.due_insn_count = 0;
    match &vm.program_result {
        ProgramResult::Ok(v) => { s.s[REG] = *v; }
        ProgramResult::Err(_) => { vm.registers[11] = pc_after(t, s.s[CODE], s.ra) - 1; s.failed = 1; return 1; }
    }
    s.s[UNITS] = vm.previous_instruction_meter;
    if vm.memory().generation != s.gen { prof::sh(19, 1); build(st, vm.memory(), false); }
    0
}

fn heap_rows(s: &mut St, a: u64, b: u64) {
    let [lo, delta, len, ..] = s.rows[R_HEAP].0;
    let host = lo.wrapping_add(delta);
    put(&mut s.rows[R_HEAP], lo, host, len, a);
    put(&mut s.rows[R_HEAP2], lo + b, host.wrapping_add(b), len - b, len - b);
}
/// A store into the heap outside of its written start and end: the nearer one grows, by its own size at least. Returns host minus
/// guest address, 0 = not inside of the heap
#[inline(never)]
fn heap_grow(s: &mut St, addr: u64, span: u64) -> u64 {
    let [lo, delta, len, _, _, a, ..] = s.rows[R_HEAP].0;
    let b = s.rows[R_HEAP2].0[0].wrapping_sub(lo);
    let off = addr.wrapping_sub(lo);
    if a == 0 || off >= len || len - off < span { return 0; }
    let end = off + span;
    if end <= a || off >= b { return delta; }
    let (mut a, mut b) = (a, b);
    if end - a <= b - off { a = (end + a.min(4096)).next_multiple_of(512).min(len); } else { b = off.saturating_sub((len - b).min(4096)) & !511; }
    if a >= b { a = len; b = len; }
    heap_rows(s, a, b);
    delta
}

/// A store into an account that is not writable yet: has it copied and returns host minus guest address. 0 = not that case.
#[inline(never)]
unsafe extern "sysv64" fn g2_first<C: ContextObject>(p: *mut u8, addr: u64, span: u64) -> u64 {
    let st = p.sub(BIAS).cast::<St>();
    let s = &mut *st;
    if addr >> 32 == 3 { return heap_grow(s, addr, span); }
    if addr >> 32 != 4 { return 0; }
    let mut r = rnum(*firsts(st).add((addr >> PAGE) as usize));
    if r < R_IN { return 0; }
    if addr.wrapping_sub(s.rows[r].0[0]) >= s.rows[r].0[2] { r += 1; }
    let [lo, delta, len, _, _, w, ..] = s.rows[r].0;
    let at = addr.wrapping_sub(lo);
    if w != 0 || at >= len || len - at < span { return 0; }
    // earlier checks of this path may have kept the old difference: it must belong to this region only
    for k in R_RO..s.nrows { if k != r && s.rows[k].0[1] == delta && s.rows[k].0[2] != 0 { return 0; } }
    let prev = if prof::PROF { prof::enter(6) } else { 0 };
    let vm = &mut *(s.vm as *mut EbpfVm<C>);
    let m = vm.memory();
    let ok = matches!(m.map_with_access_violation_handler(AccessType::Store, addr, span), StableResult::Ok(_));
    let d = desc(m.find_region(addr).unwrap().1);
    assert!(d[0] == lo && d[2] >> 1 == len && ok == (d[2] & 1 != 0));
    let mut new = 0;
    if ok {
        prof::sh(H_FIRST, 1);
        s.desc[r] = d;
        put(&mut s.rows[r], lo, d[1], len, len);
        s.gen = m.generation;
        new = d[1].wrapping_sub(lo);
        for i in 0..NTMP { let x = &mut s.s[tmp(i)]; if *x == delta { *x = new; } }
    }
    if prof::PROF { prof::switch(prev); }
    new
}

#[inline(never)]
fn one_step<C: ContextObject>(it: &mut Interpreter<C>) -> bool { it.step() }

/// Agave's interpreter from a stop up to the next place where the native code can be entered
#[inline(never)]
unsafe extern "sysv64" fn g2_slow<C: ContextObject>(p: *mut u8) -> u64 {
    let st = p.sub(BIAS).cast::<St>();
    let s = &mut *st;
    let vm = &mut *(s.vm as *mut EbpfVm<C>);
    let exe = &*(s.exe as *const Executable<C>);
    let t = &*(s.tables as *const Tables);
    prof::sh(H_SLOW, 1);
    let prev = if prof::PROF { prof::enter(6) } else { 0 };
    let (pc, refund) = if s.kind as u32 == 0 { t.stops[s.ra as usize] } else {
        let o = (s.ra - s.s[CODE]) as u32;
        let k = t.sites.binary_search_by_key(&o, |x| x.0).expect("a check of the guest code");
        (t.sites[k].1, t.sites[k].2)
    };
    let left = s.s[UNITS] as u32 as i32 as i64 + refund as i64;
    let done = |r: u64| { if prof::PROF { prof::switch(prev); } r };
    if left <= 0 { return done(exceeded(s, vm, pc as u64)); }
    s.slows += 1;
    if s.slows > SLOWMAX {
        t.mark(1);
        return done(finish(s, vm, exe, t, pc as u64, left));
    }
    let delta = s.s[DELTA];
    vm.call_depth = (s.s[REG + 10].wrapping_sub(delta) - ebpf::MM_STACK_START) / 4096 - 1;
    vm.due_insn_count = vm.previous_instruction_meter - left as u64;
    let mut regs = [0u64; 12];
    regs[..11].copy_from_slice(&s.s[REG..REG + 11]);
    regs[10] = regs[10].wrapping_sub(delta);
    regs[11] = pc as u64;
    let frames = std::slice::from_raw_parts_mut(s.frames as *mut CallFrame, 64);
    let mut it = Interpreter::new(vm, exe, regs, frames);
    let mut n = 0u64;
    let (off, paid) = loop {
        if !one_step(&mut it) { s.failed = 1; prof::sh(H_SLOWSTEPS, n + 1); return done(1); }
        n += 1;
        let pc = it.reg[11] as u32;
        if it.vm.due_insn_count >= it.vm.previous_instruction_meter { continue; } // the interpreter reports it
        if let Ok(k) = t.terms.binary_search_by_key(&pc, |x| x.0) { break (t.terms[k].1, 1); }
        if let Ok(k) = t.ents.binary_search_by_key(&pc, |x| x.0) { break (t.ents[k].1, 0); }
    };
    prof::sh(H_SLOWSTEPS, n);
    let regs = it.reg;
    if prof::COUNT {
        let text = exe.get_text_bytes().1;
        let mut m = SLOW.lock().unwrap();
        let e = m.entry((s.kind as u32 as u64, text[pc as usize * 8], exe.get_sbpf_version() as u32, t.key, pc)).or_insert((0, 0));
        e.0 += 1;
        e.1 += n;
    }
    s.s[REG..REG + 10].copy_from_slice(&regs[..10]);
    s.s[UNITS] = (vm.previous_instruction_meter - vm.due_insn_count - paid) as u32 as u64;
    s.target = s.s[CODE] + off as u64;
    if vm.memory().generation != s.gen { build(st, vm.memory(), false); }
    done(0)
}

/// Agave's interpreter from here to the end of the VM; the guest frames are read off the host stack
#[cold]
#[inline(never)]
unsafe extern "sysv64" fn g2_finish<C: ContextObject>(p: *mut u8) -> u64 {
    let st = p.sub(BIAS).cast::<St>();
    let s = &mut *st;
    let vm = &mut *(s.vm as *mut EbpfVm<C>);
    let exe = &*(s.exe as *const Executable<C>);
    let t = &*(s.tables as *const Tables);
    prof::sh(H_FIN, 1);
    let (pc, refund) = if s.kind as u32 == 2 { let x = t.stops[s.ra as usize]; (x.0 as u64, x.1) } else { (pc_after(t, s.s[CODE], s.ra) - 1, 1) };
    let left = s.s[UNITS] as u32 as i32 as i64 + refund as i64;
    if left <= 0 { return exceeded(s, vm, pc); }
    // an indirect call to an instruction without a way in: the next run takes the version that has one everywhere
    let text = exe.get_text_bytes().1;
    if pc as usize * 8 + 8 <= text.len() && text[pc as usize * 8] == ebpf::CALL_REG {
        let i = ebpf::get_insn_unchecked(text, pc as usize);
        let r = if exe.get_sbpf_version().callx_uses_dst_reg() { i.dst as usize } else { i.imm as usize };
        if r < 10 {
            let o = s.s[REG + r].wrapping_sub(s.s[VBASE]);
            if o < text.len() as u64 && o % 8 == 0 && text[o as usize] != 0 { t.mark(2); }
        }
    }
    finish(s, vm, exe, t, pc, left)
}

/// The rest of the run in the interpreter, from `pc` with `left` units. Sets the result of the VM.
#[cold]
#[inline(never)]
unsafe fn finish<C: ContextObject>(s: &mut St, vm: &mut EbpfVm<C>, exe: &Executable<C>, t: &Tables, pc: u64, left: i64) -> u64 {
    let start = ebpf::MM_STACK_START;
    let fp = s.s[REG + 10].wrapping_sub(s.s[DELTA]);
    let depth = (fp - start) / 4096 - 1;
    let frames = std::slice::from_raw_parts_mut(s.frames as *mut CallFrame, 64);
    let mut sp = s.gsp as *const u64;
    for i in (0..depth as usize).rev() {
        frames[i].caller_saved_registers = [*sp.add(3), *sp.add(2), *sp.add(1), *sp];
        frames[i].frame_pointer = start + 4096 * (i as u64 + 1);
        frames[i].target_pc = pc_after(t, s.s[CODE], *sp.add(4));
        sp = sp.add(5);
    }
    vm.call_depth = depth;
    vm.due_insn_count = vm.previous_instruction_meter - left as u64;
    let mut regs = [0u64; 12];
    regs[..11].copy_from_slice(&s.s[REG..REG + 11]);
    regs[10] = fp;
    regs[11] = pc;
    let prev = if prof::PROF { prof::enter(6) } else { 0 };
    let mut it = Interpreter::new(vm, exe, regs, frames);
    let mut deep = it.vm.call_depth;
    let mut n = 1;
    while one_step(&mut it) { n += 1; deep = deep.max(it.vm.call_depth); }
    if prof::PROF { prof::switch(prev); }
    prof::sh(H_FINSTEPS, n);
    if prof::COUNT {
        let text = exe.get_text_bytes().1;
        let mut m = SLOW.lock().unwrap();
        let e = m.entry((s.kind as u32 as u64, text.get(pc as usize * 8).copied().unwrap_or(0), exe.get_sbpf_version() as u32, t.key, pc as u32)).or_insert((0, 0));
        e.0 += 1;
        e.1 += n;
    }
    s.s[DEEP] = s.s[DEEP].max((start + 4096 * (deep.min(63) + 1)).wrapping_add(s.s[DELTA]));
    s.failed = 1;
    1
}

/// False: this VM needs the interpreter
#[inline(never)]
#[inline(always)]
unsafe fn fetch_code(base: *const u8, hot: (u32, u32), n: u32) {
    use std::arch::x86_64::*;
    unsafe {
        let mut o = hot.0 & !63;
        let e = hot.1.min(o + n);
        while o < e { _mm_prefetch::<_MM_HINT_T1>(base.add(o as usize).cast()); o += 64; }
    }
}
/// the code this kind of instruction usually runs
#[inline(always)]
unsafe fn fetch_kind(t: &Tables, base: *const u8, kind: u32) {
    use std::arch::x86_64::*;
    unsafe {
        let (a, n) = *t.kx.get_unchecked(kind.min(256) as usize);
        let mut left = prof::KFN;
        for (x, l) in t.kr.get_unchecked(a as usize..(a + n) as usize) {
            let mut q = ((base as usize & !63) + ((*x as usize) << 6)) as *const i8;
            let l = (*l).min(left);
            left -= l;
            if prof::KF & 2 != 0 { for _ in 0..l { _mm_prefetch::<_MM_HINT_T0>(q); q = q.add(64); } } else { for _ in 0..l { _mm_prefetch::<_MM_HINT_T1>(q); q = q.add(64); } }
        }
    }
}
/// for callers that know the program and the instruction before the VM starts
pub fn fetch_instruction(p: &JitProgram, kind: u32) {
    if let Some(t) = p.g2.as_ref() { unsafe { fetch_kind(t, p.base, kind) } }
}
/// first byte of the instruction data (256: none), from the VM's caller or from the guest registers
#[inline(always)]
unsafe fn kind_of<C: ContextObject>(vm: &mut EbpfVm<C>) -> u32 {
    if vm.kind != u32::MAX { return vm.kind; }
    let a = vm.registers[2];
    if a >> 32 != 4 { return 256; }
    let Some(h) = vm.memory().probe(a - 8, 8, false) else { return 256 };
    if (h as *const u64).read_unaligned() == 0 { return 256; }
    vm.memory().probe(a, 1, false).map_or(256, |h| *(h as *const u8) as u32)
}
/// what a run of this program will touch first; the caller fetched the program itself before
pub fn fetch_program(p: &JitProgram, code: bool) {
    use std::arch::x86_64::*;
    unsafe {
        let Some(t) = p.g2.as_ref() else { return };
        let t: &Tables = t;
        let q = std::ptr::from_ref(t).cast::<i8>();
        for i in 0..size_of::<Tables>().div_ceil(64) { _mm_prefetch::<_MM_HINT_T0>(q.add(64 * i)); }
        if code { fetch_code(p.base, t.hotb, prof::G2P.max(4096)); }
    }
}
pub(crate) fn run<C: ContextObject>(p: &JitProgram, vm: &mut EbpfVm<C>, exe: &Executable<C>) -> bool {
    unsafe {
        let mut p = p;
        let mut t: &Tables = p.g2.as_ref().unwrap();
        if t.enter == 0 { return false; }
        let marks = t.marks.load(std::sync::atomic::Ordering::Relaxed);
        if marks != 0 {
            if let Some(x) = t.other(exe, marks) {
                p = x;
                t = p.g2.as_ref().unwrap();
                if t.enter == 0 { return false; }
            }
        }
        if prof::OPEN.load(std::sync::atomic::Ordering::Relaxed) { prof::freeze(); }
        if vm.previous_instruction_meter > i32::MAX as u64 { prof::sh(H_NOTRUN, 1); return false; }
        let prev = if prof::PROF { prof::enter(4) } else { 0 };
        let st = POOL.with_borrow_mut(|p| p.pop()).unwrap_or_else(|| fresh());
        let s = &mut *st;
        prof::sh(0, 1);
        vm.tlb_gen = u64::MAX;
        let known = build(st, vm.memory(), true);
        let depth = exe.get_config().max_call_depth;
        if !known || depth > 64 || vm.registers[10] != ebpf::MM_STACK_START + 4096 || t.heap && { let m = vm.memory(); let h = m.get_regions()[2].host_buffer(); (h.len() as u64) < HEAP_MIN || !h.is_mutable() } {
            prof::sh(H_NOTRUN, 1);
            POOL.with_borrow_mut(|p| p.push(st));
            if prof::PROF { prof::switch(prev); }
            return false;
        }
        {
            let m = vm.memory();
            let (len, w) = (s.rows[R_HEAP].0[2], s.rows[R_HEAP].0[5]);
            let a = if w != 0 && m.windows { (t.heaphi as u64).max(64).next_multiple_of(64).min(len) } else { w };
            heap_rows(s, a, len);
        }
        s.vm = &raw mut *vm as u64;
        s.failed = 0;
        s.slows = 0;
        s.exe = &raw const *exe as u64;
        s.tables = &raw const *t as u64;
        s.s[CODE] = p.base as u64;
        s.s[FNT] = t.fnt.as_ptr() as u64;
        s.s[VBASE] = t.vbase;
        for i in 0..4 { s.s[FCPY + i] = t.mem[i] as u64; }
        s.s[SYSR] = t.sysr as u64;
        s.s[COUNTI] = t.fnt.len() as u64;
        s.s[FIRSTB] = p.base as u64 + t.first as u64;
        s.s[MLIM] = vm.memlim;
        let delta = s.s[DELTA];
        s.s[DEEP] = (ebpf::MM_STACK_START + 4096).wrapping_add(delta);
        s.s[LIMIT] = (ebpf::MM_STACK_START + 4096 * depth as u64).wrapping_add(delta);
        for i in 0..10 { s.s[REG + i] = vm.registers[i]; }
        s.s[REG + 10] = vm.registers[10].wrapping_add(delta);
        s.s[UNITS] = vm.previous_instruction_meter;
        let mut ix = (0u32, 0u32, u32::MAX);
        if prof::BTRACE {
            if s.trace == 0 { s.trace = Box::leak(vec![0u64; TRB / 8].into_boxed_slice()).as_mut_ptr() as u64; }
            assert!(t.nodes / 8 < TRB);
            let a = vm.registers[2];
            if a >> 32 == 4 { if let Some(h) = vm.memory().probe(a - 8, 8, false) {
                let n = (h as *const u64).read_unaligned();
                let mut b = [0u8; 8];
                for i in 0..n.min(8) { if let Some(h) = vm.memory().probe(a + i, 1, false) { b[i as usize] = *(h as *const u8); } }
                ix = (u32::from_le_bytes(b[..4].try_into().unwrap()), u32::from_le_bytes(b[4..].try_into().unwrap()), n as u32);
            } }
        }
        let seq = super::shape::SEQ;
        super::shape::SEQ += 1;
        s.vseq = seq + 1;
        if prof::G2P != 0 { fetch_code(p.base, t.hotb, prof::G2P); }
        if prof::KF & 3 != 0 {
            let k = kind_of(vm);
            fetch_kind(t, p.base, k);
            if prof::KFW != 0 {
                let wait = || { let x = std::arch::x86_64::_rdtsc(); while std::arch::x86_64::_rdtsc() - x < prof::KFW { std::hint::spin_loop(); } };
                wait();
                if prof::KF & 64 != 0 { fetch_kind(t, p.base, k); wait(); }
            }
        }
        if prof::PLANF.is_some() { super::shape::plan_fetch(seq); }
        let f: extern "sysv64" fn(*mut u8) = std::mem::transmute(t.enter);
        if prof::PROF { prof::enter(2); }
        f(st.cast::<u8>().add(BIAS));
        if prof::PROF { prof::switch(4); }
        if prof::BTRACE {
            let tr = &mut super::shape::TRV;
            let at = tr.len();
            tr.extend_from_slice(&[seq as u32, t.key as u32, (t.key >> 32) as u32, 0, ix.0, ix.1, ix.2]);
            for (i, x) in std::slice::from_raw_parts_mut(s.trace as *mut u64, TRB / 8).iter_mut().enumerate() {
                let mut v = *x;
                *x = 0;
                while v != 0 { tr.push(i as u32 * 64 + v.trailing_zeros()); v &= v - 1; }
            }
            tr[at + 3] = (tr.len() - at - 7) as u32;
        }
        if std::ptr::read_volatile(&s.failed) == 0 {
            let left = s.s[UNITS] as u32 as i32 as i64;
            if left < 0 { exceeded(s, vm, 0); } else {
                vm.program_result = ProgramResult::Ok(s.s[REG]);
                vm.due_insn_count = vm.previous_instruction_meter - left as u64;
            }
        }
        // what lazy clearing has to clear
        vm.max_fp = s.s[DEEP].wrapping_sub(delta);
        {
            let m = vm.memory();
            let (a, b) = (s.rows[R_HEAP].0[5], s.rows[R_HEAP2].0[0].wrapping_sub(s.rows[R_HEAP].0[0]));
            m.hw[1].set(m.hw[1].get().max(a));
            m.hwt.set(m.hwt.get().min(b));
        }
        if prof::COUNT { for i in 0..32 { prof::SH[24 + i] += s.cnt[i]; s.cnt[i] = 0; } }
        POOL.with_borrow_mut(|p| p.push(st));
        if prof::PROF { prof::switch(prev); }
    }
    true
}
