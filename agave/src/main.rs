// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Differential test oracle: random sBPF V0 programs through Agave 4.3.2's real runtime, that is
//! the `solana-sbpf` 0.23.0 interpreter with the syscalls of `solana-syscalls` 4.3.2 and an
//! `InvokeContext` as the context object.
//!
//! `agave-run cases.bin` prints one answer line per case (same case format as `difftest`).
//! `agave-run v3 cases.bin` does the same for sBPF version 3 programs. A version 3 case has four
//! regions, the program as the read-only region at 0, then the stack, heap and input, as
//! `Executable::from_text_bytes` maps a version 3 program: its text at 2^32 can't be read.
//! `agave-run make-demo out.bin` writes hand-made cases that call syscalls, runs and checks them.
//! `agave-run syscalls` prints the murmur3 keys of the syscalls that the loader registers.
//! `agave-run load elfs.bin` loads each ELF of the file (`len: u64, bytes`) with Agave's loader
//! and prints `0 -` if it refuses it, else `1 ro_start ro_len ro_hash text text_len entry funcs
//! funcs_hash verified`, as our runner's `load` mode does.
//! `agave-run exec prog.so cases.bin` prints that line for the program, then runs it on each case
//! (`budget: u64, heap: u64, len: u64, input: [u8; len]`) with the memory that Agave gives a
//! program: the read-only region, a 256 KiB stack, the heap and the input, r1 pointing to the
//! input and r10 to the top of the first stack frame.
//! `agave-run show prog.so cases.bin` does the same, with a line `M hex` after each answer: the
//! input region after the run, which holds the accounts as the program left them.
//! `agave-run time prog.so cases.bin` runs the cases as `exec` does and prints one line,
//! `runs N units U ns T`, where T is the time spent inside `execute_program` alone (the JIT's
//! compilation, done once per program, is left out).
//! With `AGAVE_JIT=1` every mode runs programs with Agave's JIT instead of its interpreter.
//! With `AGAVE_TIME=1` running raw cases also prints that `runs N units U ns T` line.
//!
//! A case is `len: u64, prog: [u8; len], budget: u64, regs: [u64; 11]`, then `count: u64` and
//! that many regions of `start: u64, writable: u64, len: u64, bytes: [u8; len]`, then `count: u64`
//! and that many functions of `key: u64, pc: u64`, all little-endian.
//!
//! An answer line is
//!   `0 -`                                    the program is rejected (loader or verifier),
//!   `1 E r0 used - depth memory`             it exits,
//!   `1 F code used pc depth memory`          the VM itself faults (codes 0-6, avL:..., avS:...),
//!   `1 F s:what used - depth memory`         a syscall fails,
//! followed by ` L hex,hex,...` when the log collector holds messages (each message's UTF-8 bytes
//! in lowercase hex). `used` counts instructions plus syscall costs (compute units), `pc` is the
//! slot where the VM stopped (only known for the VM's own faults: sbpf 0.23 does not write the pc
//! back on exit or on a syscall error), `depth` the calls not yet returned, and `memory` is FNV-1a
//! over every region's bytes and length after the run.

use {
    solana_account::AccountSharedData,
    solana_hash::Hash,
    solana_instruction::error::InstructionError,
    solana_program_runtime::{
        execution_budget::{SVMTransactionExecutionBudget, SVMTransactionExecutionCost},
        invoke_context::{BpfAllocator, EnvironmentConfig, InvokeContext},
        loaded_programs::{
            ProgramCacheForTxBatch, ProgramRuntimeEnvironment, ProgramRuntimeEnvironments,
        },
        memory::MemoryTranslationError,
        memory_context::MemoryContext,
        sysvar_cache::SysvarCache,
    },
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_sbpf::{
        aligned_memory::AlignedMemory,
        ebpf,
        elf::Executable,
        error::{EbpfError, ProgramResult},
        memory_region::{AccessType, MemoryMapping, MemoryRegion},
        program::{FunctionRegistry, SBPFVersion},
        verifier::RequisiteVerifier,
        vm::{CallFrame, ContextObject, EbpfVm, ExecutionMode},
    },
    solana_sdk_ids::{bpf_loader_upgradeable, native_loader},
    solana_svm_callback::InvokeContextCallback,
    solana_svm_feature_set::SVMFeatureSet,
    solana_svm_log_collector::LogCollector,
    solana_syscalls::{SyscallError, create_program_runtime_environment},
    solana_transaction_context::transaction::TransactionContext,
    std::{
        io::Write,
        panic::{AssertUnwindSafe, catch_unwind},
        sync::Arc,
    },
};

type Ctx = InvokeContext<'static, 'static>;

struct NoCallback;
impl InvokeContextCallback for NoCallback {}

/// Everything that is the same for every case: the loader with the syscalls, the feature set and
/// the budget it was made from.
struct Env {
    loader: ProgramRuntimeEnvironment,
    environments: ProgramRuntimeEnvironments,
    feature_set: SVMFeatureSet,
    budget: SVMTransactionExecutionBudget,
    sysvar_cache: SysvarCache,
}

fn env() -> Env {
    // Default features, plus SIMD-0219's virtual address space adjustments, which turn off the
    // stack frame gaps and the aligned memory mapping.
    let feature_set = SVMFeatureSet {
        virtual_address_space_adjustments: true,
        disable_sbpf_v0_execution: false,
        ..SVMFeatureSet::default()
    };
    assert!(!feature_set.disable_sbpf_v0_execution || feature_set.reenable_sbpf_v0_execution);
    let budget =
        SVMTransactionExecutionBudget::new_with_defaults(feature_set.raise_cpi_nesting_limit_to_8);
    let loader = create_program_runtime_environment(&feature_set, &budget, false, false).unwrap();
    let config = loader.get_config();
    assert_eq!(config.stack_frame_size, 4096);
    assert_eq!(config.max_call_depth, 64);
    assert!(!config.enable_stack_frame_gaps);
    assert!(!config.aligned_memory_mapping);
    assert!(config.enable_instruction_meter);
    assert!(config.enable_address_translation);
    assert!(config.enabled_sbpf_versions.contains(&SBPFVersion::V0));
    let environments = ProgramRuntimeEnvironments::new(loader.clone(), loader.clone());
    Env { loader, environments, feature_set, budget, sysvar_cache: SysvarCache::default() }
}

/// The memory of a case: read-only data (empty) at 0, the program at 2^32, then the stack, the
/// heap and the input.
#[derive(Clone)]
struct Region {
    start: u64,
    writable: bool,
    bytes: Vec<u8>,
}

#[derive(Clone)]
struct Case {
    prog: Vec<u8>,
    budget: u64,
    regs: [u64; 11],
    mem: Vec<Region>,
    funcs: Vec<(u32, u64)>,
}

/// Whether the error is the VM's own (raised by `throw_error!`, which writes the pc back), and
/// its code.
fn fault_code(e: &EbpfError) -> (String, bool) {
    let access = |t: &AccessType, addr: &u64, len: &u64| {
        format!("av{}:{addr}:{len}", if *t == AccessType::Store { "S" } else { "L" })
    };
    let code = match e {
        EbpfError::ExceededMaxInstructions => "0".into(),
        EbpfError::ExecutionOverrun => "1".into(),
        EbpfError::DivideByZero => "2".into(),
        EbpfError::InvalidInstruction => "3".into(),
        EbpfError::UnsupportedInstruction => "4".into(),
        EbpfError::CallDepthExceeded => "5".into(),
        EbpfError::CallOutsideTextSegment => "6".into(),
        EbpfError::AccessViolation(t, addr, len, _) => access(t, addr, len),
        EbpfError::StackAccessViolation(t, addr, len, _) => access(t, addr, len),
        EbpfError::SyscallError(err) => {
            let what = if let Some(s) = err.downcast_ref::<SyscallError>() {
                match s {
                    SyscallError::Abort => "abort".into(),
                    SyscallError::Panic(..) => "panic".into(),
                    SyscallError::InvalidString(..) => "utf8".into(),
                    SyscallError::CopyOverlapping => "overlap".into(),
                    SyscallError::TooManySlices => "slices".into(),
                    other => format!("other:{other:?}").replace(' ', "_"),
                }
            } else if let Some(i) = err.downcast_ref::<InstructionError>() {
                match i {
                    InstructionError::ComputationalBudgetExceeded => "budget".into(),
                    other => format!("other:{other:?}").replace(' ', "_"),
                }
            } else if let Some(m) = err.downcast_ref::<MemoryTranslationError>() {
                match m {
                    MemoryTranslationError::UnalignedPointer => "align".into(),
                    MemoryTranslationError::InvalidLength => "length".into(),
                }
            } else if let Some(v) = err.downcast_ref::<EbpfError>() {
                match v {
                    EbpfError::AccessViolation(t, addr, len, _) => access(t, addr, len),
                    EbpfError::StackAccessViolation(t, addr, len, _) => access(t, addr, len),
                    other => format!("other:{other:?}").replace(' ', "_"),
                }
            } else {
                format!("other:{err:?}").replace(' ', "_")
            };
            return (format!("s:{what}"), false);
        }
        other => format!("other:{other:?}").replace(' ', "_"),
    };
    (code, true)
}

/// FNV-1a over each region's bytes and then its length, as `difftest` and the runner compute it.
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

fn hex_bytes(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// The answer line, the logs, and the stack, heap and input after the run.
struct Run {
    line: String,
    logs: Vec<String>,
    after: Vec<Vec<u8>>,
}

/// Runs the VM on an `InvokeContext` whose memory context is already set. The executable was
/// made for the `'static` context type that the loader is typed with; like Agave's
/// `solana_program_runtime::vm::execute`, reintroduce the real lifetimes.
/// Time spent in `execute_program`, and the units it used, over all runs (for `time`).
static VM_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static VM_UNITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static VM_RUNS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn execute<'a, 'b, 'c>(
    executable: &'a Executable<Ctx>,
    invoke_context: &'a mut InvokeContext<'b, 'c>,
    regs: &[u64; 11],
    stack_len: usize,
) -> (u64, ProgramResult, u64, u64) {
    let executable = unsafe {
        std::mem::transmute::<&'a Executable<Ctx>, &'a Executable<InvokeContext<'b, 'c>>>(
            executable,
        )
    };
    let mut vm = EbpfVm::new(
        executable.get_loader().clone(),
        executable.get_sbpf_version(),
        invoke_context,
        stack_len,
    );
    vm.registers[..11].copy_from_slice(regs);
    let mut frames = vec![CallFrame::default(); executable.get_config().max_call_depth];
    // With AGAVE_JIT=1 the program runs as validators run it: compiled to x86 by Agave's JIT,
    // once per executable. The answer must be the interpreter's, to the unit and the byte.
    let mut mode = if jit() {
        if executable.get_compiled_program().is_none() {
            if let Err(e) = executable.jit_compile() {
                return (0, ProgramResult::Err(e), u64::MAX, u64::MAX);
            }
        }
        ExecutionMode::Jit
    } else {
        ExecutionMode::Interpreted
    };
    let start = std::time::Instant::now();
    let (count, result) = vm.execute_program(executable, &mut mode, &mut frames);
    let ns = start.elapsed().as_nanos() as u64;
    use std::sync::atomic::Ordering::Relaxed;
    VM_NS.fetch_add(ns, Relaxed);
    VM_UNITS.fetch_add(count, Relaxed);
    VM_RUNS.fetch_add(1, Relaxed);
    (count, result, vm.registers[11], vm.call_depth)
}

fn jit() -> bool {
    static JIT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *JIT.get_or_init(|| std::env::var("AGAVE_JIT").is_ok_and(|v| v == "1"))
}

fn run_case(env: &Env, c: &Case, v3: bool) -> Run {
    let rejected = || Run { line: "0 -".into(), logs: Vec::new(), after: Vec::new() };
    let (prog, mem) = (&c.prog, &c.mem);
    // `k` is the stack's region: after the program at 0 in version 3, and after the empty
    // read-only data at 0 and the program at 2^32 in version 0.
    let k = if v3 { 1 } else { 2 };
    if v3 {
        assert_eq!(mem.len(), 4);
        assert!(mem[0].start == ebpf::MM_RODATA_START && !mem[0].writable && mem[0].bytes == *prog);
    } else {
        assert_eq!(mem.len(), 5);
        assert!(mem[0].start == ebpf::MM_RODATA_START && !mem[0].writable && mem[0].bytes.is_empty());
        assert!(mem[1].start == ebpf::MM_BYTECODE_START && !mem[1].writable && mem[1].bytes == *prog);
    }
    assert!(mem[k].start == ebpf::MM_STACK_START && mem[k].writable);
    assert!(mem[k + 1].start == ebpf::MM_HEAP_START && mem[k + 1].writable);
    assert!(mem[k + 2].start == ebpf::MM_INPUT_START);

    let mut registry = FunctionRegistry::default();
    for (i, &(key, pc)) in c.funcs.iter().enumerate() {
        let name = if i == 0 { b"entrypoint".to_vec() } else { format!("f{pc}").into_bytes() };
        registry.register_function(key, name, pc as usize).unwrap();
    }
    let version = if v3 { SBPFVersion::V3 } else { SBPFVersion::V0 };
    let Ok(executable) =
        Executable::<Ctx>::from_text_bytes(prog, Arc::clone(&env.loader), version, registry)
    else {
        return rejected();
    };
    if executable.verify::<RequisiteVerifier>().is_err() {
        return rejected();
    }
    assert_eq!(executable.get_entrypoint_instruction_offset(), 0);
    // Version 3 calls never read the table of functions, so only version 0's is compared.
    if !v3 {
        let mut table: Vec<(u32, u64)> =
            executable.get_function_registry().iter().map(|(k, (_, pc))| (k, pc as u64)).collect();
        let mut ours = c.funcs.clone();
        table.sort();
        ours.sort();
        assert_eq!(table, ours);
    }
    let bytecode = executable.get_ro_region();
    let at = mem[k - 1].start;
    assert_eq!(bytecode.vm_addr_range(), at..at + prog.len() as u64);
    assert!(!bytecode.host_buffer().is_mutable());

    // One top-level instruction of a program owned by the upgradeable loader, so that
    // `get_check_aligned()` is true, as for every program but the deprecated loader's.
    let loader_key = bpf_loader_upgradeable::id();
    let program_key = Pubkey::new_from_array([7; 32]);
    let accounts = vec![
        (loader_key, AccountSharedData::new(0, 0, &native_loader::id())),
        (program_key, AccountSharedData::new(0, 0, &loader_key)),
    ];
    let mut transaction_context = TransactionContext::new(
        accounts,
        Rent::default(),
        env.budget.max_instruction_stack_depth,
        env.budget.max_instruction_trace_length,
        1,
    );
    let mut program_cache = ProgramCacheForTxBatch::default();
    let callback = NoCallback;
    let environment_config = EnvironmentConfig::new(
        Hash::default(),
        0,
        false,
        &callback,
        &env.feature_set,
        &env.environments,
        &env.sysvar_cache,
    );
    let log = LogCollector::new_ref();
    let budget = SVMTransactionExecutionBudget { compute_unit_limit: c.budget, ..env.budget };
    // Host buffers aligned to 16 bytes, so a VM address and its host address agree modulo 16.
    let mut host: Vec<AlignedMemory<{ ebpf::HOST_ALIGN }>> =
        mem[k..].iter().map(|r| AlignedMemory::from_slice(&r.bytes)).collect();

    let (count, result, pc, depth) = {
        let mut invoke_context = InvokeContext::new(
            &mut transaction_context,
            &mut program_cache,
            environment_config,
            Some(log.clone()),
            budget,
            SVMTransactionExecutionCost::default(),
        );
        invoke_context
            .transaction_context
            .configure_top_level_instruction_for_tests(1, vec![], vec![])
            .unwrap();
        // What `InvokeContext::push` does.
        invoke_context.transaction_context.push().unwrap();
        invoke_context.memory_contexts.push_placeholder();
        assert!(invoke_context.get_check_aligned());
        assert_eq!(invoke_context.get_remaining(), c.budget);

        let mut regions =
            if v3 { vec![bytecode] } else { vec![MemoryRegion::new_empty(mem[0].start), bytecode] };
        for (r, h) in mem[k..].iter().zip(host.iter_mut()) {
            regions.push(if r.writable {
                MemoryRegion::new(&mut *h, r.start)
            } else {
                MemoryRegion::new(&*h, r.start)
            });
        }
        let handler = invoke_context.transaction_context.access_violation_handler(
            env.feature_set.virtual_address_space_adjustments,
            env.feature_set.account_data_direct_mapping,
        );
        let mapping = unsafe {
            MemoryMapping::new_with_access_violation_handler(
                regions,
                executable.get_config(),
                executable.get_sbpf_version(),
                handler,
            )
        }
        .unwrap();
        // The mapping that the VM and the syscalls see.
        invoke_context
            .memory_contexts
            .set_memory_context_abi_v1(MemoryContext::new(
                BpfAllocator::new(mem[k + 1].bytes.len() as u64),
                Vec::new(),
                mapping,
            ))
            .unwrap();
        execute(&executable, &mut invoke_context, &c.regs, mem[k].bytes.len())
    };

    let logs = log.borrow().get_recorded_content().to_vec();
    let lead: Vec<&[u8]> = if v3 { vec![&prog[..]] } else { vec![&[][..], &prog[..]] };
    let after = hash(lead.into_iter().chain(host.iter().map(|m| m.as_slice())));
    let mut line = match result {
        ProgramResult::Ok(r0) => format!("1 E {r0} {count} - {depth} {after:x}"),
        ProgramResult::Err(e) => {
            let (code, own) = fault_code(&e);
            let pc = if own { pc.to_string() } else { "-".to_string() };
            format!("1 F {code} {count} {pc} {depth} {after:x}")
        }
    };
    if !logs.is_empty() {
        line.push_str(" L ");
        line.push_str(&logs.iter().map(|m| hex_bytes(m.as_bytes())).collect::<Vec<_>>().join(","));
    }
    Run { line, logs, after: host.iter().map(|m| m.as_slice().to_vec()).collect() }
}

fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// The load line of an executable, as the runner prints it.
fn load_line(exe: &Executable<Ctx>) -> String {
    let ro = exe.get_ro_section();
    let (text, text_bytes) = exe.get_text_bytes();
    let mut funcs: Vec<(u32, u64)> =
        exe.get_function_registry().iter().map(|(k, (_, pc))| (k, pc as u64)).collect();
    funcs.sort();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (k, pc) in &funcs {
        h = fnv(h, &k.to_le_bytes());
        h = fnv(h, &pc.to_le_bytes());
    }
    let verified = exe.verify::<RequisiteVerifier>().is_ok();
    format!(
        "1 {:x} {} {:x} {:x} {} {} {} {:x} {}",
        exe.get_ro_region().vm_addr_range().start,
        ro.len(),
        fnv(0xcbf2_9ce4_8422_2325, ro),
        text,
        text_bytes.len(),
        exe.get_entrypoint_instruction_offset(),
        funcs.len(),
        h,
        verified as u8
    )
}

fn load_elf(env: &Env, elf: &[u8]) -> Result<Executable<Ctx>, String> {
    Executable::<Ctx>::load(elf, Arc::clone(&env.loader)).map_err(|e| format!("{e:?}"))
}

fn guarded<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default()
            .replace(char::is_whitespace, "_")
    })
}

/// Runs a loaded program as Agave would, with this budget, heap size and input.
fn run_loaded(
    env: &Env,
    exe: &Executable<Ctx>,
    budget_units: u64,
    heap_len: usize,
    input: &[u8],
    show: bool,
) -> String {
    let loader_key = bpf_loader_upgradeable::id();
    let program_key = Pubkey::new_from_array([7; 32]);
    let accounts = vec![
        (loader_key, AccountSharedData::new(0, 0, &native_loader::id())),
        (program_key, AccountSharedData::new(0, 0, &loader_key)),
    ];
    let mut transaction_context = TransactionContext::new(
        accounts,
        Rent::default(),
        env.budget.max_instruction_stack_depth,
        env.budget.max_instruction_trace_length,
        1,
    );
    let mut program_cache = ProgramCacheForTxBatch::default();
    let callback = NoCallback;
    let environment_config = EnvironmentConfig::new(
        Hash::default(),
        0,
        false,
        &callback,
        &env.feature_set,
        &env.environments,
        &env.sysvar_cache,
    );
    let log = LogCollector::new_ref();
    let budget = SVMTransactionExecutionBudget { compute_unit_limit: budget_units, ..env.budget };
    let stack_len = exe.get_config().stack_size();
    assert_eq!(stack_len, 4096 * 64);
    let mut host: Vec<AlignedMemory<{ ebpf::HOST_ALIGN }>> = vec![
        AlignedMemory::from_slice(&vec![0u8; stack_len]),
        AlignedMemory::from_slice(&vec![0u8; heap_len]),
        AlignedMemory::from_slice(input),
    ];
    let mut regs = [0u64; 11];
    regs[1] = ebpf::MM_INPUT_START;
    regs[10] = ebpf::MM_STACK_START + 4096;

    let (count, result, pc, depth) = {
        let mut invoke_context = InvokeContext::new(
            &mut transaction_context,
            &mut program_cache,
            environment_config,
            Some(log.clone()),
            budget,
            SVMTransactionExecutionCost::default(),
        );
        invoke_context
            .transaction_context
            .configure_top_level_instruction_for_tests(1, vec![], vec![])
            .unwrap();
        invoke_context.transaction_context.push().unwrap();
        invoke_context.memory_contexts.push_placeholder();
        assert!(invoke_context.get_check_aligned());
        let starts = [ebpf::MM_STACK_START, ebpf::MM_HEAP_START, ebpf::MM_INPUT_START];
        let mut regions = vec![exe.get_ro_region()];
        for (start, h) in starts.iter().zip(host.iter_mut()) {
            regions.push(MemoryRegion::new(&mut *h, *start));
        }
        let handler = invoke_context.transaction_context.access_violation_handler(
            env.feature_set.virtual_address_space_adjustments,
            env.feature_set.account_data_direct_mapping,
        );
        let mapping = unsafe {
            MemoryMapping::new_with_access_violation_handler(
                regions,
                exe.get_config(),
                exe.get_sbpf_version(),
                handler,
            )
        }
        .unwrap();
        invoke_context
            .memory_contexts
            .set_memory_context_abi_v1(MemoryContext::new(
                BpfAllocator::new(heap_len as u64),
                Vec::new(),
                mapping,
            ))
            .unwrap();
        execute(exe, &mut invoke_context, &regs, stack_len)
    };

    let logs = log.borrow().get_recorded_content().to_vec();
    let after = hash(std::iter::once(exe.get_ro_section()).chain(host.iter().map(|m| m.as_slice())));
    let mut line = match result {
        ProgramResult::Ok(r0) => format!("1 E {r0} {count} - {depth} {after:x}"),
        ProgramResult::Err(e) => {
            let (code, own) = fault_code(&e);
            let pc = if own { pc.to_string() } else { "-".to_string() };
            format!("1 F {code} {count} {pc} {depth} {after:x}")
        }
    };
    if !logs.is_empty() {
        line.push_str(" L ");
        line.push_str(&logs.iter().map(|m| hex_bytes(m.as_bytes())).collect::<Vec<_>>().join(","));
    }
    if show {
        line.push_str("\nM ");
        line.push_str(&hex_bytes(host[2].as_slice()));
    }
    line
}

fn run_guarded(env: &Env, c: &Case, v3: bool) -> Run {
    match catch_unwind(AssertUnwindSafe(|| run_case(env, c, v3))) {
        Ok(run) => run,
        Err(e) => {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            Run {
                line: format!("1 PANIC {}", msg.replace(char::is_whitespace, "_")),
                logs: Vec::new(),
                after: Vec::new(),
            }
        }
    }
}

fn u64_at(b: &[u8], at: &mut usize) -> u64 {
    let v = u64::from_le_bytes(b[*at..*at + 8].try_into().unwrap());
    *at += 8;
    v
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

// ---------------------------------------------------------------------------------------------
// Hand-made cases that call syscalls.

const SYSCALL_NAMES: [&str; 11] = [
    "abort",
    "sol_panic_",
    "sol_log_",
    "sol_log_64_",
    "sol_log_compute_units_",
    "sol_log_pubkey",
    "sol_memcpy_",
    "sol_memmove_",
    "sol_memset_",
    "sol_memcmp_",
    "sol_sha256",
];

fn key(name: &str) -> u32 {
    ebpf::hash_symbol_name(name.as_bytes())
}

#[derive(Default)]
struct Asm(Vec<[u8; 8]>);

impl Asm {
    fn slot(&mut self, opc: u8, dst: u8, src: u8, off: i16, imm: u32) -> &mut Self {
        let i = imm.to_le_bytes();
        let o = off.to_le_bytes();
        self.0.push([opc, dst | (src << 4), o[0], o[1], i[0], i[1], i[2], i[3]]);
        self
    }
    fn lddw(&mut self, dst: u8, v: u64) -> &mut Self {
        self.slot(0x18, dst, 0, 0, v as u32).slot(0, 0, 0, 0, (v >> 32) as u32)
    }
    fn mov(&mut self, dst: u8, imm: i32) -> &mut Self {
        self.slot(0xb7, dst, 0, 0, imm as u32)
    }
    fn call(&mut self, name: &str) -> &mut Self {
        self.slot(0x85, 0, 0, 0, key(name))
    }
    fn call_key(&mut self, k: u32) -> &mut Self {
        self.slot(0x85, 0, 0, 0, k)
    }
    fn exit(&mut self) -> &mut Self {
        self.slot(0x95, 0, 0, 0, 0)
    }
    fn bytes(&self) -> Vec<u8> {
        self.0.concat()
    }
}

const STACK: u64 = ebpf::MM_STACK_START;
const HEAP: u64 = ebpf::MM_HEAP_START;
const INPUT: u64 = ebpf::MM_INPUT_START;
const BYTECODE: u64 = ebpf::MM_BYTECODE_START;

/// "hello abc" at 0, the bytes ff fe (not UTF-8) at 9, the bytes 1..=32 (a pubkey) at 11.
fn demo_input() -> Vec<u8> {
    let mut v = b"hello abc".to_vec();
    v.extend_from_slice(&[0xff, 0xfe]);
    v.extend(1..=32u8);
    v
}

fn demo_case(prog: &Asm, budget: u64, heap: Vec<u8>, input_writable: bool) -> Case {
    let prog = prog.bytes();
    let mut regs = [0u64; 11];
    regs[10] = STACK + 4096;
    Case {
        prog: prog.clone(),
        budget,
        regs,
        mem: vec![
            Region { start: ebpf::MM_RODATA_START, writable: false, bytes: Vec::new() },
            Region { start: BYTECODE, writable: false, bytes: prog },
            Region { start: STACK, writable: true, bytes: vec![0; 4096] },
            Region { start: HEAP, writable: true, bytes: heap },
            Region { start: INPUT, writable: input_writable, bytes: demo_input() },
        ],
        funcs: vec![(key("entrypoint"), 0)],
    }
}

fn words(ws: &[u64], len: usize) -> Vec<u8> {
    let mut v: Vec<u8> = ws.iter().flat_map(|w| w.to_le_bytes()).collect();
    v.resize(len, 0);
    v
}

type Check = Box<dyn Fn(&Run) -> bool>;

fn demos() -> Vec<(&'static str, Case, String, Check)> {
    let none: fn() -> Check = || Box::new(|_| true);
    let z = || vec![0u8; 64];
    let mut out: Vec<(&'static str, Case, String, Check)> = Vec::new();

    let mut p = Asm::default();
    p.lddw(1, INPUT).mov(2, 5).call("sol_log_").exit();
    out.push((
        "log_hello",
        demo_case(&p, 1000, z(), true),
        "1 E 0 104 - 0".into(),
        Box::new(|r| r.logs == ["Program log: hello"]),
    ));

    let mut p = Asm::default();
    p.mov(1, 1).mov(2, 2).mov(3, 3).mov(4, 4).mov(5, 5).call("sol_log_64_").exit();
    out.push((
        "log_64",
        demo_case(&p, 1000, z(), true),
        "1 E 0 107 - 0".into(),
        Box::new(|r| r.logs == ["Program log: 0x1, 0x2, 0x3, 0x4, 0x5"]),
    ));

    let mut p = Asm::default();
    p.call("sol_log_compute_units_").exit();
    out.push((
        "log_compute_units",
        demo_case(&p, 1000, z(), true),
        "1 E 0 102 - 0".into(),
        Box::new(|r| r.logs == ["Program consumption: 899 units remaining"]),
    ));

    let mut p = Asm::default();
    p.lddw(1, HEAP).lddw(2, INPUT).mov(3, 11).call("sol_memcpy_").exit();
    out.push((
        "memcpy",
        demo_case(&p, 1000, z(), true),
        "1 E 0 15 - 0".into(),
        Box::new(|r| r.after[1][..11] == demo_input()[..11] && r.logs.is_empty()),
    ));

    let mut p = Asm::default();
    p.lddw(1, HEAP + 4).lddw(2, HEAP).mov(3, 8).call("sol_memcpy_").exit();
    out.push(("memcpy_overlap", demo_case(&p, 1000, z(), true), "1 F s:overlap 14 - 0".into(), none()));

    let mut p = Asm::default();
    p.lddw(1, HEAP + 4).lddw(2, HEAP).mov(3, 8).call("sol_memmove_").exit();
    out.push((
        "memmove_overlap",
        demo_case(&p, 1000, (0..64u8).collect(), true),
        "1 E 0 15 - 0".into(),
        Box::new(|r| r.after[1][4..12] == [0, 1, 2, 3, 4, 5, 6, 7]),
    ));

    let mut p = Asm::default();
    p.lddw(1, HEAP).mov(2, 0xab).mov(3, 32).call("sol_memset_").exit();
    out.push((
        "memset",
        demo_case(&p, 1000, z(), true),
        "1 E 0 15 - 0".into(),
        Box::new(|r| r.after[1][..32].iter().all(|&b| b == 0xab) && r.after[1][32] == 0),
    ));

    let mut p = Asm::default();
    p.lddw(1, STACK).mov(2, 0x11).mov(3, 4096).call("sol_memset_").exit();
    out.push((
        "memset_4096_costs_16",
        demo_case(&p, 1000, z(), true),
        "1 E 0 21 - 0".into(),
        Box::new(|r| r.after[0].iter().all(|&b| b == 0x11)),
    ));

    let mut p = Asm::default();
    p.lddw(1, INPUT).lddw(2, INPUT + 6).mov(3, 3).lddw(4, HEAP + 8).call("sol_memcmp_").exit();
    out.push((
        "memcmp",
        demo_case(&p, 1000, z(), true),
        "1 E 0 16 - 0".into(),
        Box::new(|r| r.after[1][8..12] == 7i32.to_le_bytes()),
    ));

    let mut p = Asm::default();
    p.lddw(1, INPUT).lddw(2, INPUT + 6).mov(3, 3).lddw(4, HEAP + 9).call("sol_memcmp_").exit();
    out.push(("memcmp_unaligned_result", demo_case(&p, 1000, z(), true), "1 F s:align 15 - 0".into(), none()));

    let mut p = Asm::default();
    p.lddw(1, INPUT).lddw(2, INPUT + 6).mov(3, 0).lddw(4, HEAP + 8).call("sol_memcmp_").exit();
    out.push((
        "memcmp_n0",
        demo_case(&p, 1000, words(&[0, u64::MAX], 64), true),
        "1 E 0 16 - 0".into(),
        Box::new(|r| r.after[1][8..12] == [0, 0, 0, 0] && r.after[1][12..16] == [0xff; 4]),
    ));

    let mut p = Asm::default();
    p.lddw(1, HEAP).mov(2, 1).lddw(3, HEAP + 16).call("sol_sha256").exit();
    out.push((
        "sha256_abc",
        demo_case(&p, 1000, words(&[INPUT + 6, 3], 64), true),
        "1 E 0 100 - 0".into(),
        Box::new(|r| r.after[1][16..48] == solana_sha256_hasher::hash(b"abc").to_bytes()),
    ));

    let mut p = Asm::default();
    p.lddw(1, HEAP).mov(2, 2).lddw(3, HEAP + 32).call("sol_sha256").exit();
    out.push((
        "sha256_two_slices",
        demo_case(&p, 1000, words(&[INPUT, 5, INPUT + 6, 3], 64), true),
        "1 E 0 110 - 0".into(),
        Box::new(|r| r.after[1][32..64] == solana_sha256_hasher::hash(b"helloabc").to_bytes()),
    ));

    let mut p = Asm::default();
    p.lddw(1, HEAP).mov(2, 20001).lddw(3, HEAP + 16).call("sol_sha256").exit();
    out.push((
        "sha256_too_many_slices",
        demo_case(&p, 1000, z(), true),
        "1 F s:slices 4 - 0".into(),
        Box::new(|r| {
            r.logs == ["Sha256 Hashing 20001 sequences in one syscall is over the limit 20000"]
        }),
    ));

    let mut p = Asm::default();
    p.lddw(1, HEAP).mov(2, 1).lddw(3, BYTECODE).call("sol_sha256").exit();
    out.push((
        "sha256_result_readonly",
        demo_case(&p, 1000, words(&[INPUT + 6, 3], 64), true),
        format!("1 F s:avS:{BYTECODE}:32 89 - 0"),
        none(),
    ));

    let mut p = Asm::default();
    p.call("abort").exit();
    out.push(("abort", demo_case(&p, 1000, z(), true), "1 F s:abort 1 - 0".into(), none()));

    let mut p = Asm::default();
    p.lddw(1, INPUT).mov(2, 5).mov(3, 42).mov(4, 7).call("sol_panic_").exit();
    out.push(("panic", demo_case(&p, 1000, z(), true), "1 F s:panic 10 - 0".into(), none()));

    let mut p = Asm::default();
    p.lddw(1, INPUT + 9).mov(2, 2).call("sol_log_").exit();
    out.push(("log_not_utf8", demo_case(&p, 1000, z(), true), "1 F s:utf8 103 - 0".into(), none()));

    let mut p = Asm::default();
    p.lddw(1, INPUT + 40).mov(2, 10).call("sol_log_").exit();
    out.push((
        "log_out_of_bounds",
        demo_case(&p, 1000, z(), true),
        format!("1 F s:avL:{}:10 103 - 0", INPUT + 40),
        none(),
    ));

    let mut p = Asm::default();
    p.lddw(1, INPUT).mov(2, 5).call("sol_log_").exit();
    out.push((
        "log_over_budget",
        demo_case(&p, 50, z(), true),
        "1 F s:budget 50 - 0".into(),
        Box::new(|r| r.logs.is_empty()),
    ));

    let mut p = Asm::default();
    p.lddw(1, 0).mov(2, 0).call("sol_log_").exit();
    out.push((
        "log_empty_at_0",
        demo_case(&p, 1000, z(), true),
        "1 E 0 104 - 0".into(),
        Box::new(|r| r.logs == ["Program log: "]),
    ));

    let mut p = Asm::default();
    p.lddw(1, INPUT + 11).call("sol_log_pubkey").exit();
    out.push((
        "log_pubkey",
        demo_case(&p, 1000, z(), true),
        "1 E 0 103 - 0".into(),
        Box::new(|r| {
            let pk = Pubkey::new_from_array(std::array::from_fn(|i| i as u8 + 1));
            r.logs == [format!("Program log: {pk}")]
        }),
    ));

    let mut p = Asm::default();
    p.lddw(1, INPUT).mov(2, 0).mov(3, 4).call("sol_memset_").exit();
    out.push((
        "memset_readonly_input",
        demo_case(&p, 1000, z(), false),
        format!("1 F s:avS:{INPUT}:4 14 - 0"),
        none(),
    ));

    let mut p = Asm::default();
    p.lddw(1, BYTECODE).lddw(2, INPUT).mov(3, 4).call("sol_memcpy_").exit();
    out.push((
        "memcpy_into_program",
        demo_case(&p, 1000, z(), true),
        format!("1 F s:avS:{BYTECODE}:4 14 - 0"),
        none(),
    ));

    let mut p = Asm::default();
    p.lddw(1, 0).lddw(2, 0).mov(3, 0).call("sol_memcpy_").exit();
    out.push(("memcpy_n0_unmapped", demo_case(&p, 1000, z(), true), "1 E 0 15 - 0".into(), none()));

    // A syscall inside a function: slot 2 is a function keyed by the hash of its slot.
    let f = ebpf::hash_symbol_name(&2usize.to_le_bytes());
    let mut p = Asm::default();
    p.call_key(f).exit().call("abort").exit();
    let mut c = demo_case(&p, 1000, z(), true);
    c.funcs.push((f, 2));
    out.push(("abort_in_function", c, "1 F s:abort 2 - 1".into(), none()));

    // The instruction meter after a syscall: 3 instructions + 100 leave 2 of 105, so the
    // third instruction after the syscall (the exit, at slot 6) runs out.
    let mut p = Asm::default();
    p.lddw(1, INPUT).mov(2, 5).call("sol_log_").mov(0, 1).mov(0, 2).exit();
    out.push((
        "meter_after_syscall",
        demo_case(&p, 105, z(), true),
        "1 F 0 105 6 0".into(),
        Box::new(|r| r.logs == ["Program log: hello"]),
    ));

    let mut p = Asm::default();
    p.lddw(1, INPUT).mov(2, 5).call("sol_log_").mov(0, 1).exit();
    out.push((
        "meter_exact_after_syscall",
        demo_case(&p, 105, z(), true),
        "1 E 1 105 - 0".into(),
        none(),
    ));

    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let env = env();
    match args.get(1).map(String::as_str) {
        Some("syscalls") => {
            for name in SYSCALL_NAMES {
                println!("{name} {}", key(name));
            }
            println!("-- registered in the loader:");
            let mut all: Vec<(String, u32)> = env
                .loader
                .get_function_registry()
                .iter()
                .map(|(k, (name, _))| (String::from_utf8_lossy(name).into_owned(), k))
                .collect();
            all.sort();
            for (name, k) in all {
                println!("{k} {name}");
            }
        }
        Some("make-demo") => {
            let mut bin = Vec::new();
            let mut bad = 0;
            for (name, case, expect, check) in demos() {
                write_case(&mut bin, &case);
                let run = run_guarded(&env, &case, false);
                let ok = run.line.starts_with(&format!("{expect} ")) && check(&run);
                if !ok {
                    bad += 1;
                }
                println!("{} {name}: {}", if ok { "ok " } else { "BAD" }, run.line);
                for l in &run.logs {
                    println!("      log {l:?}");
                }
                if !ok {
                    println!("      expected `{expect} ...`");
                    if let Some(heap) = run.after.get(1) {
                        println!("      heap {}", hex_bytes(heap));
                    }
                }
            }
            std::fs::write(&args[2], bin).unwrap();
            println!("{bad} unexpected");
        }
        Some("syscallify") => {
            // `syscallify in.bin out.bin seed all|core`: turn most `call imm` slots of the cases
            // into calls of syscalls (all the loader's, or the 11 of SYSCALL_NAMES), to exercise
            // the syscalls on random arguments.
            let mut seed: u64 = args[4].parse().unwrap();
            let mut next = move || {
                seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut z = seed;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                z ^ (z >> 31)
            };
            let keys: Vec<u32> = if args[5] == "all" {
                env.loader.get_function_registry().iter().map(|(k, _)| k).collect()
            } else {
                SYSCALL_NAMES.iter().map(|n| key(n)).collect()
            };
            let mut bin = Vec::new();
            for mut c in cases(&std::fs::read(&args[2]).unwrap()) {
                for s in c.prog.chunks_exact_mut(8) {
                    if s[0] == 0x85 && next() % 100 < 80 {
                        let k = keys[(next() % keys.len() as u64) as usize];
                        s[4..8].copy_from_slice(&k.to_le_bytes());
                    }
                }
                c.mem[1].bytes = c.prog.clone();
                write_case(&mut bin, &c);
            }
            std::fs::write(&args[3], bin).unwrap();
        }
        Some("load") => {
            let bytes = std::fs::read(&args[2]).unwrap();
            let stdout = std::io::stdout();
            let mut out = std::io::BufWriter::new(stdout.lock());
            let mut at = 0;
            while at < bytes.len() {
                let len = u64_at(&bytes, &mut at) as usize;
                let elf = &bytes[at..at + len];
                at += len;
                let line = match guarded(|| load_elf(&env, elf).map(|exe| load_line(&exe))) {
                    Ok(Ok(line)) => line,
                    Ok(Err(why)) => format!("0 - # {why}"),
                    Err(panic) => format!("PANIC {panic}"),
                };
                writeln!(out, "{line}").unwrap();
            }
        }
        Some(mode @ ("exec" | "show" | "time")) => {
            let show = mode == "show";
            let time = mode == "time";
            let elf = std::fs::read(&args[2]).unwrap();
            let bytes = std::fs::read(&args[3]).unwrap();
            let stdout = std::io::stdout();
            let mut out = std::io::BufWriter::new(stdout.lock());
            let exe = load_elf(&env, &elf);
            let verified = match &exe {
                Ok(exe) => {
                    if !time {
                        writeln!(out, "{}", load_line(exe)).unwrap();
                    }
                    exe.verify::<RequisiteVerifier>().is_ok()
                }
                Err(why) => {
                    writeln!(out, "0 - # {why}").unwrap();
                    false
                }
            };
            let mut at = 0;
            while at < bytes.len() {
                let budget = u64_at(&bytes, &mut at);
                let heap = u64_at(&bytes, &mut at) as usize;
                let len = u64_at(&bytes, &mut at) as usize;
                let input = &bytes[at..at + len];
                at += len;
                let line = match (&exe, verified) {
                    (Ok(exe), true) => match guarded(|| run_loaded(&env, exe, budget, heap, input, show)) {
                        Ok(line) => line,
                        Err(panic) => format!("1 PANIC {panic}"),
                    },
                    _ => "0 -".to_string(),
                };
                if !time {
                    writeln!(out, "{line}").unwrap();
                }
            }
            if time {
                use std::sync::atomic::Ordering::Relaxed;
                let (r, u, n) = (VM_RUNS.load(Relaxed), VM_UNITS.load(Relaxed), VM_NS.load(Relaxed));
                writeln!(out, "runs {r} units {u} ns {n}").unwrap();
            }
        }
        Some(first) => {
            let v3 = first == "v3";
            let path = if v3 { &args[2] } else { &args[1] };
            let all = cases(&std::fs::read(path).unwrap());
            let stdout = std::io::stdout();
            let mut out = std::io::BufWriter::new(stdout.lock());
            for c in &all {
                writeln!(out, "{}", run_guarded(&env, c, v3).line).unwrap();
            }
            // With AGAVE_TIME=1, also the time spent inside `execute_program` (as `time` prints it).
            if std::env::var("AGAVE_TIME").is_ok_and(|v| v == "1") {
                use std::sync::atomic::Ordering::Relaxed;
                let (r, u, n) = (VM_RUNS.load(Relaxed), VM_UNITS.load(Relaxed), VM_NS.load(Relaxed));
                writeln!(out, "runs {r} units {u} ns {n}").unwrap();
            }
        }
        None => panic!("usage: agave-run cases.bin | make-demo out.bin | syscalls"),
    }
}
