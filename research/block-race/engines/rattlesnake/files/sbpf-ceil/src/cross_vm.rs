//! THROWAWAY prototype support (unproved) for RSX_CROSS: a VM that is set up in place
use super::*;
use std::mem::MaybeUninit;

/// Does not compile when the VM gets a new field: `new_in` has to write it.
#[allow(dead_code)]
#[cfg(not(feature = "debugger"))]
fn all_fields<C: ContextObject>(vm: &EbpfVm<'_, C>) {
    let EbpfVm {
        host_stack_pointer: _,
        call_depth: _,
        context_object_pointer: _,
        context_object_lifetime: _,
        previous_instruction_meter: _,
        due_insn_count: _,
        stopwatch_numerator: _,
        stopwatch_denominator: _,
        registers: _,
        program_result: _,
        memory_mapping: _,
        loader: _,
        register_trace: _,
        tlb_gen: _,
        tlb: _,
        tlb2: _,
        stack_delta: _,
        max_fp: _,
        kind: _,
        memlim: _,
        fast: _,
    } = vm;
}

impl<C: ContextObject> EbpfVm<'_, C> {
    /// `EbpfVm::new`, field by field into `slot`. The loader's reference count stays as it is, so the VM must never be dropped, and
    /// `loader` has to outlive it. The caller takes `register_trace` after the run.
    ///
    /// # Safety
    ///
    /// `context` and `mapping` must be valid for the whole use of the VM, and `mapping` is what `context.active_mapping_ptr()` returns.
    #[inline(always)]
    pub unsafe fn new_in<'s>(
        slot: *mut MaybeUninit<Self>,
        loader: &Arc<BuiltinProgram<C>>,
        sbpf_version: SBPFVersion,
        context: ptr::NonNull<C>,
        mapping: ptr::NonNull<MemoryMapping>,
        stack_len: usize,
    ) -> &'s mut Self {
        let p: *mut Self = slot.cast();
        (&raw mut (*p).host_stack_pointer).write(ptr::null_mut());
        (&raw mut (*p).call_depth).write(0);
        (&raw mut (*p).context_object_pointer).write(context);
        (&raw mut (*p).previous_instruction_meter).write(0);
        (&raw mut (*p).due_insn_count).write(0);
        (&raw mut (*p).stopwatch_numerator).write(0);
        (&raw mut (*p).stopwatch_denominator).write(0);
        let mut registers = [0u64; 12];
        registers[ebpf::FRAME_PTR_REG] =
            ebpf::MM_STACK_START.saturating_add(if !sbpf_version.manual_stack_frame_bump() { loader.get_config().stack_frame_size } else { stack_len } as u64);
        (&raw mut (*p).registers).write(registers);
        (&raw mut (*p).program_result).write(ProgramResult::Ok(0));
        (&raw mut (*p).memory_mapping).write(mapping);
        (&raw mut (*p).loader).write(ptr::read(loader));
        (&raw mut (*p).register_trace).write(Vec::new());
        (&raw mut (*p).tlb_gen).write(0);
        if !crate::prof::shape(crate::prof::S_GEN) {
            (&raw mut (*p).tlb).write_bytes(0, 1);
            (&raw mut (*p).tlb2).write_bytes(0, 1);
        }
        (&raw mut (*p).stack_delta).write(0);
        (&raw mut (*p).max_fp).write(0);
        (&raw mut (*p).kind).write(u32::MAX);
        (&raw mut (*p).memlim).write(0);
        (&raw mut (*p).fast).write_bytes(0, 1);
        #[cfg(feature = "debugger")]
        compile_error!("not made for the debugger");
        &mut *p
    }
}
