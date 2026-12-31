//! What the tests of SIMD-0706 need: small programs, ELF files around them, and the loader's instructions.

use {
    solana_instruction::{AccountMeta, Instruction},
    solana_loader_v3_interface::{get_program_data_address, instruction as loader},
    solana_program_runtime::{
        invoke_context::InvokeContext,
        solana_sbpf::{
            assembler::assemble,
            ebpf,
            program::{BuiltinProgram, SBPFVersion},
            vm::Config,
        },
    },
    solana_pubkey::Pubkey,
    std::sync::Arc,
};

pub const FEATURE: Pubkey = agave_feature_set::reject_unknown_syscalls_and_alloc_free::ID;
/// `CALL_IMM 0x83F00E8F` in the proposal
pub const ALLOC_FREE: u32 = 0x83F0_0E8F;
/// no syscall has this number
pub const UNKNOWN: u32 = 0x1234_5678;
/// `syscall_base_cost`
pub const BASE_COST: u64 = 100;
/// what the loader itself costs
pub const LOADER_UNITS: u64 = 2_370;

pub fn hash(name: &str) -> u32 {
    ebpf::hash_symbol_name(name.as_bytes())
}

/// Machine code of a program of SBPFv3, from the assembler's text. (`syscall 0x...` becomes the signed number that the assembler wants.)
pub fn code(text: &str) -> Vec<u8> {
    let signed = |line: &str| match line.trim().strip_prefix("syscall 0x") {
        Some(hex) => format!("syscall {}", u32::from_str_radix(hex, 16).unwrap() as i32),
        None => line.trim().to_string(),
    };
    let text = &text.lines().map(signed).collect::<Vec<_>>().join("\n");
    let config = Config { enabled_sbpf_versions: SBPFVersion::V3..=SBPFVersion::V3, ..Config::default() };
    let exe = assemble::<InvokeContext>(text, Arc::new(BuiltinProgram::new_loader(config))).unwrap_or_else(|e| panic!("{e}\n{text}"));
    exe.get_text_bytes().1.to_vec()
}

/// One instruction, for what the assembler doesn't write.
pub fn insn(opc: u8, dst: u8, src: u8, off: i16, imm: u32) -> Vec<u8> {
    let mut i = vec![opc, src << 4 | dst];
    i.extend(off.to_le_bytes());
    i.extend(imm.to_le_bytes());
    i
}

/// The smallest file with this code that the strict parser takes. `version` 3 or more.
pub fn elf(version: u32, code: &[u8]) -> Vec<u8> {
    let start = ebpf::MM_BYTECODE_START;
    let mut f = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    f.extend(3u16.to_le_bytes()); // a shared object
    f.extend(247u16.to_le_bytes()); // BPF
    f.extend(1u32.to_le_bytes());
    [start, 64, 0].iter().for_each(|x: &u64| f.extend(x.to_le_bytes())); // entry, program headers, section headers
    f.extend(version.to_le_bytes());
    [64u16, 56, 1, 64, 0, 0].iter().for_each(|x| f.extend(x.to_le_bytes()));
    assert_eq!(f.len(), 64);
    [1u32, 1].iter().for_each(|x| f.extend(x.to_le_bytes())); // to be loaded, executable
    [120, start, start, code.len() as u64, code.len() as u64, 8].iter().for_each(|x: &u64| f.extend(x.to_le_bytes()));
    assert_eq!(f.len(), 120);
    f.extend(code);
    f
}
pub fn v3(text: &str) -> Vec<u8> {
    elf(3, &code(text))
}

/// Succeeds and does nothing. `tag` makes the files differ.
pub fn harmless(tag: u32) -> Vec<u8> {
    v3(&format!("mov64 r0, 0\nmov64 r1, {}\nmov64 r2, 0\nmov64 r3, 0\nexit", tag & 0x7fff_ffff))
}
pub const HARMLESS_UNITS: u64 = 5;

/// Asks for `size` bytes `times` times (with `free` as the second argument) and succeeds.
pub fn allocates(times: u32, size: i64, free: i64) -> Vec<u8> {
    v3(&format!(
        "mov64 r6, {times}
        again:
        jeq r6, 0, done
        mov64 r1, {size}
        mov64 r2, {free}
        syscall {ALLOC_FREE:#x}
        sub64 r6, 1
        ja again
        done:
        mov64 r0, 0
        exit"
    ))
}
/// units of `allocates` without the calls' own price
pub fn allocates_units(times: u64) -> u64 {
    1 + 6 * times + 1 + 2
}

/// Calls this syscall if the first byte of the instruction data is 1, otherwise it succeeds. For an instruction without accounts.
pub fn calls_if_asked(syscall: u32) -> Vec<u8> {
    v3(&format!(
        "ldxb r3, [r1+16]
        jne r3, 1, done
        mov64 r1, 8
        mov64 r2, 0
        syscall {syscall:#x}
        done:
        mov64 r0, 0
        exit"
    ))
}

/// The first account is a program: calls it with the other accounts, as they came, and with the same data.
pub fn passes_on() -> Vec<u8> {
    let invoke = hash("sol_invoke_signed_c");
    v3(&format!(
        "mov64 r7, 0
        ldxdw r8, [r1+0]
        mov64 r9, r1
        add64 r1, 8
        lddw r4, 0x300000100
        lddw r5, 0x300001000
        account:
        jeq r7, r8, call
        ldxb r0, [r1+0]
        jne r0, 255, twice
        mov64 r2, r1
        add64 r2, 8
        stxdw [r5+0], r2
        jeq r7, 0, info
        stxdw [r4+0], r2
        ldxb r0, [r1+2]
        stxb [r4+8], r0
        ldxb r0, [r1+1]
        stxb [r4+9], r0
        add64 r4, 16
        info:
        add64 r2, 32
        stxdw [r5+32], r2
        add64 r2, 32
        stxdw [r5+8], r2
        ldxdw r3, [r1+80]
        stxdw [r5+16], r3
        add64 r2, 16
        stxdw [r5+24], r2
        ldxb r0, [r1+1]
        stxb [r5+48], r0
        ldxb r0, [r1+2]
        stxb [r5+49], r0
        ldxb r0, [r1+3]
        stxb [r5+50], r0
        add64 r2, r3
        add64 r2, 10247
        and64 r2, -8
        ldxdw r0, [r2+0]
        stxdw [r5+40], r0
        mov64 r1, r2
        add64 r1, 8
        add64 r5, 56
        add64 r7, 1
        ja account
        call:
        lddw r6, 0x300000010
        mov64 r0, r9
        add64 r0, 16
        stxdw [r6+0], r0
        lddw r0, 0x300000100
        stxdw [r6+8], r0
        mov64 r0, r8
        sub64 r0, 1
        stxdw [r6+16], r0
        mov64 r0, r1
        add64 r0, 8
        stxdw [r6+24], r0
        ldxdw r0, [r1+0]
        stxdw [r6+32], r0
        mov64 r1, r6
        lddw r2, 0x300001000
        mov64 r3, r8
        mov64 r4, 0
        mov64 r5, 0
        syscall {invoke:#x}
        exit
        twice:
        mov64 r0, 77
        exit"
    ))
}
/// through `passes_on`: `program` has to be among the accounts, first
pub fn through(proxy: &Pubkey, inner: Instruction) -> Instruction {
    let mut accounts = vec![AccountMeta::new_readonly(inner.program_id, false)];
    accounts.extend(inner.accounts);
    Instruction { program_id: *proxy, accounts, data: inner.data }
}

pub fn program_data(program: &Pubkey) -> Pubkey {
    get_program_data_address(program)
}
pub fn upgrade(program: &Pubkey, buffer: &Pubkey, authority: &Pubkey, spill: &Pubkey) -> Instruction {
    loader::upgrade(program, buffer, authority, spill)
}
/// Creates the program account and deploys. `program` has to sign, too.
pub fn deploy(payer: &Pubkey, program: &Pubkey, buffer: &Pubkey, authority: &Pubkey, rent: u64, len: usize) -> Vec<Instruction> {
    #[allow(deprecated)]
    loader::deploy_with_max_program_len(payer, program, buffer, authority, rent, len).unwrap()
}

/// A program for the tests of deployments.
#[derive(Clone)]
pub struct TestFile {
    pub name: &'static str,
    pub elf: Vec<u8>,
    /// the number that the verifier complains about once the feature is there
    pub number: Option<u32>,
    /// instructions, if it is called and not asked for anything
    pub units: u64,
    /// calls of `sol_alloc_free_`, not asked and asked
    pub alloc_calls: [u64; 2],
}

pub fn files() -> Vec<TestFile> {
    let file = |name, elf, number, units, alloc_calls| TestFile { name, elf, number, units, alloc_calls };
    let constant = [insn(0xb7, 1, 0, 0, ALLOC_FREE), code("mov64 r0, 0\nexit")].concat();
    vec![
        file("nothing special", harmless(1), None, HARMLESS_UNITS, [0, 0]),
        file("a syscall that exists", calls_if_asked(hash("sol_log_")), None, 4, [0, 0]),
        file("sol_alloc_free_", allocates(1, 8, 0), Some(ALLOC_FREE), allocates_units(1), [1, 1]),
        file("sol_alloc_free_, if asked", calls_if_asked(ALLOC_FREE), Some(ALLOC_FREE), 4, [0, 1]),
        file("an unknown syscall", calls_if_asked(UNKNOWN), Some(UNKNOWN), 4, [0, 0]),
        file("unknown: number 0", calls_if_asked(0), Some(0), 4, [0, 0]),
        file("unknown: all bits", calls_if_asked(u32::MAX), Some(u32::MAX), 4, [0, 0]),
        file("behind the exit, nobody gets there", v3(&format!("mov64 r0, 0\nexit\nsyscall {ALLOC_FREE:#x}\nexit")), Some(ALLOC_FREE), 2, [0, 0]),
        file(
            "in a function",
            v3(&format!("call function_a\nmov64 r0, 0\nexit\nfunction_a:\nmov64 r1, 8\nmov64 r2, 0\nsyscall {ALLOC_FREE:#x}\nexit")),
            Some(ALLOC_FREE),
            7,
            [1, 1],
        ),
        file("the first of two", v3(&format!("mov64 r0, 0\nexit\nsyscall {UNKNOWN:#x}\nsyscall {ALLOC_FREE:#x}\nexit")), Some(UNKNOWN), 2, [0, 0]),
        // the same 32 bits where they are no call of a syscall
        file("the number as a constant", elf(3, &constant), None, 3, [0, 0]),
    ]
}
