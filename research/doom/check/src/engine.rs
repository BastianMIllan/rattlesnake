//! Solana's own engine, solana-sbpf 0.32.0, for the same carts as `host`: its loader, its verifier, its interpreter and its JIT compiler.
use host::{INPUT, PIECE, RAM, STACK};
use solana_sbpf::{ebpf, elf::Executable, error::{EbpfError, ProgramResult}, memory_region::{AccessType, MemoryMapping, MemoryRegion}, program::{BuiltinProgram, SBPFVersion}, verifier::RequisiteVerifier, vm::{CallFrame, Config, ContextObject, EbpfVm, ExecutionMode}};
use std::sync::Arc;

pub struct Meter { left: u64, map: MemoryMapping }
impl ContextObject for Meter {
    fn consume(&mut self, n: u64) { self.left = self.left.saturating_sub(n); }
    fn get_remaining(&self) -> u64 { self.left }
    fn active_mapping(&mut self) -> &mut MemoryMapping { &mut self.map }
}
/// The budget that `host` gives to a picture.
pub const BUDGET: u64 = 1 << 40;

/// How Agave 4.5.1 sets the engine up (solana-syscalls, create_program_runtime_environment), and as strict as for a new program
/// (solana-program-runtime, morph_into_deployment_environment): broken files refused, version 3 only. On top of that unknown syscalls are
/// refused by the verifier already. No syscall is registered, so a cart that calls one doesn't load.
pub fn config() -> Config {
    #[allow(unused_mut)]
    let mut c = Config { max_call_depth: 64, stack_frame_size: 4096, instruction_meter_checkpoint_distance: 10000, enable_symbol_and_section_labels: false,
        reject_broken_elfs: true, reject_unregistered_static_syscalls: true, noop_instruction_rate: 256, aligned_memory_mapping: false,
        enabled_sbpf_versions: SBPFVersion::V3..=SBPFVersion::V3, ..Config::default() };
    #[cfg(feature = "jit")] { c.sanitize_user_provided_values = true; }
    c
}

/// The program file: an ELF header, two program headers, the read-only data, the code. Nothing else.
pub fn elf(rodata: &[u8], text: &[u8], entry: u64) -> Result<Vec<u8>, String> {
    if rodata.len() % 8 != 0 { return Err(format!("the read-only data has {} bytes, Solana's loader wants a multiple of 8", rodata.len())); }
    if text.is_empty() || text.len() % 8 != 0 { return Err(format!("the code has {} bytes", text.len())); }
    let mut o = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut p = |n: u64, len: usize| o.extend_from_slice(&n.to_le_bytes()[..len]);
    p(3, 2); p(247, 2); p(1, 4); p(host::TEXT + entry * 8, 8); p(64, 8); p(0, 8);        // shared object, machine 247 (EM_BPF; the strict loader refuses 263, EM_SBPF), version 1, entry, program headers at 64, no section headers
    p(3, 4); p(64, 2); p(56, 2); p(2, 2); p(64, 2); p(0, 2); p(0, 2);                      // e_flags 3 is sBPF v3
    let at = 64 + 2 * 56;
    for (flags, off, addr, len) in [(4, at, 0, rodata.len()), (1, at + rodata.len(), host::TEXT, text.len())] {
        p(1, 4); p(flags, 4); p(off as u64, 8); p(addr, 8); p(addr, 8); p(len as u64, 8); p(len as u64, 8); p(8, 8);
    }
    o.extend(rodata); o.extend(text); Ok(o)
}

/// How a picture ended, in the same words for both engines.
#[derive(Clone, PartialEq, Debug)]
pub struct End { pub how: String, pub used: u64 }

pub struct Solana {
    exe: Executable<Meter>, loader: Arc<BuiltinProgram<Meter>>, frames: Vec<CallFrame>, jit: bool,
    /// Account 0 with its header and the 10240 spare bytes, exactly the region that `host` has.
    pub account: Vec<u8>, pub stack: Vec<u8>, levels: Arc<Vec<(u64, Vec<u8>)>>, at: u64, ins: Vec<u8>, pub used: u64,
}
// SAFETY: the raw pointers of the engine only point into the value itself while a picture runs.
unsafe impl Send for Solana {}

/// The accounts with the level data and the address behind them.
pub fn levels(ram_len: usize, wad: &[u8]) -> (Arc<Vec<(u64, Vec<u8>)>>, u64) {
    let mut at = INPUT + host::account(Some(0), 1, true, &[], ram_len).len() as u64; let mut v = vec![];
    for (i, p) in wad.chunks(PIECE).enumerate() { let b = host::account(None, i as u8 + 2, false, p, p.len()); let n = b.len() as u64; v.push((at, b)); at += n; }
    (Arc::new(v), at)
}

impl Solana {
    pub fn new(so: &[u8], ram: &[u8], ram_len: usize, levels: (Arc<Vec<(u64, Vec<u8>)>>, u64), jit: bool) -> Result<Solana, String> {
        let loader = Arc::new(BuiltinProgram::new_loader(config()));
        let exe = Executable::<Meter>::from_elf(so, loader.clone()).map_err(|e| format!("Solana's loader: {e}"))?;
        exe.verify::<RequisiteVerifier>().map_err(|e| format!("Solana's verifier: {e}"))?;
        #[cfg(feature = "jit")] if jit { exe.jit_compile().map_err(|e| format!("Solana's JIT: {e}"))?; }
        let account = host::account(Some(1 + levels.0.len() as u64), 1, true, ram, ram_len);
        Ok(Solana { exe, loader, frames: vec![CallFrame::default(); 64], jit, account, stack: vec![0; 64 * 4096], levels: levels.0, at: levels.1, ins: vec![], used: 0 })
    }
    pub fn rodata(&self) -> &[u8] { self.exe.get_ro_section() }
    pub fn text(&self) -> &[u8] { self.exe.get_text_bytes().1 }
    #[allow(dead_code)]
    pub fn ram(&self) -> &[u8] { &self.account[RAM..] }
    /// One picture; `drive` runs the VM that stands ready with the registers and the memory of the call.
    pub fn with(&mut self, tic: u32, keys: &[(u8, u8)], drive: impl FnOnce(&mut EbpfVm<Meter>, &Executable<Meter>, &mut [CallFrame], ExecutionMode) -> (u64, ProgramResult)) -> End {
        self.ins = host::instruction(tic, keys); self.stack.fill(0);
        let mut r: Vec<MemoryRegion> = self.exe.get_ro_regions().into();
        r.push(MemoryRegion::new(&raw mut self.stack[..], STACK)); r.push(MemoryRegion::new_empty(ebpf::MM_HEAP_START)); r.push(MemoryRegion::new(&raw mut self.account[..], INPUT));
        for l in self.levels.iter() { r.push(MemoryRegion::new(&raw const l.1[..], l.0)); } r.push(MemoryRegion::new(&raw const self.ins[..], self.at));
        let v = self.exe.get_sbpf_version();
        // SAFETY: every region points to bytes of `self`, which nobody else touches before the VM is gone.
        let map = match unsafe { MemoryMapping::from_regions(r, self.exe.get_config(), v) } { Ok(m) => m, Err(e) => return End { how: format!("no memory: {e}"), used: 0 } };
        let mut meter = Meter { left: BUDGET, map }; let mut vm = EbpfVm::new(self.loader.clone(), v, &mut meter, self.stack.len());
        vm.registers[1] = INPUT; vm.registers[2] = self.at + 8;
        let (used, result) = drive(&mut vm, &self.exe, &mut self.frames, if self.jit { ExecutionMode::Jit } else { ExecutionMode::Interpreted }); let (pc, depth) = (vm.registers[11], vm.call_depth); drop(vm); self.used += used;
        End { how: match result { ProgramResult::Ok(r0) => format!("returned {r0}"), ProgramResult::Err(e) => format!("{} at instruction {pc}, {depth} calls deep", fault(&e)) }, used }
    }
    pub fn picture(&mut self, tic: u32, keys: &[(u8, u8)]) -> End { self.with(tic, keys, |vm, exe, frames, mut mode| vm.execute_program(exe, &mut mode, frames)) }
}
fn fault(e: &EbpfError) -> String {
    match e {
        EbpfError::ExceededMaxInstructions => "out of budget".into(), EbpfError::ExecutionOverrun => "ran past the end".into(), EbpfError::DivideByZero => "division by zero".into(),
        EbpfError::InvalidInstruction => "invalid instruction".into(), EbpfError::UnsupportedInstruction => "unsupported instruction".into(), EbpfError::CallDepthExceeded => "too many calls".into(),
        EbpfError::CallOutsideTextSegment => "call outside of the code".into(),
        EbpfError::AccessViolation(k, a, n, _) | EbpfError::StackAccessViolation(k, a, n, _) => format!("{} of {n} bytes at {a:#x} refused", if matches!(k, AccessType::Store) { "store" } else { "load" }),
        e => format!("{e}"),
    }
}
