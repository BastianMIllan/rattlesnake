// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Differential test: random sBPF V0 programs through Solana's real VM (`solana-sbpf`), compared
//! with the VM in vm/, which is proved equal to our spec.
//!
//! `difftest gen N SEED cases.bin anza.txt` writes N cases and the real VM's answers.
//! `difftest gen-sys N SEED cases.bin` writes N cases that call syscalls, for `agave-run` to answer.
//! `difftest gen3 N SEED cases.bin` and `difftest gen3-sys N SEED cases.bin` write sBPF version 3
//! cases, for `agave-run v3`: 32-bit jumps, `callx` on dst, and `call` as a syscall (src 0) or a
//! call relative to the slot (src 1). Their memory is the program as read-only data at 0, then
//! the stack, heap and input, and their table of functions is empty.
//! `difftest cmp cases.bin anza.txt ours.txt` compares those with our runner's answers.
//!
//! A case is `len: u64, prog: [u8; len], budget: u64, regs: [u64; 11]`, then `count: u64` and
//! that many regions of `start: u64, writable: u64, len: u64, bytes: [u8; len]`, then `count: u64` and
//! that many functions of `key: u64, pc: u64`, all little-endian.
//! An answer line is `V E r0 used - depth memory`, `V F fault used pc depth memory` or `V -` when the real VM rejects
//! the program, where V is 1 if the verifier accepts it, `pc` is the slot it stopped at, `depth` counts
//! the calls not yet returned, and `memory` hashes every region's bytes
//! after the run. An access violation's fault is `avL:addr:len` for a load, `avS:addr:len` for a store.

use solana_sbpf::{
    aligned_memory::AlignedMemory,
    ebpf,
    elf::Executable,
    error::{EbpfError, ProgramResult},
    memory_region::{AccessType, MemoryMapping, MemoryRegion},
    program::{BuiltinProgram, FunctionRegistry, SBPFVersion},
    test_utils::TestContextObject,
    verifier::RequisiteVerifier,
    vm::{CallFrame, Config, EbpfVm, ExecutionMode},
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Whether the cases being made are version 3 programs.
static V3: AtomicBool = AtomicBool::new(false);

fn v3() -> bool {
    V3.load(Ordering::Relaxed)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

const INTERESTING: [u64; 22] = [
    0, 1, 2, 7, 8, 15, 16, 31, 32, 33, 63, 64, 65, 0x7f, 0xff, 0x7fff, 0x8000, 0xffff,
    0x7fff_ffff, 0x8000_0000, 0xffff_fffe, 0xffff_ffff,
];

fn imm(rng: &mut Rng) -> u64 {
    match rng.below(4) {
        0 => rng.next() & 0xffff_ffff,
        _ => INTERESTING[rng.below(INTERESTING.len() as u64) as usize],
    }
}

fn word(rng: &mut Rng) -> u64 {
    match rng.below(5) {
        0 => rng.next(),
        1 => rng.next() | 0x8000_0000_0000_0000,
        2 => 0u64.wrapping_sub(INTERESTING[rng.below(INTERESTING.len() as u64) as usize]),
        _ => INTERESTING[rng.below(INTERESTING.len() as u64) as usize],
    }
}

fn dst(rng: &mut Rng) -> u8 {
    if rng.chance(3) { rng.below(16) as u8 } else { rng.below(10) as u8 }
}

fn src(rng: &mut Rng) -> u8 {
    if rng.chance(3) { rng.below(16) as u8 } else { rng.below(11) as u8 }
}

fn slot(opc: u8, d: u8, s: u8, off: u16, imm: u64) -> [u8; 8] {
    let i = (imm as u32).to_le_bytes();
    let o = off.to_le_bytes();
    [opc, d | (s << 4), o[0], o[1], i[0], i[1], i[2], i[3]]
}

/// The memory of a case, as Solana lays it out: read-only data (empty here) and the program,
/// then the stack, the heap and the input, whose sizes vary. The input is sometimes read-only,
/// as a read-only account is.
struct Region {
    start: u64,
    writable: bool,
    bytes: Vec<u8>,
}

fn random(rng: &mut Rng, len: u64) -> Vec<u8> {
    (0..len).map(|_| rng.below(256) as u8).collect()
}

/// The program's region is filled in once the program is made. Some stacks hold a few 4096-byte
/// frames, so that a call's r10 still points into the stack.
fn layout(rng: &mut Rng, sys: bool) -> Vec<Region> {
    let stack_len = [0, 8, 64, 512, 512, 4096, 8192, 12288][rng.below(8) as usize];
    let heap_len = if sys { [0, 64, 256, 1024][rng.below(4) as usize] } else { [0, 8, 32, 64][rng.below(4) as usize] };
    let input = if sys && rng.chance(50) {
        (0..rng.below(200)).map(|_| 0x20 + rng.below(0x5f) as u8).collect()
    } else {
        let n = rng.below(72);
        random(rng, n)
    };
    let mut mem = vec![
        Region { start: ebpf::MM_RODATA_START, writable: false, bytes: Vec::new() },
        Region { start: ebpf::MM_BYTECODE_START, writable: false, bytes: vec![0; 64] },
        Region { start: ebpf::MM_STACK_START, writable: true, bytes: vec![0; stack_len] },
        Region { start: ebpf::MM_HEAP_START, writable: true, bytes: random(rng, heap_len) },
        Region { start: ebpf::MM_INPUT_START, writable: rng.chance(80), bytes: input },
    ];
    // A table of up to four slices at the heap's start, as `sol_sha256` reads one.
    if sys && heap_len >= 64 && rng.chance(70) {
        for i in 0..4 {
            let p = sys_pointer(rng, &mem);
            let n = if rng.chance(90) { rng.below(65) } else { word(rng) };
            mem[3].bytes[16 * i..16 * i + 8].copy_from_slice(&p.to_le_bytes());
            mem[3].bytes[16 * i + 8..16 * i + 16].copy_from_slice(&n.to_le_bytes());
        }
    }
    mem
}

/// The syscalls that the spec models, and one that it doesn't, which the comparison skips.
const SYSCALLS: [&str; 12] = [
    "abort", "sol_panic_", "sol_log_", "sol_log_64_", "sol_log_compute_units_", "sol_log_pubkey",
    "sol_memcpy_", "sol_memmove_", "sol_memset_", "sol_memcmp_", "sol_sha256", "sol_log_data",
];

/// A pointer for a syscall: mostly into the stack, heap or input, often aligned, sometimes
/// into the program, or just past a region's end, or anywhere.
fn sys_pointer(rng: &mut Rng, mem: &[Region]) -> u64 {
    if rng.chance(10) {
        return word_or_address(rng, mem);
    }
    let k = [1, 2, 2, 3, 3, 3, 4, 4, 4, 4][rng.below(10) as usize];
    let r = &mem[k];
    let len = r.bytes.len() as u64;
    let off = rng.below(len + 1);
    let off = match rng.below(3) {
        0 => off & !7,
        1 => off & !3,
        _ => off,
    };
    let start = if v3() && k == 1 && rng.chance(50) { ebpf::MM_RODATA_START } else { r.start };
    start + off
}

/// A length for a syscall: mostly short, sometimes long enough to cost more, or huge.
fn sys_len(rng: &mut Rng) -> u64 {
    match rng.below(100) {
        0..=9 => 0,
        10..=69 => 1 + rng.below(32),
        70..=84 => 33 + rng.below(268),
        85..=92 => [250, 500, 1000, 4096][rng.below(4) as usize],
        93..=96 => word(rng),
        _ => [(1u64 << 63) - 1, 1 << 63][rng.below(2) as usize],
    }
}

/// Sets register r to v, with `mov64` when it fits and `lddw` when it doesn't.
fn set(out: &mut Vec<[u8; 8]>, r: u8, v: u64) {
    if v < 0x8000_0000 {
        out.push(slot(0xb7, r, 0, 0, v));
    } else {
        out.push(slot(0x18, r, 0, 0, v));
        out.push(slot(0, 0, 0, 0, v >> 32));
    }
}

/// A syscall with arguments that it can use, now and then left as they were.
fn syscall(rng: &mut Rng, mem: &[Region], out: &mut Vec<[u8; 8]>) {
    let name = SYSCALLS[match rng.below(100) {
        0..=2 => 0,
        3..=5 => 1,
        6..=97 => 2 + rng.below(9) as usize,
        _ => 11,
    }];
    let arg = |out: &mut Vec<[u8; 8]>, rng: &mut Rng, r: u8, v: u64| {
        if rng.chance(92) {
            set(out, r, v);
        }
    };
    match name {
        "sol_log_" | "sol_panic_" => {
            let (p, n) = (sys_pointer(rng, mem), sys_len(rng));
            arg(out, rng, 1, p);
            arg(out, rng, 2, n);
        }
        "sol_log_64_" => {
            for r in 1..=5 {
                let w = word(rng);
                arg(out, rng, r, w);
            }
        }
        "sol_log_pubkey" => {
            let p = sys_pointer(rng, mem);
            arg(out, rng, 1, p);
        }
        "sol_memcpy_" | "sol_memmove_" => {
            let (d, s, n) = (sys_pointer(rng, mem), sys_pointer(rng, mem), sys_len(rng));
            arg(out, rng, 1, d);
            arg(out, rng, 2, s);
            arg(out, rng, 3, n);
        }
        "sol_memset_" => {
            let (d, c, n) = (sys_pointer(rng, mem), if rng.chance(70) { rng.below(256) } else { word(rng) }, sys_len(rng));
            arg(out, rng, 1, d);
            arg(out, rng, 2, c);
            arg(out, rng, 3, n);
        }
        "sol_memcmp_" => {
            let (a, b, n, o) = (sys_pointer(rng, mem), sys_pointer(rng, mem), sys_len(rng), sys_pointer(rng, mem));
            arg(out, rng, 1, a);
            arg(out, rng, 2, b);
            arg(out, rng, 3, n);
            arg(out, rng, 4, o);
        }
        "sol_sha256" => {
            let table = if rng.chance(80) { mem[3].start + 16 * rng.below(2) } else { sys_pointer(rng, mem) };
            let count = match rng.below(20) {
                0 => 0,
                1 => 20000 + rng.below(3),
                2 => word(rng),
                _ => 1 + rng.below(4),
            };
            let o = sys_pointer(rng, mem);
            arg(out, rng, 1, table);
            arg(out, rng, 2, count);
            arg(out, rng, 3, o);
        }
        _ => {}
    }
    out.push(slot(0x85, 0, 0, 0, ebpf::hash_symbol_name(name.as_bytes()) as u64));
}

/// A word, or more often an address in or just around one of the regions, mostly the writable
/// ones, or the address of a slot of the program, as `callx` takes.
fn word_or_address(rng: &mut Rng, mem: &[Region]) -> u64 {
    if rng.chance(30) {
        return word(rng);
    }
    if rng.chance(15) {
        let misaligned = if rng.chance(15) { rng.below(8) } else { 0 };
        let base = if v3() && rng.chance(50) { ebpf::MM_RODATA_START } else { ebpf::MM_BYTECODE_START };
        return base + 8 * rng.below(18) + misaligned;
    }
    let r = &mem[match rng.below(100) {
        0..=14 => 1,
        15..=49 => 2,
        50..=69 => 3,
        _ => 4,
    }];
    let len = r.bytes.len() as u64;
    match rng.below(10) {
        0..=4 => r.start + rng.below(len.max(1)),
        5..=6 => r.start.wrapping_add(len).wrapping_sub(rng.below(9)),
        _ => r.start.wrapping_add(rng.below(len + 16)).wrapping_sub(8),
    }
}

/// An offset for a load or store: mostly small, either sign, or a stack slot below r10.
fn mem_off(rng: &mut Rng) -> u16 {
    match rng.below(100) {
        0..=59 => (rng.below(17) as i16 - 8) as u16,
        60..=84 => (-8 * (1 + rng.below(8) as i16)) as u16,
        _ => rng.below(65536) as u16,
    }
}

/// The loader's table of functions, as `(key, slot)`: the entry point at slot 0, and a few more
/// keyed as a version-0 ELF loader keys them, by a hash of the slot. Some lie past the program.
fn functions(rng: &mut Rng, slots: usize) -> Vec<(u32, u64)> {
    if v3() {
        return Vec::new();
    }
    let mut funcs = vec![(ebpf::hash_symbol_name(b"entrypoint"), 0u64)];
    for _ in 0..rng.below(5) {
        let pc = rng.below(slots as u64 + 3);
        let key = ebpf::hash_symbol_name(&(pc as usize).to_le_bytes());
        if funcs.iter().all(|&(k, _)| k != key) {
            funcs.push((key, pc));
        }
    }
    funcs
}

/// A random program: arithmetic, jumps, `lddw`, loads and stores, calls and `exit`, with a few
/// random slots for the verifier. Its registers and `lddw` words are often addresses in `mem`,
/// and its calls mostly name functions in `funcs`.
fn program(rng: &mut Rng, mem: &[Region], funcs: &[(u32, u64)], slots: usize, sys: bool) -> Vec<u8> {
    let mut out: Vec<[u8; 8]> = Vec::new();
    while out.len() < slots {
        if sys && rng.chance(30) {
            syscall(rng, mem, &mut out);
            continue;
        }
        let x = rng.chance(50) as u8;
        let s = match rng.below(100) {
            0..=19 => {
                let op = rng.below(14) as u8;
                let op = if op == 13 && rng.chance(70) { 11 } else { op };
                slot((op << 4) | 0x07 | (x << 3), dst(rng), src(rng), 0, imm(rng))
            }
            20..=25 if v3() => {
                // Version 3: call with src 1 to a slot near or in the program, call with src 0
                // (a syscall's key or nothing), now and then another src, and callx on dst.
                let here = out.len() as i64;
                if rng.chance(60) {
                    let s = match rng.below(100) {
                        0..=64 => 1,
                        65..=94 => 0,
                        _ => rng.below(16) as u8,
                    };
                    let imm = if s == 1 && rng.chance(90) {
                        let to = if rng.chance(85) {
                            rng.below(slots as u64 + 2) as i64
                        } else {
                            here + 1 + (rng.below(64) as i64 - 32)
                        };
                        (to - (here + 1)) as i32 as u32 as u64
                    } else {
                        imm(rng)
                    };
                    slot(0x85, if rng.chance(5) { rng.below(16) as u8 } else { 0 }, s, 0, imm)
                } else {
                    let r = if rng.chance(5) { 10 + rng.below(6) } else { rng.below(10) } as u8;
                    let i = if rng.chance(70) { 0 } else { imm(rng) };
                    slot(0x8d, r, if rng.chance(5) { rng.below(16) as u8 } else { 0 }, 0, i)
                }
            }
            20..=25 => {
                // call and callx
                if rng.chance(60) {
                    let key = if rng.chance(75) {
                        funcs[rng.below(funcs.len() as u64) as usize].0 as u64
                    } else {
                        imm(rng)
                    };
                    slot(0x85, 0, 0, 0, key)
                } else {
                    let r = if rng.chance(5) { 10 + rng.below(6) } else { rng.below(10) };
                    slot(0x8d, 0, 0, 0, r)
                }
            }
            26..=37 => {
                let op = rng.below(14) as u8;
                let w = if op == 13 {
                    [16, 32, 64, 0, 8][rng.below(5) as usize]
                } else {
                    imm(rng)
                };
                slot((op << 4) | 0x04 | (x << 3), dst(rng), src(rng), 0, w)
            }
            38..=62 => {
                // ldx, st and stx, in each of the four sizes. A store may use r10 as its base.
                let size = [0x00u8, 0x08, 0x10, 0x18][rng.below(4) as usize];
                let base = if rng.chance(3) { rng.below(16) as u8 } else { rng.below(11) as u8 };
                match rng.below(3) {
                    0 => slot(0x61 | size, dst(rng), base, mem_off(rng), 0),
                    1 => slot(0x62 | size, base, 0, mem_off(rng), imm(rng)),
                    _ => slot(0x63 | size, base, src(rng), mem_off(rng), 0),
                }
            }
            63..=79 => {
                let op = [0u8, 1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 13][rng.below(12) as usize];
                let here = out.len() as i64;
                let to = if rng.chance(85) {
                    rng.below(slots as u64 + 1) as i64
                } else {
                    here + 1 + (rng.below(64) as i64 - 32)
                };
                let off = (to - (here + 1)) as i16 as u16;
                // Version 3 has the 32-bit jumps of class 6, which have no `ja`.
                let class = if v3() && rng.chance(50) { 0x06 } else { 0x05 };
                let op = if class == 0x06 && op == 0 && rng.chance(80) { 1 } else { op };
                slot((op << 4) | class | (x << 3), dst(rng), src(rng), off, imm(rng))
            }
            80..=87 => {
                let w = word_or_address(rng, mem);
                out.push(slot(0x18, dst(rng), 0, 0, w));
                if rng.chance(95) {
                    slot(0, 0, 0, 0, w >> 32)
                } else {
                    slot(rng.below(256) as u8, 0, 0, 0, 0)
                }
            }
            88..=96 => slot(0x95, 0, 0, 0, 0),
            _ => {
                let mut b = [0u8; 8];
                for v in b.iter_mut() {
                    *v = rng.below(256) as u8;
                }
                b
            }
        };
        out.push(s);
    }
    if rng.chance(85) {
        out.push(slot(0x95, 0, 0, 0, 0));
    }
    let mut bytes: Vec<u8> = out.concat();
    if rng.chance(2) {
        bytes.truncate(rng.below(bytes.len() as u64 + 1) as usize);
    }
    bytes
}

fn fault_code(e: &EbpfError) -> String {
    let access = |t: &AccessType, addr: &u64, len: &u64| {
        format!("av{}:{addr}:{len}", if *t == AccessType::Store { "S" } else { "L" })
    };
    match e {
        EbpfError::ExceededMaxInstructions => "0".into(),
        EbpfError::ExecutionOverrun => "1".into(),
        EbpfError::DivideByZero => "2".into(),
        EbpfError::InvalidInstruction => "3".into(),
        EbpfError::UnsupportedInstruction => "4".into(),
        EbpfError::CallDepthExceeded => "5".into(),
        EbpfError::CallOutsideTextSegment => "6".into(),
        // The two differ only in the name that the message gives the region.
        EbpfError::AccessViolation(t, addr, len, _) => access(t, addr, len),
        EbpfError::StackAccessViolation(t, addr, len, _) => access(t, addr, len),
        other => format!("other:{other:?}").replace(' ', "_"),
    }
}

/// FNV-1a over each region's bytes and then its length. The runner computes the same.
fn hash<'a>(regions: impl Iterator<Item = &'a [u8]>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for bytes in regions {
        for &b in bytes {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        h = (h ^ bytes.len() as u64).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// What Solana's VM says: the verifier's verdict, then how a verified program ends: r0 or the
/// fault, the instructions used, the slot it stopped at, the calls not yet returned, and what is
/// in memory after it.
fn anza(loader: &Arc<BuiltinProgram<TestContextObject>>, c: &Case) -> String {
    let (prog, mem) = (&c.prog, &c.mem);
    let mut registry = FunctionRegistry::default();
    for (i, &(key, pc)) in c.funcs.iter().enumerate() {
        let name = if i == 0 { b"entrypoint".to_vec() } else { format!("f{pc}").into_bytes() };
        registry.register_function(key, name, pc as usize).unwrap();
    }
    let Ok(executable) =
        Executable::<TestContextObject>::from_text_bytes(prog, loader.clone(), SBPFVersion::V0, registry)
    else {
        return "0 -".into();
    };
    if executable.verify::<RequisiteVerifier>().is_err() {
        return "0 -".into();
    }
    assert_eq!(executable.get_entrypoint_instruction_offset(), 0);
    // The loader's table is the one that the runner gets.
    let mut table: Vec<(u32, u64)> =
        executable.get_function_registry().iter().map(|(k, (_, pc))| (k, pc as u64)).collect();
    let mut ours = c.funcs.clone();
    table.sort();
    ours.sort();
    assert_eq!(table, ours);
    let mut context = TestContextObject::new(c.budget);
    let version = executable.get_sbpf_version();
    let [rodata, bytecode] = executable.get_ro_regions();
    // The regions that `layout` describes are the ones that the VM gets.
    assert_eq!(rodata.vm_addr_range(), mem[0].start..mem[0].start);
    assert_eq!(bytecode.vm_addr_range(), mem[1].start..mem[1].start + prog.len() as u64);
    assert_eq!(executable.get_config().stack_frame_size, 4096);
    assert_eq!(executable.get_config().max_call_depth, 64);
    let mut rest: Vec<AlignedMemory<{ ebpf::HOST_ALIGN }>> =
        mem[2..].iter().map(|r| AlignedMemory::from_slice(&r.bytes)).collect();
    let mut regions = vec![rodata, bytecode];
    for (r, host) in mem[2..].iter().zip(rest.iter_mut()) {
        regions.push(if r.writable {
            MemoryRegion::new(&mut *host, r.start)
        } else {
            MemoryRegion::new(&*host, r.start)
        });
    }
    context.memory_mapping =
        unsafe { MemoryMapping::from_regions(regions, executable.get_config(), version).unwrap() };
    let mut vm = EbpfVm::new(loader.clone(), version, &mut context, mem[2].bytes.len());
    vm.registers[..11].copy_from_slice(&c.regs);
    let mut frames = vec![CallFrame::default(); executable.get_config().max_call_depth];
    let (count, result) = vm.execute_program(&executable, &mut ExecutionMode::Interpreted, &mut frames);
    let (pc, depth) = (vm.registers[11], vm.call_depth);
    drop(vm);
    drop(context);
    let after = hash([&[][..], &prog[..]].into_iter().chain(rest.iter().map(|m| m.as_slice())));
    match result {
        ProgramResult::Ok(r0) => format!("1 E {r0} {count} - {depth} {after:x}"),
        ProgramResult::Err(e) => format!("1 F {} {count} {pc} {depth} {after:x}", fault_code(&e)),
    }
}

fn u64_at(b: &[u8], at: &mut usize) -> u64 {
    let v = u64::from_le_bytes(b[*at..*at + 8].try_into().unwrap());
    *at += 8;
    v
}

struct Case {
    prog: Vec<u8>,
    budget: u64,
    regs: [u64; 11],
    mem: Vec<Region>,
    funcs: Vec<(u32, u64)>,
}

fn cases(bytes: &[u8]) -> Vec<Case> {
    let mut at = 0;
    let mut out = Vec::new();
    while at < bytes.len() {
        let len = u64_at(bytes, &mut at) as usize;
        let prog = bytes[at..at + len].to_vec();
        at += len;
        let budget = u64_at(bytes, &mut at);
        let mut regs = [0u64; 11];
        for r in regs.iter_mut() {
            *r = u64_at(bytes, &mut at);
        }
        let count = u64_at(bytes, &mut at);
        let mut mem = Vec::new();
        for _ in 0..count {
            let start = u64_at(bytes, &mut at);
            let writable = u64_at(bytes, &mut at) == 1;
            let len = u64_at(bytes, &mut at) as usize;
            mem.push(Region { start, writable, bytes: bytes[at..at + len].to_vec() });
            at += len;
        }
        let count = u64_at(bytes, &mut at);
        let mut funcs = Vec::new();
        for _ in 0..count {
            let key = u64_at(bytes, &mut at) as u32;
            let pc = u64_at(bytes, &mut at);
            funcs.push((key, pc));
        }
        out.push(Case { prog, budget, regs, mem, funcs });
    }
    out
}

fn write_case(bin: &mut Vec<u8>, c: &Case) {
    bin.extend_from_slice(&(c.prog.len() as u64).to_le_bytes());
    bin.extend_from_slice(&c.prog);
    bin.extend_from_slice(&c.budget.to_le_bytes());
    for r in c.regs {
        bin.extend_from_slice(&r.to_le_bytes());
    }
    bin.extend_from_slice(&(c.mem.len() as u64).to_le_bytes());
    for r in &c.mem {
        bin.extend_from_slice(&r.start.to_le_bytes());
        bin.extend_from_slice(&(r.writable as u64).to_le_bytes());
        bin.extend_from_slice(&(r.bytes.len() as u64).to_le_bytes());
        bin.extend_from_slice(&r.bytes);
    }
    bin.extend_from_slice(&(c.funcs.len() as u64).to_le_bytes());
    for &(key, pc) in &c.funcs {
        bin.extend_from_slice(&(key as u64).to_le_bytes());
        bin.extend_from_slice(&pc.to_le_bytes());
    }
}

fn hex(prog: &[u8]) -> String {
    prog.chunks(8)
        .map(|c| c.iter().map(|b| format!("{b:02x}")).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the program has a `call` or `callx` slot.
fn calls(prog: &[u8]) -> bool {
    prog.chunks_exact(8).any(|s| s[0] == 0x85 || s[0] == 0x8d)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args[1].as_str() {
        "gen" | "gen-sys" | "gen3" | "gen3-sys" => {
            let sys = args[1].ends_with("-sys");
            V3.store(args[1].starts_with("gen3"), Ordering::Relaxed);
            let n: u64 = args[2].parse().unwrap();
            let mut rng = Rng(args[3].parse().unwrap());
            let loader = Arc::new(BuiltinProgram::new_loader(Config::default()));
            let mut bin = Vec::new();
            let mut answers = String::new();
            for _ in 0..n {
                let mut mem = layout(&mut rng, sys);
                let slots = 1 + rng.below(14) as usize;
                let funcs = functions(&mut rng, slots);
                let prog = program(&mut rng, &mem, &funcs, slots, sys);
                mem[1].bytes = prog.clone();
                let budget = if !sys {
                    if rng.chance(70) { rng.below(40) } else { 1000 }
                } else {
                    match rng.below(10) {
                        0..=1 => rng.below(40),
                        2..=4 => 50 + rng.below(400),
                        5..=7 => 1000,
                        _ => 20000,
                    }
                };
                let mut regs = [0u64; 11];
                for r in regs.iter_mut() {
                    *r = word_or_address(&mut rng, &mem);
                }
                let stack = (mem[2].start, mem[2].bytes.len() as u64);
                match rng.below(10) {
                    // A real run's frame pointer: the top of the first 4096-byte frame.
                    0..=4 => regs[10] = stack.0 + stack.1.min(4096),
                    5..=6 => regs[10] = stack.0 + stack.1,
                    _ => {}
                }
                // Version 3 maps the program as the read-only data at 0, and nothing at 2^32.
                if v3() {
                    mem[0].bytes = prog.clone();
                    mem.remove(1);
                }
                let c = Case { prog, budget, regs, mem, funcs };
                write_case(&mut bin, &c);
                if !sys && !v3() {
                    answers.push_str(&anza(&loader, &c));
                    answers.push('\n');
                }
            }
            std::fs::write(&args[4], bin).unwrap();
            if !sys && !v3() {
                std::fs::write(&args[5], answers).unwrap();
            }
        }
        "cmp" => {
            let all = cases(&std::fs::read(&args[2]).unwrap());
            let theirs = std::fs::read_to_string(&args[3]).unwrap();
            let ours = std::fs::read_to_string(&args[4]).unwrap();
            let (theirs, ours): (Vec<&str>, Vec<&str>) = (theirs.lines().collect(), ours.lines().collect());
            assert_eq!(theirs.len(), all.len());
            assert_eq!(ours.len(), all.len());
            let (mut ran, mut verdicts, mut bad, mut changed) = (0, 0, 0, 0);
            let (mut inside, mut returned, mut skipped, mut logged) = (0, 0, 0, 0);
            let mut kinds = std::collections::BTreeMap::new();
            for (i, (c, (t, o))) in all.iter().zip(theirs.iter().zip(ours.iter())).enumerate() {
                let (tv, tr) = t.split_at(1);
                let (ov, or) = o.split_at(1);
                if or.contains(" nm:") {
                    skipped += 1;
                    continue;
                }
                let mut wrong = tv != ov;
                verdicts += 1;
                if tv == "1" && !wrong {
                    ran += 1;
                    let (head, log) = match tr.find(" L ") {
                        Some(k) => (&tr[..k], true),
                        None => (tr, false),
                    };
                    if log {
                        logged += 1;
                    }
                    let fields = head.split_whitespace().collect::<Vec<_>>();
                    let kind = match fields.as_slice() {
                        ["E", ..] => "exit".to_string(),
                        ["F", "0", ..] => "fault: out of instructions".to_string(),
                        ["F", "1", ..] => "fault: ran off the end".to_string(),
                        ["F", "2", ..] => "fault: divide by zero".to_string(),
                        ["F", "3", ..] => "fault: invalid instruction".to_string(),
                        ["F", "4", ..] => "fault: unsupported instruction".to_string(),
                        ["F", "5", ..] => "fault: calls too deep".to_string(),
                        ["F", "6", ..] => "fault: call outside the program".to_string(),
                        ["F", f, ..] if f.starts_with("avL") => "fault: bad load".to_string(),
                        ["F", f, ..] if f.starts_with("avS") => "fault: bad store".to_string(),
                        ["F", f, ..] if f.starts_with("s:av") => format!("syscall: {}", &f[2..5]),
                        ["F", f, ..] if f.starts_with("s:") => format!("syscall: {}", &f[2..]),
                        other => other.join(" "),
                    };
                    *kinds.entry(kind).or_insert(0) += 1;
                    wrong = tr != or;
                    let before = format!("{:x}", hash(c.mem.iter().map(|r| r.bytes.as_slice())));
                    if fields.last() != Some(&before.as_str()) {
                        changed += 1;
                    }
                    if fields.len() == 6 && fields[4] != "0" {
                        inside += 1;
                    }
                    if fields[0] == "E" && calls(&c.prog) {
                        returned += 1;
                    }
                }
                if wrong {
                    bad += 1;
                    if bad <= 15 {
                        println!("case {i}: real VM `{t}`, ours `{o}`");
                        println!("  budget {}, regs {:x?}", c.budget, c.regs);
                        println!("  prog {}", hex(&c.prog));
                        println!("  funcs {:x?}", c.funcs);
                        for r in &c.mem {
                            if r.bytes.len() <= 64 {
                                println!("  region {:x} {} {}", r.start, if r.writable { "rw" } else { "ro" }, hex(&r.bytes));
                            } else {
                                println!("  region {:x} {} ({} bytes)", r.start, if r.writable { "rw" } else { "ro" }, r.bytes.len());
                            }
                        }
                    }
                }
            }
            println!("{verdicts} verifier verdicts compared, {ran} verified runs compared");
            println!("runs that changed memory: {changed}");
            println!("runs that stopped inside a call: {inside}");
            println!("runs with calls that exited: {returned}");
            println!("runs that logged: {logged}");
            println!("runs skipped for a syscall the spec doesn't model: {skipped}");
            println!("outcomes seen: {kinds:?}");
            println!("{bad} mismatches");
        }
        _ => panic!("gen or cmp"),
    }
}
