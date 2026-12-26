// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Runs our VM as a Solana program on the engine of Agave 4.5.1 (solana-sbpf 0.27.0).
//!
//!   host levels VM.so PROGRAM.so N              PROGRAM inside the VM, all that inside the VM again, and so on, N deep
//!   host cases VM.so PROGRAM.so CASES           each case of a file from difftest/inputs.py: answers as difftest's programs print them
//!   host small VM.so PROGRAM.so CASES STACK     the same with what a transaction gets: 1.4 million units and 256 KiB of heap
//!   host job PROGRAM.so CASES K STACK BEFORE AFTER   the job of case K, and what it has to be afterwards
//!   host nest VM.so PROGRAM.so OUT              the job of PROGRAM, and the job of the VM with that job inside
//!
//! INTERPRET=1 uses the engine's interpreter instead of its compiler.

use solana_sbpf::{ebpf::*, elf::Executable, error::StableResult, memory_region::*, program::*, verifier::RequisiteVerifier, vm::*};
use std::{fs, sync::Arc};

type E = Box<dyn std::error::Error>;
type Exe = Arc<Executable<Ctx>>;
/// address, writable, bytes
type Part = (u64, bool, Vec<u8>);

enum Line {
    Text(Vec<u8>),
    Words([u64; 5]),
    Key(Vec<u8>),
}

struct Ctx {
    left: u64,
    map: MemoryMapping,
    log: Vec<Line>,
}

impl ContextObject for Ctx {
    fn consume(&mut self, n: u64) {
        self.left = self.left.saturating_sub(n);
    }
    fn get_remaining(&self) -> u64 {
        self.left
    }
    fn active_mapping_ptr(&mut self) -> std::ptr::NonNull<MemoryMapping> {
        std::ptr::NonNull::from(&mut self.map)
    }
}

impl Ctx {
    fn pay(&mut self, n: u64) -> Result<(), E> {
        let enough = self.left >= n;
        self.left = self.left.saturating_sub(n);
        if enough { Ok(()) } else { Err("out of compute units".into()) }
    }
    fn bytes(&mut self, at: u64, n: u64, store: bool) -> Result<&'static mut [u8], E> {
        if n == 0 {
            return Ok(&mut []);
        }
        match self.map.map(if store { AccessType::Store } else { AccessType::Load }, at, n) {
            StableResult::Ok(p) => Ok(unsafe { std::slice::from_raw_parts_mut(p.ptr() as *mut u8, n as usize) }),
            StableResult::Err(e) => Err(format!("{e:?}").into()),
        }
    }
}

// The system calls that the VM makes, with Agave's costs. All others only stop a program.
macro_rules! calls { ($($name:ident($c:ident, $a:ident, $b:ident, $d:ident, $e:ident, $f:ident) $body:block)*) => { $(
    solana_sbpf::declare_builtin_function!($name, fn rust($c: &mut Ctx, $a: u64, $b: u64, $d: u64, $e: u64, $f: u64,) -> Result<u64, E> { $body; Ok(0) });
)* }; }
calls! {
    Words(c, a, b, d, e, f) { c.pay(100)?; c.log.push(Line::Words([a, b, d, e, f])) }
    Text(c, at, n, _d, _e, _f) { c.pay(n.max(100))?; let t = c.bytes(at, n, false)?.to_vec(); c.log.push(Line::Text(t)) }
    Key(c, at, _b, _d, _e, _f) { c.pay(100)?; let k = c.bytes(at, 32, false)?.to_vec(); c.log.push(Line::Key(k)) }
    Copy(c, to, from, n, _e, _f) { c.pay((n / 250).max(10))?; let (t, f) = (c.bytes(to, n, true)?, c.bytes(from, n, false)?); unsafe { std::ptr::copy(f.as_ptr(), t.as_mut_ptr(), n as usize) } }
    Fill(c, to, b, n, _e, _f) { c.pay((n / 250).max(10))?; c.bytes(to, n, true)?.fill(b as u8) }
    Compare(c, a, b, n, out, _f) {
        c.pay((n / 250).max(10))?;
        let (x, y) = (c.bytes(a, n, false)?, c.bytes(b, n, false)?);
        let r = x.iter().zip(y.iter()).find(|(x, y)| x != y).map_or(0, |(x, y)| *x as i32 - *y as i32);
        c.bytes(out, 4, true)?.copy_from_slice(&r.to_le_bytes())
    }
    Stop(_c, _a, _b, _d, _e, _f) { return Err("a system call that is not here".into()) }
}

const STOP: &str = "abort sol_panic_ sol_alloc_free_ sol_log_compute_units_ sol_log_data sol_sha256 sol_keccak256 sol_blake3 sol_poseidon sol_secp256k1_recover \
    sol_create_program_address sol_try_find_program_address sol_get_clock_sysvar sol_get_epoch_schedule_sysvar sol_get_fees_sysvar \
    sol_get_rent_sysvar sol_get_last_restart_slot sol_get_epoch_rewards_sysvar sol_get_sysvar sol_get_epoch_stake sol_invoke_signed_c \
    sol_invoke_signed_rust sol_set_return_data sol_get_return_data sol_get_processed_sibling_instruction sol_get_stack_height \
    sol_curve_validate_point sol_curve_group_op sol_curve_multiscalar_mul sol_alt_bn128_group_op sol_alt_bn128_compression sol_big_mod_exp \
    sol_remaining_compute_units";
const REAL: [&str; 7] = ["sol_log_64_", "sol_log_", "sol_log_pubkey", "sol_memcpy_", "sol_memmove_", "sol_memset_", "sol_memcmp_"];

fn config() -> Config {
    Config { enable_stack_frame_gaps: false, aligned_memory_mapping: false, optimize_rodata: false, reject_broken_elfs: false, enabled_sbpf_versions: SBPFVersion::V0..=SBPFVersion::V3, ..Config::default() }
}

fn load(file: &str) -> Exe {
    let mut l = BuiltinProgram::new_loader(config());
    Words::register(&mut l, REAL[0]).unwrap();
    Text::register(&mut l, REAL[1]).unwrap();
    Key::register(&mut l, REAL[2]).unwrap();
    Copy::register(&mut l, REAL[3]).unwrap();
    Copy::register(&mut l, REAL[4]).unwrap();
    Fill::register(&mut l, REAL[5]).unwrap();
    Compare::register(&mut l, REAL[6]).unwrap();
    for name in STOP.split_whitespace() {
        Stop::register(&mut l, name).unwrap();
    }
    let mut e = Executable::load(&fs::read(file).expect(file), Arc::new(l)).expect("Agave's loader");
    e.verify::<RequisiteVerifier>().expect("Agave's verifier");
    e.jit_compile().expect("Agave's compiler");
    Arc::new(e)
}

/// The job that program/src/lib.rs describes: the loaded program, `stack` and `heap` bytes of zeros, and the parts of its input.
/// With `whole` the stack and the heap are given as bytes, so that they come back too.
fn job(e: &Exe, budget: u64, stack: usize, heap: usize, whole: bool, r2: u64, input: &[Part]) -> Vec<u8> {
    fn bytes(o: &mut Vec<u8>, b: &[u8]) {
        o.extend(b);
        o.resize(o.len().next_multiple_of(8), 0);
    }
    let (mut o, (text, code)) = (vec![], e.get_text_bytes());
    let words = |o: &mut Vec<u8>, w: &[u64]| w.iter().for_each(|x| o.extend(x.to_le_bytes()));
    words(&mut o, &[(e.get_sbpf_version() == SBPFVersion::V3) as u64, text, budget, e.get_entrypoint_instruction_offset() as u64, MM_INPUT_START, r2, MM_STACK_START + 4096]);
    let mut funcs: Vec<[u64; 2]> = e.get_function_registry().iter().map(|(key, (_, pc))| [key as u64, pc as u64]).collect();
    funcs.sort();
    words(&mut o, &[funcs.len() as u64]);
    funcs.iter().for_each(|f| words(&mut o, f));
    let calls: Vec<u64> = REAL.into_iter().chain(STOP.split_whitespace()).map(|n| hash_symbol_name(n.as_bytes()) as u64).collect();
    words(&mut o, &[calls.len() as u64]);
    words(&mut o, &calls);
    words(&mut o, &[code.len() as u64]);
    bytes(&mut o, code);
    words(&mut o, &[3 + input.len() as u64]);
    let zeros = vec![0; if whole { stack.max(heap) } else { 0 }];
    let own = [(e.get_ro_region().vm_addr_range().start, false, e.get_ro_section().len(), e.get_ro_section()), (MM_STACK_START, true, stack, &zeros[..zeros.len().min(stack)]), (MM_HEAP_START, true, heap, &zeros[..zeros.len().min(heap)])];
    for (at, writable, len, given) in own.into_iter().chain(input.iter().map(|p| (p.0, p.1, p.2.len(), &p.2[..]))) {
        words(&mut o, &[at, writable as u64, len as u64, given.len() as u64]);
        bytes(&mut o, given);
    }
    o
}

/// A program's input from Solana when its instruction has no accounts: their number, the data's length, the data, the program's key.
fn plain(data: &[u8]) -> Vec<Part> {
    vec![(MM_INPUT_START, true, [&0u64.to_le_bytes()[..], &(data.len() as u64).to_le_bytes(), data, &[7; 32]].concat())]
}

struct Ran {
    used: u64,
    end: Result<u64, String>,
    log: Vec<Line>,
    parts: Vec<Part>,
    heap: u64,
}

fn run(e: &Exe, budget: u64, heap: usize, r2: u64, parts: &[Part]) -> Ran {
    let (mut stack, mut heap, mut parts) = (vec![0u8; 64 * 4096], vec![0u8; heap], parts.to_vec());
    let mut regions = vec![e.get_ro_region(), MemoryRegion::new(&mut stack[..] as *mut [u8], MM_STACK_START), MemoryRegion::new(&mut heap[..] as *mut [u8], MM_HEAP_START)];
    for (at, writable, b) in parts.iter_mut() {
        regions.push(if *writable { MemoryRegion::new(&mut b[..] as *mut [u8], *at) } else { MemoryRegion::new(&b[..] as *const [u8], *at) });
    }
    let nothing: AccessViolationHandler = Box::new(|_: &mut MemoryRegion, _: u64, _: AccessType, _: u64, _: u64| {});
    let cfg = config();
    let mut map = unsafe { MemoryMapping::new_uninitialized(regions, &cfg, e.get_sbpf_version(), nothing) };
    map.initialize().unwrap();
    let mut ctx = Ctx { left: budget, map, log: vec![] };
    let end = {
        let mut vm = EbpfVm::new(e.get_loader().clone(), e.get_sbpf_version(), &mut ctx, 64 * 4096);
        (vm.registers[1], vm.registers[2]) = (MM_INPUT_START, r2);
        let slow = std::env::var("INTERPRET").is_ok();
        let mut frames = vec![CallFrame::default(); if slow { 64 } else { 0 }];
        vm.execute_program(e, &mut if slow { ExecutionMode::Interpreted } else { ExecutionMode::Jit }, &mut frames).1
    };
    let end = match end { StableResult::Ok(r0) => Ok(r0), StableResult::Err(e) => Err(format!("{e:?}")) };
    Ran { used: budget - ctx.left, end, log: ctx.log, parts, heap: u64::from_le_bytes(heap[..8].try_into().unwrap()).saturating_sub(MM_HEAP_START) }
}

/// The five numbers of the VM's last line, and the job's log before it.
fn last(r: &mut Ran) -> [u64; 5] {
    match r.log.pop() { Some(Line::Words(w)) if w[0] == 0x5afe => w, _ => panic!("the VM did not get to its end: {:?}", r.end) }
}

struct Case { budget: u64, heap: usize, r2: u64, input: Vec<Part> }

fn cases(file: &str) -> Vec<Case> {
    let (f, mut at, mut all) = (fs::read(file).expect(file), 0, vec![]);
    let mut word = |at: &mut usize| { *at += 8; u64::from_le_bytes(f[*at - 8..*at].try_into().unwrap()) };
    while at < f.len() {
        let (budget, heap, r2, n) = (word(&mut at), word(&mut at) as usize, word(&mut at), word(&mut at));
        let input = (0..n).map(|_| { let (start, writable, len) = (word(&mut at), word(&mut at) == 1, word(&mut at) as usize); at += len; (start, writable, f[at - len..at].to_vec()) }).collect();
        all.push(Case { budget, heap, r2, input });
    }
    all
}

/// The last parts of a job, whose bytes were given in full, in their order.
fn back(job: &[u8], lens: &[usize]) -> Vec<Vec<u8>> {
    let mut end = job.len();
    let mut all: Vec<Vec<u8>> = lens.iter().rev().map(|len| { let at = end - len.next_multiple_of(8); end = at - 32; job[at..at + len].to_vec() }).collect();
    all.reverse();
    all
}

fn base58(bytes: &[u8]) -> String {
    let mut digits = vec![];
    for b in bytes {
        let mut carry = *b as u32;
        for d in digits.iter_mut() { carry += *d as u32 * 256; *d = (carry % 58) as u8; carry /= 58; }
        while carry > 0 { digits.push((carry % 58) as u8); carry /= 58; }
    }
    let ones = bytes.iter().take_while(|b| **b == 0).count();
    "1".repeat(ones) + &digits.iter().rev().map(|d| b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"[*d as usize] as char).collect::<String>()
}

/// The answer of one run as difftest's two programs print it: result, units, place, open calls, a hash of all memory, and the log.
fn answer(ro: &[u8], memory: &[Vec<u8>], log: &[Line], w: [u64; 5], place: (u64, u64)) -> String {
    let fnv = |h: u64, x: u64| (h ^ x).wrapping_mul(0x100_0000_01b3);
    let hash = std::iter::once(ro).chain(memory.iter().map(|m| &m[..])).fold(0xcbf2_9ce4_8422_2325, |h, m| fnv(m.iter().fold(h, |h, b| fnv(h, *b as u64)), m.len() as u64));
    let (mut text, mut written, mut cut) = (vec![], 0, false);
    for line in log {
        let m = match line {
            Line::Text(t) => [b"Program log: ", &t[..]].concat(),
            Line::Key(k) => format!("Program log: {}", base58(k)).into(),
            Line::Words([0xc057, left, 0, 0, 0]) => format!("Program consumption: {left} units remaining").into(),
            Line::Words([0x511c, asked, 0, 0, 0]) => format!("Sha256 Hashing {asked} sequences in one syscall is over the limit 20000").into(),
            Line::Words(w) => format!("Program log: {:#x}, {:#x}, {:#x}, {:#x}, {:#x}", w[0], w[1], w[2], w[3], w[4]).into_bytes(),
        };
        // Agave's log ends at 10,000 bytes
        if written + m.len() >= 10_000 { if !cut { text.push("Log truncated".into()) } cut = true } else { written += m.len(); text.push(m) }
    }
    let hex = |m: &Vec<u8>| m.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let log = if text.is_empty() { String::new() } else { format!(" L {}", text.iter().map(hex).collect::<Vec<_>>().join(",")) };
    let [_, used, result, fault, at] = w;
    let (pc, open) = (at / 256, at % 256);
    if fault == 0 { return format!("1 E {result} {used} - {open} {hash:x}{log}") }
    let letter = if fault % 2 == 1 { "S" } else { "L" };
    let (own, name) = match fault {
        1..=7 => (true, (fault - 1).to_string()),
        16 | 17 => (true, format!("av{letter}:{}:{}", place.0, place.1)),
        18 | 19 => (false, format!("s:av{letter}:{}:{}", place.0, place.1)),
        20 => (false, format!("nm:{}", place.0)),
        _ => (false, format!("s:{}", ["abort", "panic", "utf8", "overlap", "slices", "budget", "align", "length"].get(fault as usize - 8).unwrap_or(&"?"))),
    };
    format!("1 F {name} {used} {} {open} {hash:x}{log}", if own { pc.to_string() } else { "-".into() })
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let word = |k: usize| a[k].parse::<usize>().unwrap();
    match a[0].as_str() {
        "levels" => {
            let (vm, program) = (load(&a[1]), load(&a[2]));
            let alone = run(&program, 200_000, 32768, 0, &plain(&[]));
            let lines = |r: &Ran| r.log.iter().filter_map(|l| match l { Line::Words(w) if w[0] != 0x5afe => Some(w[0]), _ => None }).collect::<Vec<_>>();
            println!("alone:   {} units, logged {:?}", alone.used, lines(&alone));
            let (mut input, mut counted) = (plain(&job(&program, 200_000, 4096, 0, false, 0, &plain(&[]))), alone.used);
            for level in 1..=word(3) {
                let start = std::time::Instant::now();
                let mut r = run(&vm, u64::MAX >> 1, 256 << 20, 0, &input);
                let w = last(&mut r);
                println!("level {level}: {} units in {:.3} s, {} bytes of heap, input {} bytes. The same numbers: {}. The VM counted {} units for what ran in it, as Agave did one level up: {}", r.used, start.elapsed().as_secs_f64(), r.heap, input[0].2.len(), lines(&r) == lines(&alone), w[1], w[1] == counted);
                counted = r.used;
                input = plain(&job(&vm, u64::MAX >> 2, 12 * 4096, (r.heap as usize + 4096) & !7, false, 0, &input));
            }
        }
        "cases" => {
            let (vm, program) = (load(&a[1]), load(&a[2]));
            for c in cases(&a[3]) {
                let j = job(&program, c.budget, 64 * 4096, c.heap, true, c.r2, &c.input);
                let len = j.len();
                let mut r = run(&vm, u64::MAX >> 1, 64 << 20, 0, &plain(&j));
                let w = last(&mut r);
                let place = if w[3] < 16 { (0, 0) } else { match r.log.pop() { Some(Line::Words([0xfa17, at, len, ..])) => (at, len), _ => panic!("no address") } };
                let lens: Vec<usize> = [64 * 4096, c.heap].into_iter().chain(c.input.iter().map(|p| p.2.len())).collect();
                println!("{}", answer(program.get_ro_section(), &back(&r.parts[0].2[16..16 + len], &lens), &r.log, w, place));
                eprintln!("{}", r.used);
            }
        }
        "small" => {
            let (vm, program, stack) = (load(&a[1]), load(&a[2]), word(4));
            for (k, c) in cases(&a[3]).iter().enumerate() {
                let alone = run(&program, c.budget, c.heap, c.r2, &c.input);
                let j = job(&program, c.budget, stack, c.heap, false, c.r2, &c.input);
                let mut r = run(&vm, 1_400_000, 256 << 10, 0, &plain(&j));
                let w = last(&mut r);
                let lens: Vec<usize> = c.input.iter().map(|p| p.2.len()).collect();
                let memory = back(&r.parts[0].2[16..16 + j.len()], &lens).iter().zip(&alone.parts).all(|(x, y)| *x == y.2);
                println!("case {k}: alone {:?} with {} units, inside {:?} with {}. It took {} units and {} bytes of heap. The same: {}", alone.end, alone.used, r.end, w[1], r.used, r.heap, memory && alone.end == r.end && alone.used == w[1]);
            }
        }
        "job" => {
            let (program, c) = (load(&a[1]), cases(&a[2]).swap_remove(word(3)));
            fs::write(&a[5], job(&program, c.budget, word(4), c.heap, false, c.r2, &c.input)).unwrap();
            let alone = run(&program, c.budget, c.heap, c.r2, &c.input);
            println!("alone: {:?} with {} units", alone.end, alone.used);
            fs::write(&a[6], job(&program, c.budget, word(4), c.heap, false, c.r2, &alone.parts)).unwrap();
        }
        "nest" => {
            let (vm, program) = (load(&a[1]), load(&a[2]));
            let inner = job(&program, 200_000, 4096, 0, false, 0, &plain(&[]));
            fs::write(format!("{}-1.job", a[3]), &inner).unwrap();
            let r = run(&vm, u64::MAX >> 1, 256 << 10, 0, &plain(&inner));
            fs::write(format!("{}-2.job", a[3]), job(&vm, 1_400_000, 12 * 4096, (r.heap as usize + 64) & !7, false, 0, &plain(&inner))).unwrap();
        }
        other => panic!("{other}?"),
    }
}
