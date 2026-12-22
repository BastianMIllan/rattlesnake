//! THROWAWAY prototype (unproved) for RSX_CROSS: one lean way into and out of a program of loader v2 or v3.
//! `enter` first decides, without any side effect, whether the call has the usual shape; None sends it to the stock code.
//! After that it makes the same changes in the same order as `InvokeContext::process_instruction` and `vm::execute`, in one
//! reused frame per depth: guest stack and heap, parameter buffer, region list, account metadata and VM.
#![allow(missing_docs, static_mut_refs, clippy::all, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
use {
    crate::{
        invoke_context::{BpfAllocator, InvokeContext},
        memory_context::{MemoryContext, SerializedAccountMetadata},
        program_cache_entry::{ProgramCacheEntry, ProgramCacheEntryType},
        serialization, stable_log,
        vm::calculate_heap_cost,
    },
    solana_instruction_error::InstructionError,
    solana_program_entrypoint::MAX_PERMITTED_DATA_INCREASE,
    solana_pubkey::Pubkey,
    solana_sbpf::{
        cross::{self, broken, count, on},
        ebpf::{MM_HEAP_START, MM_INPUT_START, MM_STACK_START},
        elf::Executable,
        error::{EbpfError, ProgramResult},
        memory_region::{AccessType, HostBuffer, MemoryMapping, MemoryRegion},
        prof,
        program::SBPFVersion,
        setup,
        vm::{Config, ContextObject, EbpfVm, ExecutionMode},
    },
    solana_sdk_ids::{bpf_loader, bpf_loader_upgradeable},
    solana_svm_log_collector::ic_logger_msg,
    solana_svm_measure::measure::Instant,
    solana_svm_timings::ExecuteTimings,
    solana_system_interface::MAX_PERMITTED_DATA_LENGTH,
    solana_transaction_context::{
        IndexOfAccount, MAX_ACCOUNTS_PER_INSTRUCTION, transaction::{Ix, TransactionContext},
    },
    std::{cell::UnsafeCell, mem::MaybeUninit, ptr::NonNull, sync::Arc, time::Duration},
};

type Ctx = InvokeContext<'static, 'static>;
type Exe = Executable<Ctx>;
type Failure = Box<dyn std::error::Error>;

/// where the serialized header of an instruction account is and which region maps its data
#[derive(Clone, Copy)]
pub struct Host {
    pub head: *mut u8,
    pub region: u32,
}

// ---------------------------------------------------------------- what a transaction remembers
/// Programs of this transaction by account index. Valid for one state of the program cache; an entry is never dropped before the
/// invoke context, so a program that replaces itself keeps running on its old code.
pub struct Memo {
    version: u64,
    valid_from: usize,
    loaders: [u8; 2],
    list: Vec<Known>,
    /// first eight bytes of each account key, filled at the first lean CPI
    pub keys: Vec<u64>,
    /// per program account: 1 = passed `check_authorized_program` for any data
    pub passed: Vec<std::cell::Cell<u8>>,
}
impl Default for Memo {
    fn default() -> Self {
        Memo { version: u64::MAX, valid_from: 0, loaders: [0; 2], list: Vec::new(), keys: Vec::new(), passed: Vec::new() }
    }
}
struct Known {
    index: IndexOfAccount,
    entry: Arc<ProgramCacheEntry>,
}
/// the builtin of this loader is the one that `cross::LOADER` names
#[cold]
#[inline(never)]
fn loader_known(ic: &InvokeContext, id: &Pubkey) -> bool {
    const ENTRYPOINT_KEY: u32 = 0x71E3CF81;
    let Some(entry) = ic.program_cache_for_tx_batch.find(id) else { return false };
    let ProgramCacheEntryType::Builtin(program) = &entry.program else { return false };
    let f = program.get_function_registry().lookup_by_key(ENTRYPOINT_KEY).map(|(_, (f, _))| f as *const () as usize);
    f.is_some_and(|f| f != 0 && f == unsafe { cross::LOADER })
}
#[inline(always)]
fn program(ic: &mut InvokeContext, index: IndexOfAccount, key: &Pubkey, loader: usize) -> Option<*const ProgramCacheEntry> {
    let version = ic.program_cache_for_tx_batch.version_cross();
    if ic.cross.version != version {
        ic.cross.version = version;
        ic.cross.valid_from = ic.cross.list.len();
        ic.cross.loaders = [0; 2];
    }
    if ic.cross.loaders[loader] == 0 {
        let known = loader_known(ic, if loader == 0 { &bpf_loader_upgradeable::ID } else { &bpf_loader::ID });
        ic.cross.loaders[loader] = 1 + !known as u8;
    }
    if ic.cross.loaders[loader] != 1 {
        return None;
    }
    let m = &ic.cross;
    if let Some(k) = m.list[m.valid_from..].iter().find(|k| k.index == index) {
        count(2);
        return Some(Arc::as_ptr(&k.entry));
    }
    count(3);
    let entry = ic.program_cache_for_tx_batch.find(key)?;
    let ProgramCacheEntryType::Loaded(exe) = &entry.program else { return None };
    let config = exe.get_config();
    if exe.get_sbpf_version() >= SBPFVersion::V4 || config.aligned_memory_mapping || config.stack_size() != stack_bytes() {
        return None;
    }
    let p = Arc::as_ptr(&entry);
    ic.cross.list.push(Known { index, entry });
    Some(p)
}

// ---------------------------------------------------------------- frames
struct Buffer {
    base: *mut u8,
    layout: std::alloc::Layout,
    p: *mut u8,
    len: usize,
}
impl Buffer {
    /// zeroed; `color` moves the start inside a page
    fn new(len: usize, color: usize) -> Self {
        let layout = std::alloc::Layout::from_size_align(len + 4096, 4096).unwrap();
        let base = unsafe { std::alloc::alloc_zeroed(layout) };
        assert!(!base.is_null());
        Buffer { base, layout, p: unsafe { base.add(color & 4095 & !63) }, len }
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { std::alloc::dealloc(self.base, self.layout) }
    }
}
struct Frame {
    vm: MaybeUninit<EbpfVm<'static, Ctx>>,
    stack: Buffer,
    heap: Buffer,
    params: Buffer,
    context: Option<MemoryContext>,
    /// number of regions for which the search order of the mapping is built
    built: usize,
    /// bytes of stack and heap that may not be zero, then the start and end of a second part of the heap
    dirty: [usize; 4],
}
fn stack_bytes() -> usize {
    solana_sbpf::vm::get_stack_frame_size() * crate::execution_budget::MAX_CALL_DEPTH
}
const HEAP_BYTES: usize = crate::execution_budget::MAX_HEAP_FRAME_BYTES as usize;
thread_local! {
    static FRAMES: UnsafeCell<(Vec<Box<Frame>>, usize)> = const { UnsafeCell::new((Vec::new(), 0)) };
}
#[cold]
#[inline(never)]
fn new_frame() -> Box<Frame> {
    let nr = FRAMES.with(|f| unsafe {
        (*f.get()).1 += 1;
        (*f.get()).1 - 1
    });
    // the ends of guest frames and of the heap would all fall into the same cache sets
    let c = if on(cross::COLOR) { nr * 832 } else { 0 };
    let mapping = unsafe { MemoryMapping::new_uninitialized(Vec::new(), &Config::default(), SBPFVersion::V0, Box::new(solana_sbpf::memory_region::default_access_violation_handler)) };
    Box::new(Frame {
        vm: MaybeUninit::uninit(),
        stack: Buffer::new(stack_bytes(), c),
        heap: Buffer::new(HEAP_BYTES, c + if on(cross::COLOR) { 2048 } else { 0 }),
        params: Buffer::new(64 << 10, c + if on(cross::COLOR) { 1024 } else { 0 }),
        context: Some(MemoryContext::new(BpfAllocator::new(0), Vec::new(), mapping)),
        built: usize::MAX,
        dirty: [0; 4],
    })
}
/// frames for the usual depths of calls, allocated and touched before the first program runs
pub fn ready() {
    let mut v: Vec<Box<Frame>> = (0..5).map(|_| new_frame()).collect();
    for f in &mut v {
        for b in [&f.stack, &f.heap, &f.params] {
            for i in (0..b.layout.size()).step_by(4096) {
                unsafe { b.base.add(i).write_volatile(0) };
            }
        }
    }
    v.reverse();
    v.into_iter().for_each(give_frame);
}
#[inline(always)]
fn take_frame() -> Box<Frame> {
    FRAMES.with(|f| unsafe { (*f.get()).0.pop() }).unwrap_or_else(new_frame)
}
#[inline(always)]
fn give_frame(f: Box<Frame>) {
    FRAMES.with(|v| unsafe { (*v.get()).0.push(f) })
}
/// set `n` bytes to zero
#[inline(always)]
unsafe fn clear(p: *mut u8, n: usize, bits: u32) {
    unsafe {
        if on(cross::WIDE) && std::is_x86_feature_detected!("avx512f") {
            wide(p, n)
        } else if on(bits) && std::is_x86_feature_detected!("avx2") {
            scrub(p, n)
        } else {
            p.write_bytes(0, n)
        }
    }
}
#[target_feature(enable = "avx512f")]
unsafe fn wide(p: *mut u8, n: usize) {
    use std::arch::x86_64::*;
    unsafe {
        let z = _mm512_setzero_si512();
        let mut i = 0;
        while i + 256 <= n {
            let q: *mut __m512i = p.add(i).cast();
            _mm512_storeu_si512(q, z);
            _mm512_storeu_si512(q.add(1), z);
            _mm512_storeu_si512(q.add(2), z);
            _mm512_storeu_si512(q.add(3), z);
            i += 256;
        }
        p.add(i).write_bytes(0, n - i);
    }
}
/// the same, but lines that are zero are only read
#[target_feature(enable = "avx2")]
unsafe fn scrub(p: *mut u8, n: usize) {
    use std::arch::x86_64::*;
    unsafe {
        let z = _mm256_setzero_si256();
        let mut i = 0;
        while i + 128 <= n {
            let q: *mut __m256i = p.add(i).cast();
            let (a, b, c, d) = (_mm256_loadu_si256(q), _mm256_loadu_si256(q.add(1)), _mm256_loadu_si256(q.add(2)), _mm256_loadu_si256(q.add(3)));
            let any = _mm256_or_si256(_mm256_or_si256(a, b), _mm256_or_si256(c, d));
            if _mm256_testz_si256(any, any) == 0 {
                _mm256_storeu_si256(q, z);
                _mm256_storeu_si256(q.add(1), z);
                _mm256_storeu_si256(q.add(2), z);
                _mm256_storeu_si256(q.add(3), z);
            }
            i += 128;
        }
        p.add(i).write_bytes(0, n - i);
    }
}
/// negative control: every byte of the buffer above the mark is zero
fn assert_zero(b: &Buffer, from: usize) {
    let s = unsafe { std::slice::from_raw_parts(b.p, b.len) };
    assert!(s[from.min(s.len())..].iter().all(|x| *x == 0), "dirty bytes above the mark");
}

// ---------------------------------------------------------------- parameters
/// `serialize_parameters` for loader v2 and v3 with virtual_address_space_adjustments and account_data_direct_mapping, into the
/// reused buffers of `f`. Returns the guest addresses of the instruction data and of the account pointers.
///
/// # Safety
///
/// Nobody may borrow the accounts of the instruction.
#[inline(always)]
unsafe fn serialize(
    params: &mut Buffer,
    context: &mut MemoryContext,
    tc: &TransactionContext,
    ix: &Ix,
    program_key: &Pubkey,
    first_regions: impl FnOnce(&mut Vec<MemoryRegion>),
    pointers: bool,
) -> (u64, u64) {
    unsafe {
        let accounts = tc.accounts();
        let n = ix.accounts.len();
        // no duplicates: header 88, marker and padding 16, pointer 8
        let capacity = 8 + n * (88 + 16 + 8) + 8 + ix.data.len() + 32 + 8;
        if params.len < capacity {
            *params = Buffer::new(capacity * 2, params.p as usize - params.base as usize);
        }
        let start = params.p;
        let put = |at: usize, v: u64| start.add(at).cast::<u64>().write_unaligned(v);
        let word = |p: *const u8, at: usize| p.add(at).cast::<[u64; 4]>().read_unaligned();
        let me = word(program_key.as_ref().as_ptr(), 0);
        let meta = &mut context.accounts_metadata;
        meta.clear();
        meta.reserve(n);
        let hosts = &mut context.hosts;
        hosts.clear();
        hosts.reserve(n);
        let regions = context.memory_mapping.regions_vec();
        regions.clear();
        regions.reserve(4 + 2 * n);
        first_regions(regions);
        let mut pos = 8usize;
        let mut region_start = 0usize;
        let mut vaddr = MM_INPUT_START;
        put(0, n as u64);
        for (i, a) in ix.accounts.iter().enumerate() {
            let t = a.index_in_transaction;
            let first = ix.dedup[t as usize] as usize;
            if first != i {
                meta.push(meta[first].clone());
                hosts.push(hosts[first]);
                put(pos, first as u64);
                pos += 8;
                continue;
            }
            let fields = accounts.head(t).unwrap();
            let can = a.is_writable() && word(fields, 32) == me;
            let (executable, data, len, writable) = accounts.data_region(t, can);
            let vm_addr = vaddr + (pos - region_start) as u64;
            put(pos, 0xff | (a.is_signer() as u64) << 8 | (a.is_writable() as u64) << 16 | (executable as u64) << 24);
            // key, owner and lamports stand in the same order on both sides
            std::ptr::copy_nonoverlapping(fields, start.add(pos + 8), 72);
            put(pos + 80, len as u64);
            hosts.push(Host { head: start.add(pos), region: regions.len() as u32 + 1 });
            pos += 88;
            let head = pos - region_start;
            regions.push(MemoryRegion::new(std::ptr::slice_from_raw_parts_mut(start.add(region_start), head), vaddr));
            vaddr += head as u64;
            let mut region = if writable {
                MemoryRegion::new(std::ptr::slice_from_raw_parts_mut(data, len), vaddr)
            } else {
                MemoryRegion::new(std::ptr::slice_from_raw_parts(data.cast_const(), len), vaddr)
            };
            region.access_violation_handler_payload = if can { Some(t) } else { None };
            regions.push(region);
            meta.push(SerializedAccountMetadata {
                vm_addr,
                original_data_len: len,
                vm_data_addr: vaddr,
                vm_key_addr: vm_addr + 8,
                vm_owner_addr: vm_addr + 40,
                vm_lamports_addr: vm_addr + 72,
            });
            vaddr += len.saturating_add(MAX_PERMITTED_DATA_INCREASE) as u64;
            // the next region starts 1 to 8 bytes further so that the guest address stays aligned (see Serializer::write_account)
            put(pos, 0);
            region_start = pos + if len & 7 == 0 { 8 } else { len & 7 };
            put(pos + 8, u64::MAX);
            pos += 16;
        }
        put(pos, ix.data.len() as u64);
        pos += 8;
        let data_addr = vaddr + (pos - region_start) as u64;
        std::ptr::copy_nonoverlapping(ix.data.as_ptr(), start.add(pos), ix.data.len());
        pos += ix.data.len();
        std::ptr::copy_nonoverlapping(program_key.as_ref().as_ptr(), start.add(pos), 32);
        pos += 32;
        let mut pointers_addr = 0;
        if pointers {
            put(pos, 0);
            pos = (pos + 7) & !7;
            pointers_addr = vaddr + (pos - region_start) as u64;
            for m in meta.iter() {
                put(pos, m.vm_addr);
                pos += 8;
            }
        }
        debug_assert!(pos <= capacity);
        regions.push(MemoryRegion::new(std::ptr::slice_from_raw_parts_mut(start.add(region_start), pos - region_start), vaddr));
        (data_addr, pointers_addr)
    }
}

/// `deserialize_parameters` for the same case. An account whose owner, balance and length are those in the header needs only the
/// length limit; for every other one the stock steps run in the stock order.
///
/// # Safety
///
/// `context.hosts` must point to the live headers of the current instruction.
#[inline(always)]
unsafe fn leave(tc: &TransactionContext, context: &MemoryContext) -> Result<(), InstructionError> {
    let Some(ix) = tc.current_cross() else { return Err(InstructionError::CallDepth) };
    let accounts = tc.accounts();
    let w = |p: *const u8, at: usize| unsafe { p.add(at).cast::<u64>().read_unaligned() };
    for (i, a) in ix.accounts.iter().enumerate() {
        let t = a.index_in_transaction;
        if ix.dedup[t as usize] as usize != i {
            continue;
        }
        let head = context.hosts[i].head;
        let pre_len = context.accounts_metadata[i].original_data_len;
        let fields = accounts.head(t).unwrap();
        // header: owner 40, lamports 72, length 80; fields: owner 32, lamports 64, length 80
        let post_len = w(head, 80);
        let same = (w(head, 40) ^ w(fields, 32)) | (w(head, 48) ^ w(fields, 40)) | (w(head, 56) ^ w(fields, 48)) | (w(head, 64) ^ w(fields, 56)) | (w(head, 72) ^ w(fields, 64)) | (post_len ^ w(fields, 80));
        if same == 0 && accounts.free(t) {
            let post_len = post_len as usize;
            if post_len.saturating_sub(pre_len) > MAX_PERMITTED_DATA_INCREASE || post_len > MAX_PERMITTED_DATA_LENGTH as usize {
                return Err(InstructionError::InvalidRealloc);
            }
            continue;
        }
        if broken(4) {
            continue;
        }
        unsafe { changed(tc, i as IndexOfAccount, head, pre_len)? };
    }
    Ok(())
}
/// one account of `deserialize_parameters_for_abiv1`
#[inline(never)]
unsafe fn changed(tc: &TransactionContext, index: IndexOfAccount, head: *const u8, pre_len: usize) -> Result<(), InstructionError> {
    count(4);
    let instruction = tc.get_current_instruction_context()?;
    let mut account = instruction.try_borrow_instruction_account(index)?;
    let (owner, lamports, post_len) = unsafe { (head.add(40).cast::<[u8; 32]>().read(), head.add(72).cast::<u64>().read_unaligned(), head.add(80).cast::<u64>().read_unaligned() as usize) };
    if account.get_lamports() != lamports {
        account.set_lamports(lamports)?;
    }
    if post_len.saturating_sub(pre_len) > MAX_PERMITTED_DATA_INCREASE || post_len > MAX_PERMITTED_DATA_LENGTH as usize {
        return Err(InstructionError::InvalidRealloc);
    }
    if account.get_data().len() != post_len {
        account.set_data_length(post_len)?;
    }
    if account.get_owner().to_bytes() != owner {
        account.set_owner(&owner)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- the call
/// `InvokeContext::process_instruction` for a program of loader v2 or v3. None: nothing happened, the stock code has to do it.
#[inline(always)]
pub(crate) fn enter(ic: &mut InvokeContext, consumed: &mut u64, timings: Option<&mut ExecuteTimings>) -> Option<Result<(), InstructionError>> {
    if !on(cross::ENTER) {
        return None;
    }
    let r = if unsafe { prof::PROF } { timed(ic, consumed, timings) } else { run(ic, consumed, timings) };
    if r.is_none() {
        count(5);
    }
    r
}
/// with the state timer around it
#[cold]
#[inline(never)]
fn timed(ic: &mut InvokeContext, consumed: &mut u64, timings: Option<&mut ExecuteTimings>) -> Option<Result<(), InstructionError>> {
    static mut ID: usize = 0;
    unsafe {
        if ID == 0 {
            ID = prof::id("cross enter");
        }
        let prev = prof::enter(ID);
        let r = run(ic, consumed, timings);
        prof::switch(prev);
        r
    }
}
#[inline(never)]
fn run(ic: &mut InvokeContext, consumed: &mut u64, timings: Option<&mut ExecuteTimings>) -> Option<Result<(), InstructionError>> {
    // ---- no side effects up to `push`
    if cfg!(feature = "sbpf-debugger") {
        return None;
    }
    let features = ic.get_feature_set();
    let (pointers, r3_r5) = (features.direct_account_pointers_in_program_input, features.pass_input_metadata_in_vm_r3_r5);
    if !features.virtual_address_space_adjustments || !features.account_data_direct_mapping || (r3_r5 && !pointers) {
        return None;
    }
    let early = features.early_instruction_trace_overflow_detection;
    if !setup::on(setup::POOL) || !setup::on(setup::NO_FRAMES) || setup::on(setup::LAZY_STACK | setup::LAZY_HEAP | setup::BIG_HEAP) {
        return None;
    }
    let tc = &*ic.transaction_context;
    let ix = tc.next_cross()?;
    let first = ix.data.first().map_or(256, |x| *x as u32);
    let accounts = tc.accounts();
    if ix.program == u16::MAX || !accounts.free(ix.program) || ix.accounts.len() > MAX_ACCOUNTS_PER_INSTRUCTION {
        return None;
    }
    let ahead = on(cross::AHEAD);
    if !ix.accounts.iter().all(|a| {
        let usual = accounts.free(a.index_in_transaction) && ix.dedup.len() > a.index_in_transaction as usize;
        if ahead && usual {
            accounts.ahead(a.index_in_transaction);
        }
        usual
    }) {
        return None;
    }
    let index = ix.program;
    let fields = accounts.head(index)?;
    let (key, owner) = unsafe { (fields.cast::<Pubkey>().read(), fields.add(32).cast::<Pubkey>().read()) };
    let loader = if owner == bpf_loader_upgradeable::ID {
        0
    } else if owner == bpf_loader::ID {
        1
    } else {
        return None;
    };
    if key == owner || tc.reentrant(&key) {
        return None;
    }
    let heap_size = ic.get_compute_budget().heap_size;
    let heap_cost = calculate_heap_cost(heap_size, ic.cost_fast().heap_cost);
    let before = ic.get_remaining();
    if heap_size as usize > HEAP_BYTES || before < heap_cost {
        return None;
    }
    let entry = unsafe { &*program(ic, index, &key, loader)? };
    let ProgramCacheEntryType::Loaded(exe) = &entry.program else { return None };
    // `Memo::list` keeps the entry alive
    let exe: &Exe = exe;
    if prof::kf(8) {
        let p = exe.compiled_ptr();
        if !p.is_null() { solana_sbpf::jit::fetch_instruction(unsafe { &*p }, first); }
    }

    // ---- InvokeContext::push
    let started = Instant::now();
    *consumed = 0;
    if let Err(e) = ic.transaction_context.push(early) {
        return Some(Err(e));
    }
    count(6);
    // ---- process_executable_chain
    ic.transaction_context.reset_return_data(&key);
    let logger = ic.get_log_collector();
    stable_log::program_invoke(&logger, &key, ic.get_stack_height());
    let outcome = program_call(ic, &key, exe, entry, heap_size, heap_cost, before, (pointers, r3_r5), &logger, &started);
    let result = match outcome {
        Ok(()) => {
            stable_log::program_success(&logger, &key);
            Ok(())
        }
        Err(e) => Err(failure(&logger, &key, e)),
    };
    *consumed = before.saturating_sub(ic.get_remaining());
    if let Some(t) = timings {
        t.execute_accessories.process_instructions.process_executable_chain_us += started.elapsed().as_nanos() as u64 / 1000;
    }
    // always pop; an error of the program comes first
    Some(result.and(ic.transaction_context.pop_cross()))
}
#[cold]
#[inline(never)]
fn failure(logger: &Logger, key: &Pubkey, e: Failure) -> InstructionError {
    if let Some(ie) = e.downcast_ref::<InstructionError>() {
        stable_log::program_failure(logger, key, ie);
        ie.clone()
    } else {
        stable_log::program_failure(logger, key, &e);
        InstructionError::ProgramFailedToComplete
    }
}
type Logger = Option<std::rc::Rc<std::cell::RefCell<solana_svm_log_collector::LogCollector>>>;

/// `vm::execute`. The memory context of the call is taken off the stack again before it returns.
#[inline(always)]
fn program_call(
    ic: &mut InvokeContext,
    key: &Pubkey,
    exe: &Exe,
    entry: &ProgramCacheEntry,
    heap_size: u32,
    heap_cost: u64,
    before: u64,
    (pointers, r3_r5): (bool, bool),
    logger: &Logger,
    started: &Instant,
) -> Result<(), Failure> {
    let mut frame = take_frame();
    let f = &mut *frame;
    let context = f.context.as_mut().unwrap();
    let (version, config, stack_size) = (exe.get_sbpf_version(), exe.get_config(), f.stack.len);
    let gap = if version.stack_frame_gaps() && config.enable_stack_frame_gaps { config.stack_frame_size as u64 } else { 0 };
    let (stack, heap) = (f.stack.p, f.heap.p);
    let first_regions = |v: &mut Vec<MemoryRegion>| {
        v.push(exe.get_ro_region());
        v.push(MemoryRegion::new_gapped(std::ptr::slice_from_raw_parts_mut(stack, stack_size), MM_STACK_START, gap));
        v.push(MemoryRegion::new(std::ptr::slice_from_raw_parts_mut(heap, heap_size as usize), MM_HEAP_START));
    };
    let checking = on(cross::CHECK).then(|| Stock::before(ic, pointers));
    let ix = ic.transaction_context.current_cross().unwrap();
    // SAFETY: `run` has seen that nobody borrows the accounts, and nothing has run since
    let (data_addr, pointers_addr) = unsafe { serialize(&mut f.params, context, ic.transaction_context, &ix, key, first_regions, pointers) };
    let (data_len, n) = (ix.data.len(), ix.accounts.len());
    let kind = ix.data.first().map_or(256, |x| *x as u32);
    if let Some(c) = checking {
        c.compare(ic, context, data_addr, pointers.then_some(pointers_addr));
    }
    context.allocator = BpfAllocator::new(heap_size as u64);
    ic.consume(heap_cost);
    let serialized = Instant::now();
    let handler = ic.shared_handler(true, true);
    // SAFETY: the buffers of the frame, the program and the accounts outlive this call
    if let Err(e) = unsafe { context.memory_mapping.recycle(config, version, handler, &mut f.built) } {
        context.memory_mapping.release();
        give_frame(frame);
        ic_logger_msg!(logger, "Failed to create SBF VM: {}", e);
        return Err(Box::new(InstructionError::ProgramEnvironmentSetupFailure));
    }
    if on(cross::CLEAR) {
        // what the last run at this depth left
        unsafe {
            clear(f.stack.p, f.dirty[0], cross::SCRUB);
            let [_, low, from, to] = f.dirty;
            if low >= from {
                clear(f.heap.p, low.max(to), cross::SCRUB | cross::SCRUB_HEAP);
            } else {
                clear(f.heap.p, low, cross::SCRUB | cross::SCRUB_HEAP);
                clear(f.heap.p.add(from), to - from, cross::SCRUB | cross::SCRUB_HEAP);
            }
        }
        f.dirty = [0; 4];
        if unsafe { prof::CHECK } {
            assert_zero(&f.stack, 0);
            assert_zero(&f.heap, 0);
        }
    }
    let mapping = NonNull::from(&mut *context.memory_mapping);
    // SAFETY: the frame belongs to this function until after the matching `pop`
    unsafe { ic.memory_contexts.push_lent(NonNull::from(&mut *context)) };
    // SAFETY: only lifetimes change, as in `process_executable_chain`; the VM is not used after this function
    let vm = unsafe { EbpfVm::new_in(&raw mut f.vm, exe.get_loader(), version, NonNull::from(&mut *ic).cast::<Ctx>(), mapping, stack_size) };
    vm.registers[1] = MM_INPUT_START;
    vm.registers[2] = data_addr;
    vm.kind = kind;
    // one charge of 10 units for every length below 2500, as in SyscallMemcpy and the others
    let cost = ic.cost_fast();
    vm.memlim = if cost.mem_op_base_cost == 10 && cost.cpi_bytes_per_unit == 250 { 2500 } else { 0 };
    if r3_r5 {
        vm.registers[3] = data_len as u64;
        vm.registers[4] = pointers_addr;
        vm.registers[5] = n as u64;
    }
    let nested_before = ic.total_nested_exec_time;
    let mut mode = ExecutionMode::PreferJit;
    let created = Instant::now();
    let (units, result) = vm.execute_program(exe, &mut mode, &mut []);
    let mut dirty = [prof::dirty(0, stack_size), prof::dirty(1, heap_size as usize), prof::dirty_top(heap_size as usize), heap_size as usize];
    if broken(5) {
        dirty[0] = dirty[0].saturating_sub(4096);
    }
    if broken(6) {
        dirty[1] = 0;
        dirty[2] = dirty[3];
    }
    if unsafe { prof::CHECK } {
        assert_zero(&f.stack, dirty[0]);
        let b = unsafe { std::slice::from_raw_parts(f.heap.p, f.heap.len) };
        assert!(b[dirty[1].min(dirty[2])..dirty[2]].iter().all(|x| *x == 0) && b[dirty[3]..].iter().all(|x| *x == 0), "dirty bytes outside of the marks");
    }
    if on(cross::CLEAR) {
        f.dirty = dirty;
    } else {
        unsafe {
            clear(f.stack.p, dirty[0], cross::SCRUB);
            clear(f.heap.p, if dirty[2] < dirty[3] { dirty[3] } else { dirty[1] }, cross::SCRUB | cross::SCRUB_HEAP);
        }
    }
    let trace = std::mem::take(&mut vm.register_trace);
    ic.insert_register_trace(trace);
    let executed = Instant::now();
    let nested = ic.total_nested_exec_time.saturating_sub(nested_before);
    let own = executed.ns_since(&created).saturating_sub(nested.as_nanos() as u64);
    ic.total_nested_exec_time = ic.total_nested_exec_time.saturating_add(Duration::from_nanos(own));
    ic.timings.execute_us += own / 1000;
    match mode {
        ExecutionMode::Interpreted => entry.stats.interpreter_executed(own / 1000),
        ExecutionMode::Jit => entry.stats.jit_executed(own / 1000),
        ExecutionMode::PreferJit => {}
    }
    stable_log::program_consumed(logger, key, units, before);
    let (_, return_data) = ic.transaction_context.get_return_data();
    if !return_data.is_empty() {
        stable_log::program_return(logger, key, return_data);
    }
    let outcome = match result {
        ProgramResult::Ok(0) => {
            let checking = on(cross::CHECK).then(|| (ic.transaction_context.accounts().digest_cross(), ic.transaction_context.digest_cross()));
            let context = ic.memory_contexts.memory_context_abi_v1().unwrap();
            let r = unsafe { leave(ic.transaction_context, context) };
            if let Some(b) = checking {
                left(ic, &f.params, b, &r);
            }
            r.map_err(|e| Box::new(e) as Failure)
        }
        ProgramResult::Ok(status) => Err(Box::new(InstructionError::from(status)) as Failure),
        ProgramResult::Err(e) => Err(explain(ic, e)),
    };
    ic.memory_contexts.pop();
    f.context.as_mut().unwrap().memory_mapping.release();
    give_frame(frame);
    ic.timings.serialize_us += serialized.ns_since(started) / 1000;
    ic.timings.create_vm_us += created.ns_since(&serialized) / 1000;
    outcome
}

/// the error part of `vm::execute`
#[cold]
#[inline(never)]
fn explain(ic: &mut InvokeContext, mut error: EbpfError) -> Failure {
    if ic.get_feature_set().deplete_cu_meter_on_vm_failure && !matches!(error, EbpfError::SyscallError(_)) {
        ic.consume(ic.get_remaining());
    }
    if let EbpfError::SyscallError(err) = error {
        error = err.downcast::<EbpfError>().map(|e| *e).unwrap_or_else(EbpfError::SyscallError);
    }
    if let EbpfError::AccessViolation(access_type, vm_addr, len, _) = error {
        let context = match ic.memory_contexts.memory_context_abi_v1() {
            Ok(c) => c,
            Err(e) => return Box::new(e),
        };
        let range = |m: &SerializedAccountMetadata| m.vm_data_addr..m.vm_data_addr.saturating_add(m.original_data_len as u64).saturating_add(MAX_PERMITTED_DATA_INCREASE as u64);
        if let Some((i, r)) = context.accounts_metadata.iter().map(range).enumerate().find(|(_, r)| r.contains(&vm_addr)) {
            let instruction = match ic.transaction_context.get_current_instruction_context() {
                Ok(i) => i,
                Err(e) => return Box::new(e),
            };
            let account = match instruction.try_borrow_instruction_account(i as IndexOfAccount) {
                Ok(a) => a,
                Err(e) => return Box::new(e),
            };
            if vm_addr.saturating_add(len) <= r.end {
                error = EbpfError::SyscallError(Box::new(match access_type {
                    AccessType::Store => account.can_data_be_changed().err().unwrap_or(InstructionError::InvalidRealloc),
                    AccessType::Load => {
                        if account.can_data_be_changed().is_err() {
                            InstructionError::AccountDataTooSmall
                        } else {
                            InstructionError::InvalidRealloc
                        }
                    }
                }));
            }
        }
    }
    if let EbpfError::SyscallError(err) = error { err } else { error.into() }
}

// ---------------------------------------------------------------- comparison with the stock functions (RSX_CROSS bit 20)
struct Stock {
    result: serialization::SerializationResult,
    flags: Vec<bool>,
}
impl Stock {
    /// runs the stock serializer and takes its side effect (touched flags) back
    fn before(ic: &InvokeContext, pointers: bool) -> Self {
        let tc = &*ic.transaction_context;
        let flags = tc.accounts().flags_cross();
        let result = serialization::serialize_parameters(&tc.get_current_instruction_context().unwrap(), true, true, pointers).unwrap();
        let after = tc.accounts().flags_cross();
        tc.accounts().set_flags_cross(&flags);
        Stock { result, flags: after }
    }
    fn compare(self, ic: &InvokeContext, context: &MemoryContext, data_addr: u64, pointers_addr: Option<u64>) {
        count(40);
        let tc = &*ic.transaction_context;
        assert_eq!(self.flags, tc.accounts().flags_cross(), "touched flags after serialization");
        assert_eq!(self.result.instruction_data_offset as u64, data_addr);
        assert_eq!(self.result.account_pointers_offset.map(|x| x as u64), pointers_addr);
        assert_eq!(format!("{:?}", self.result.accounts_metadata), format!("{:?}", context.accounts_metadata));
        compare_regions(&self.result.regions, &context.memory_mapping.get_regions()[3..]);
    }
}
/// the same guest ranges with the same rights; account data at the same place, headers with the same bytes
fn compare_regions(stock: &[MemoryRegion], lean: &[MemoryRegion]) {
    assert_eq!(stock.len(), lean.len(), "number of regions");
    for (i, (a, b)) in stock.iter().zip(lean).enumerate() {
        assert_eq!(a.vm_addr_range(), b.vm_addr_range(), "region {i}");
        assert_eq!(a.gap_size(), b.gap_size());
        assert_eq!(a.access_violation_handler_payload, b.access_violation_handler_payload, "payload {i}");
        assert_eq!(a.host_buffer().is_mutable(), b.host_buffer().is_mutable(), "rights {i}");
        let bytes = |h: HostBuffer| unsafe { &*h.ptr() };
        if i % 2 == 1 && i + 1 < stock.len() {
            assert!(a == b, "account data {i}");
        } else {
            assert_eq!(a.host_buffer().ptr().cast::<u8>() as usize & 15, b.host_buffer().ptr().cast::<u8>() as usize & 15, "alignment {i}");
            assert_eq!(bytes(a.host_buffer()), bytes(b.host_buffer()), "bytes {i}");
        }
    }
}
/// after `leave`: the stock deserializer finds nothing more to do, or fails in the same way
fn left(ic: &InvokeContext, params: &Buffer, _before: (Vec<(Vec<u8>, Vec<u8>, bool, bool)>, String), r: &Result<(), InstructionError>) {
    count(41);
    let tc = &*ic.transaction_context;
    let after = (tc.accounts().digest_cross(), tc.digest_cross());
    let context = ic.memory_contexts.memory_context_abi_v1().unwrap();
    let last = context.memory_mapping.get_regions().last().unwrap().host_buffer();
    let len = last.ptr().cast::<u8>() as usize + last.len() - params.p as usize;
    let bytes = unsafe { std::slice::from_raw_parts(params.p, len) };
    let s = serialization::deserialize_parameters(&tc.get_current_instruction_context().unwrap(), true, true, bytes, &context.accounts_metadata);
    assert_eq!(&s, r, "deserialization");
    assert!((tc.accounts().digest_cross(), tc.digest_cross()) == after, "deserialization left something out");
}

/// Randomised comparison of `serialize` and `leave` with the stock functions on two equal transactions. Returns the number of cases
/// with an Ok and with an error.
pub fn selftest(rounds: u64, seed: u64) -> (u64, u64) {
    use {solana_account::AccountSharedData, solana_transaction_context::{DropOnBailOut, instruction_accounts::InstructionAccount, transaction::ComputeMeter}};
    let mut x = seed | 1;
    let mut rnd = move |n: u64| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) % n
    };
    let (mut good, mut bad) = (0, 0);
    let mut frame = new_frame();
    for _ in 0..rounds {
        let keys: Vec<Pubkey> = (0..1 + rnd(40)).map(|_| Pubkey::new_from_array(std::array::from_fn(|_| rnd(256) as u8))).collect();
        let owners = [keys[0], keys[0], Pubkey::default(), keys[rnd(keys.len() as u64) as usize]];
        // some data buffers have a second owner, as after loading from the accounts database
        let facts: Vec<(Pubkey, u64, Arc<Vec<u8>>, Pubkey, bool, bool)> = keys
            .iter()
            .map(|k| {
                let len = [0, 0, 1, 7, 8, 9, 100, 165, 1000, 5000][rnd(10) as usize];
                let zero = rnd(3) == 0;
                let data = (0..len).map(|_| if zero { 0 } else { rnd(256) as u8 }).collect();
                (*k, rnd(5) * 1000, Arc::new(data), owners[rnd(4) as usize], rnd(4) == 0, rnd(2) == 0)
            })
            .collect();
        let build = || -> Vec<(Pubkey, AccountSharedData)> {
            facts.iter().map(|(k, l, d, o, e, shared)| (*k, AccountSharedData::create_from_existing_shared_data(*l, if *shared { d.clone() } else { Arc::new(d.to_vec()) }, *o, *e, 0))).collect()
        };
        let n = rnd(1 + 2 * keys.len() as u64).min(255) as usize;
        let list: Vec<InstructionAccount> = (0..n).map(|_| InstructionAccount::new(rnd(keys.len() as u64) as u16, rnd(2) == 0, rnd(3) != 0)).collect();
        let data: Vec<u8> = (0..rnd(60)).map(|_| rnd(256) as u8).collect();
        let pointers = rnd(2) == 0;
        let mut two: Vec<TransactionContext> = (0..2)
            .map(|_| {
                let mut tc = TransactionContext::new_with_feature_flags(build(), solana_rent::Rent::default(), 5, 64, 1, ComputeMeter::new(1000), DropOnBailOut::Disabled);
                tc.configure_top_level_instruction_for_tests(0, list.clone(), data.clone()).unwrap();
                tc.push(true).unwrap();
                tc
            })
            .collect();
        let b = two.pop().unwrap();
        let a = two.pop().unwrap();
        // stock on a
        let ia = a.get_current_instruction_context().unwrap();
        let mut stock = serialization::serialize_parameters(&ia, true, true, pointers).unwrap();
        // lean on b
        let f = &mut *frame;
        let mut context = f.context.take().unwrap();
        let ix = b.current_cross().unwrap();
        let first = |v: &mut Vec<MemoryRegion>| v.extend([solana_sbpf::ebpf::MM_RODATA_START, MM_STACK_START, MM_HEAP_START].map(MemoryRegion::new_empty));
        let (d, p) = unsafe { serialize(&mut f.params, &mut context, &b, &ix, &keys[0], first, pointers) };
        assert_eq!((stock.instruction_data_offset as u64, stock.account_pointers_offset.map(|x| x as u64)), (d, pointers.then_some(p)));
        assert_eq!(format!("{:?}", stock.accounts_metadata), format!("{:?}", context.accounts_metadata));
        assert_eq!(a.accounts().flags_cross(), b.accounts().flags_cross());
        let regions = context.memory_mapping.regions_vec();
        assert_eq!(regions.len(), stock.regions.len() + 3);
        for (i, (s, l)) in stock.regions.iter().zip(&regions[3..]).enumerate() {
            assert_eq!((s.vm_addr_range(), s.access_violation_handler_payload, s.host_buffer().is_mutable()), (l.vm_addr_range(), l.access_violation_handler_payload, l.host_buffer().is_mutable()), "region {i}");
            assert_eq!(unsafe { &*s.host_buffer().ptr() }, unsafe { &*l.host_buffer().ptr() }, "bytes {i}");
        }
        // search structure of the mapping against a new one
        let handler: solana_sbpf::memory_region::SharedHandler = b.access_violation_handler(true, true).into();
        let fresh = unsafe {
            let mut m = MemoryMapping::new_uninitialized_shared(context.memory_mapping.regions_vec().clone(), &Config::default(), SBPFVersion::V0, handler.clone());
            m.initialize().unwrap();
            m
        };
        unsafe { context.memory_mapping.recycle(&Config::default(), SBPFVersion::V0, handler, &mut f.built).unwrap() };
        let end = fresh.get_regions().last().unwrap().vm_addr_range().end;
        for _ in 0..50 {
            let at = if rnd(4) == 0 { rnd(6) << 32 } else { MM_INPUT_START + rnd(end - MM_INPUT_START + 100) };
            assert_eq!(fresh.find_region(at).map(|r| r.0), context.memory_mapping.find_region(at).map(|r| r.0));
        }
        context.memory_mapping.release();
        // the program changes headers: the same way on both sides
        for _ in 0..rnd(4) {
            if n == 0 {
                break;
            }
            let i = rnd(n as u64) as usize;
            let first = ix.dedup[ix.accounts[i].index_in_transaction as usize] as usize;
            let head = context.hosts[first].head;
            let at = head as usize - f.params.p as usize;
            let mut put = |o: usize, v: &[u8]| {
                stock.parameter_bytes.as_slice_mut()[at + o..at + o + v.len()].copy_from_slice(v);
                unsafe { std::ptr::copy_nonoverlapping(v.as_ptr(), head.add(o), v.len()) };
            };
            let len = context.accounts_metadata[first].original_data_len as u64;
            match rnd(6) {
                0 => put(72, &(rnd(5) * 1000).to_le_bytes()),
                1 => put(80, &(len + rnd(3)).to_le_bytes()),
                2 => put(80, &(len.saturating_sub(rnd(9))).to_le_bytes()),
                3 => put(80, &[len + 10240, len + 10241, 10 << 20, (10 << 20) + 1, u64::MAX][rnd(5) as usize].to_le_bytes()),
                4 => put(40, keys[rnd(keys.len() as u64) as usize].as_ref()),
                _ => put(rnd(8) as usize, &[rnd(256) as u8]),
            }
        }
        // the program changed data in place, or a nested call changed an account: header and account agree or not
        if n > 0 && rnd(3) == 0 {
            let i = rnd(n as u64) as u16;
            let v = rnd(5) * 1000;
            for tc in [&a, &b] {
                let instruction = tc.get_current_instruction_context().unwrap();
                let _ = instruction.try_borrow_instruction_account(i).unwrap().set_lamports(v);
            }
        }
        // one account is borrowed: never seen in a run, but the answer has to be the same
        let hold = (n > 0 && rnd(20) == 0).then(|| ix.accounts[rnd(n as u64) as usize].index_in_transaction);
        let (ha, hb) = (hold.map(|t| a.accounts().try_borrow(t).unwrap()), hold.map(|t| b.accounts().try_borrow(t).unwrap()));
        let ra = serialization::deserialize_parameters(&ia, true, true, stock.parameter_bytes.as_slice(), &stock.accounts_metadata);
        let rb = unsafe { leave(&b, &context) };
        drop((ha, hb));
        assert_eq!(ra, rb, "result");
        if ra.is_ok() { good += 1 } else { bad += 1 }
        assert!(a.accounts().digest_cross() == b.accounts().digest_cross(), "accounts");
        assert_eq!(a.digest_cross(), b.digest_cross());
        f.context = Some(context);
        // pop and pop_cross
        let (mut a, mut b) = (a, b);
        assert_eq!(a.pop(), b.pop_cross());
        assert_eq!(a.digest_cross(), b.digest_cross());
    }
    (good, bad)
}
