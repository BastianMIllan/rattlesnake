//! Experimental CPI adapter for an ABI-v1 PumpSwap sBPF-v0 caller, using Agave
//! 4.5.1's Rust CPI syscall on a live transaction. Budget and logs are handled
//! by the enclosing loader. A host error must fail the invocation, never retry.
//! Only the trusted worker's byte images cross this boundary. Guest addresses
//! are validated against canonical Agave account metadata, never host pointers.

use solana_instruction_error::InstructionError;
use solana_program_runtime::{
    invoke_context::{BpfAllocator, InvokeContext},
    memory_context::{MemoryContext, SerializedAccountMetadata},
    serialization::{
        create_memory_region_of_account, deserialize_parameters, serialize_parameters,
    },
    solana_sbpf::{
        aligned_memory::AlignedMemory,
        ebpf::{HOST_ALIGN, MM_BYTECODE_START, MM_HEAP_START, MM_INPUT_START, MM_STACK_START},
        memory_region::{MemoryMapping, MemoryRegion},
        program::{BuiltinFunctionDefinition, SBPFVersion},
        vm::Config,
    },
};
use solana_syscalls::SyscallInvokeSignedRust;
use std::{borrow::Cow, ops::Range};

type Error = Box<dyn std::error::Error>;
// The bytes may point into an immutable response owned by this invocation,
// or the invocation's original serialized input. Never borrow a live account.
type Region<'a> = (u64, bool, Cow<'a, [u8]>);
const RESERVE: usize = 10240;
const ABI_ALIGN: usize = 8;
const V: SBPFVersion = SBPFVersion::V0;

fn config(ctx: &InvokeContext) -> Result<Config, Error> {
    let features = ctx.get_feature_set();
    let ix = ctx.transaction_context.get_current_instruction_context()?;
    if !features.virtual_address_space_adjustments
        || !features.account_data_direct_mapping
        || !features.direct_account_pointers_in_program_input
        || ix.get_program_owner()? == solana_sdk_ids::bpf_loader_deprecated::id()
    {
        return Err(InstructionError::UnsupportedProgramId.into());
    }
    let budget = ctx.get_compute_budget();
    Ok(Config {
        aligned_memory_mapping: false,
        enable_stack_frame_gaps: false,
        stack_frame_size: budget.stack_frame_size,
        max_call_depth: budget.max_call_depth,
        ..Config::default()
    })
}

// Use each invocation's own memory context to retain ORIGINAL account lengths
// and addresses even when a child grows, shrinks, or changes an account owner.
// No host address or borrowed mapping survives a call. Agave discards the
// metadata-only frame via InvokeContext::pop at the end of this invocation.
fn originals(
    ctx: &mut InvokeContext,
    config: &Config,
) -> Result<Vec<SerializedAccountMetadata>, Error> {
    match ctx.memory_contexts.memory_context_abi_v1() {
        Ok(m) => {
            let views = ctx.memory_contexts.memory_mapping()?.get_regions();
            if views.len() == 1
                && views[0].vm_addr_range().start == MM_INPUT_START
                && views[0].is_empty()
            {
                return Ok(m.accounts_metadata.clone());
            }
            // InvokeContext::process_executable_chain sets up an empty mapping
            // before invoking the builtin loader, unlike a bare test push.
            if !views.is_empty() || !m.accounts_metadata.is_empty() {
                return Err(InstructionError::ProgramEnvironmentSetupFailure.into());
            }
        }
        Err(InstructionError::ProgramEnvironmentSetupFailure) => (),
        Err(e) => return Err(e.into()),
    }
    let ix = ctx.transaction_context.get_current_instruction_context()?;
    let metadata = serialize_parameters(&ix, true, true, true)?.accounts_metadata;
    // SAFETY: new_empty contains only a static zero-length read-only slice.
    let marker =
        unsafe { MemoryMapping::new(vec![MemoryRegion::new_empty(MM_INPUT_START)], config, V)? };
    let heap = ctx.get_compute_budget().heap_size as u64;
    ctx.memory_contexts
        .set_memory_context_abi_v1(MemoryContext::new(
            BpfAllocator::new(heap),
            metadata.clone(),
            marker,
        ))?;
    Ok(metadata)
}

#[derive(Debug)]
struct Shape {
    // Metadata region offsets into the direct-mapped ABI parameter buffer.
    meta: Vec<Range<usize>>,
    // (wire data region index, first instruction account index)
    accounts: Vec<(usize, u16)>,
    params: Vec<u8>,
}

fn check_segment(
    regions: &[Region<'_>],
    j: usize,
    start: u64,
    len: usize,
    write: bool,
) -> Result<(), Error> {
    let Some((addr, w, bytes)) = regions.get(j) else {
        return Err("missing guest region".into());
    };
    if (*addr, *w, bytes.len()) != (start, write, len) {
        return Err(format!("unexpected guest region {j}: got ({addr:#x}, {w}, {}), expected ({start:#x}, {write}, {len})",bytes.len()).into());
    }
    Ok(())
}

enum Private { Full, Window, Returned }

fn validate(
    ctx: &InvokeContext,
    config: &Config,
    metadata: &[SerializedAccountMetadata],
    regions: &[Region<'_>],
    private: Private,
) -> Result<Shape, Error> {
    let ix = ctx.transaction_context.get_current_instruction_context()?;
    let count = ix.get_number_of_instruction_accounts();
    if metadata.len() != count as usize {
        return Err(InstructionError::InvalidInstructionData.into());
    }
    let stack=config.stack_size();
    let heap=ctx.get_compute_budget().heap_size as usize;
    match private{
        Private::Full=>{
            check_segment(regions,0,MM_STACK_START,stack,true)?;
            check_segment(regions,1,MM_HEAP_START,heap,true)?;
        },
        Private::Returned=>{
            check_segment(regions,0,MM_STACK_START,0,true)?;
            check_segment(regions,1,MM_HEAP_START,0,true)?;
            if stack!=262144 || !(32768..=262144).contains(&heap){return Err("C91 private shape".into())}
        },
        Private::Window=>{
            let (start,w,data)=regions.first().ok_or("C91 missing stack")?;
            if stack!=262144 || !w || *start<MM_STACK_START || start%64!=0 ||
                data.is_empty() || data.len()%64!=0 ||
                start.checked_add(data.len()as u64).is_none_or(|x|x>MM_STACK_START+stack as u64){
                return Err("C91 invalid stack".into())
            }
            check_segment(regions,1,MM_HEAP_START,heap,true)?;
        }
    }
    let mut layout = Shape {
        meta: Vec::new(),
        accounts: Vec::new(),
        params: Vec::new(),
    };
    let mut start = MM_INPUT_START;
    let mut end = start + 8;
    let mut j = 2;
    for i in 0..count {
        let md = &metadata[i as usize];
        if let Some(orig) = ix.is_instruction_account_duplicate(i)? {
            if md.vm_data_addr != metadata[orig as usize].vm_data_addr {
                return Err(InstructionError::DuplicateAccountOutOfSync.into());
            }
            end += 8;
            continue;
        }
        if md.vm_addr != end || md.vm_data_addr != end + 88 {
            return Err(InstructionError::InvalidAccountData.into());
        }
        end = md.vm_data_addr;
        check_segment(regions, j, start, (end - start) as usize, true)?;
        let base = layout.params.len();
        layout.params.extend_from_slice(&regions[j].2);
        layout.meta.push(base..layout.params.len());
        let acct = ix.try_borrow_instruction_account(i)?;
        let len = acct.get_data().len();
        if len > md.original_data_len + RESERVE {
            return Err(InstructionError::InvalidRealloc.into());
        }
        let writable = acct.can_data_be_changed().is_ok();
        check_segment(regions, j + 1, end, len, writable)?;
        if !writable && acct.get_data() != regions[j + 1].2.as_ref() {
            return Err(acct.can_data_be_changed().unwrap_err().into());
        }
        layout.accounts.push((j + 1, i));
        // Direct serialization reserves a full 8 bytes, of which only the
        // alignment suffix appears in the following guest metadata region.
        let pad = md.original_data_len.next_multiple_of(ABI_ALIGN) - md.original_data_len;
        layout
            .params
            .resize(layout.params.len() + ABI_ALIGN - pad, 0);
        start = end + md.original_data_len as u64 + RESERVE as u64;
        end = start + pad as u64 + 8;
        j += 2;
    }
    end = (end + 8 + ix.get_instruction_data().len() as u64 + 32).next_multiple_of(8)
        + 8 * u64::from(count);
    if j + 1 != regions.len() {
        return Err("unexpected guest region count".into());
    }
    check_segment(regions, j, start, (end - start) as usize, true)?;
    let base = layout.params.len();
    layout.params.extend_from_slice(&regions[j].2);
    layout.meta.push(base..layout.params.len());
    Ok(layout)
}

// A directly mapped caller's data writes occur during guest execution, unlike
// owner/lamports changes which are staged in metadata until CPI or final return.
// Restore only data the caller is actually allowed to write; never import
// lengths or permissions from wire flags as authority.
fn sync_data(ctx: &InvokeContext, shape: &Shape, regions: &[Region<'_>], markers:&[bool;515]) -> Result<(), Error> {
    let ix = ctx.transaction_context.get_current_instruction_context()?;
    for &(j, i) in &shape.accounts {
        let mut acct = ix.try_borrow_instruction_account(i)?;
        let bytes = regions[j].2.as_ref();
        if acct.get_data() != bytes {
            acct.get_data_mut()?.copy_from_slice(bytes);
        } else if markers[j] {
            // The native account guard checks both owner and permissions.
            // Request mutable access only after a reported guest write.
            acct.get_data_mut()?;
        }
    }
    Ok(())
}

pub fn finish(
    ctx: &mut InvokeContext,
    regions: &[Region<'_>],
    markers:&[bool;515],
    omitted:bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let cfg = config(ctx)?;
    let metadata = originals(ctx, &cfg)?;
    let shape = validate(ctx, &cfg, &metadata, regions,if omitted{Private::Returned}else{Private::Full})?;
    sync_data(ctx, &shape, regions, markers)?;
    let ix = ctx.transaction_context.get_current_instruction_context()?;
    deserialize_parameters(&ix, true, true, &shape.params, &metadata)?;
    Ok(())
}

// This frame owns only the temporary host mapping. CPI itself, including
// nested instructions, is responsible for all transaction frame changes.
struct Scope<'a, 'b, 'c> {
    ctx: &'a mut InvokeContext<'b, 'c>,
    height: usize,
}
impl Drop for Scope<'_, '_, '_> {
    fn drop(&mut self) {
        // Normally the child has already popped, even on instruction failure.
        // If unwinding from child code, discard any higher context as well.
        for _ in self.height..=self.ctx.get_stack_height().max(self.height) {
            self.ctx.memory_contexts.pop();
        }
    }
}

// A borrow is always a stable preimage, never a reference into the mutable
// syscall mapping. Compare after the mapping is gone. Permission-only changes
// still require a replacement on the wire, even if no copy is needed here.
fn publish(dst: &mut Region<'_>, writable: bool, data: &[u8]) -> bool {
    let bytes_changed = dst.2.as_ref() != data;
    let changed = dst.1 != writable || bytes_changed;
    dst.1 = writable;
    if bytes_changed {
        match &mut dst.2 {
            Cow::Borrowed(_) => dst.2 = Cow::Owned(data.to_vec()),
            Cow::Owned(bytes) => {
                bytes.clear();
                bytes.extend_from_slice(data);
            }
        }
    }
    changed
}


// No pointer outlives the aligned buffers or the borrow.
// Require live account keys and canonical guest addresses before selecting.
use std::sync::atomic::{AtomicU64,Ordering::Relaxed};
static OBS175:[AtomicU64;6]=[const { AtomicU64::new(0) };6];
pub(crate) fn report175(){
    let [n,all,used,done,checked,octets]=OBS175.each_ref().map(|v|v.load(Relaxed));
    eprintln!("C175_MAP {n} {all} {used} {done} {checked} {octets}");
}
fn legal175(p:&[usize;4],n:u64,total:usize)->bool{
    if !matches!(n,1|3|4) || !(5..=515).contains(&total) || total%2==0 {return false}
    p.iter().enumerate().all(|(k,&j)|if k<n as usize {
        j>=3 && j<total-1 && j%2==1 && !p[..k].contains(&j)
    } else {j==0})
}
fn key175(data:u64, prefix:&[u8], live:&[u8], md:&SerializedAccountMetadata)->bool{
    if prefix.len()<88 || live.len()!=32 {return false}
    let end=prefix.len();
    prefix[end-80..end-48]==*live && data==md.vm_data_addr &&
        data.checked_sub(80)==Some(md.vm_key_addr) &&
        data.checked_sub(48)==Some(md.vm_owner_addr) &&
        data.checked_sub(16)==Some(md.vm_lamports_addr)
}
fn pick175(ctx:&InvokeContext,regs:&[Region<'_>],m:&[SerializedAccountMetadata],shape:&Shape,ni:u64,p:[usize;4])->Option<[usize;4]> {
    if !legal175(&p,ni,regs.len()){return None}
    let ix=ctx.transaction_context.get_current_instruction_context().ok()?;
    for &j in &p[..ni as usize]{
        let &(index,i)=shape.accounts.get((j-3)/2)?;
        let acct=ix.try_borrow_instruction_account(i).ok()?;
        if index!=j || !key175(regs[j].0,&regs[j-1].2,acct.get_key().as_ref(),m.get(i as usize)?){return None}
    }
    Some(p)
}
#[cfg(test)]
mod proof175 {
    use super::*;
    #[test] fn indexes_and_aliases(){
        assert!(legal175(&[3,0,0,0],1,5));
        assert!(legal175(&[7,3,5,0],3,9));
        assert!(legal175(&[9,3,5,7],4,11));
        for p in [[1,0,0,0],[4,0,0,0],[5,0,0,0],[0,0,0,0],[3,3,0,0],[usize::MAX,0,0,0]]{
            assert!(!legal175(&p,1,5));
        }
        assert!(!legal175(&[7,7,3,0],3,9));
        assert!(!legal175(&[3,0,0,0],u64::MAX,9));
    }
    #[test] fn canonical_account_only(){
        let mut p=[0u8;96];p[16..48].fill(8);
        let md=SerializedAccountMetadata{vm_addr:8,original_data_len:16,vm_data_addr:96,vm_key_addr:16,vm_owner_addr:48,vm_lamports_addr:80};
        assert!(key175(96,&p,&[8;32],&md));
        assert!(!key175(96,&p,&[9;32],&md));
        assert!(!key175(97,&p,&[8;32],&md));
        assert!(!key175(96,&p[..64],&[8;32],&md));
        p[47]^=1; assert!(!key175(96,&p,&[8;32],&md));
    }
}

pub fn invoke(
    ctx: &mut InvokeContext,
    args: [u64; 5],
    ro_start: u64,
    ro: &[u8],
    regions: &mut [Region<'_>],
    dirty: &mut [bool],
    markers:&[bool;515],
    narrow:bool,
    picked:Option<[usize;4]>,
) -> Result<u64, Box<dyn std::error::Error>> {
    if ro_start != MM_BYTECODE_START || ro.is_empty() || ro.len() as u64 > MM_STACK_START - ro_start
    {
        return Err("expected a relocated sBPF-v0 program image".into());
    }
    let cfg = config(ctx)?;
    let metadata = originals(ctx, &cfg)?;
    let shape = validate(ctx, &cfg, &metadata, regions,if narrow{Private::Window}else{Private::Full})?;
    assert_eq!(dirty.len(), regions.len());
    let selected=picked.filter(|_|narrow).and_then(|p|pick175(ctx,regions,&metadata,&shape,args[2],p));
    if cfg!(save_observer) && selected.is_some(){
        OBS175[0].fetch_add(1,Relaxed);
        OBS175[1].fetch_add(shape.accounts.len() as u64,Relaxed);
        OBS175[2].fetch_add(args[2],Relaxed);
    }
    sync_data(ctx, &shape, regions, markers)?;
    let mut stack = AlignedMemory::<HOST_ALIGN>::from_slice(&regions[0].2);
    let mut heap = AlignedMemory::<HOST_ALIGN>::from_slice(&regions[1].2);
    let mut params = AlignedMemory::<HOST_ALIGN>::from_slice(&shape.params);
    let mut views = vec![
        MemoryRegion::new(&raw const *ro, ro_start),
        MemoryRegion::new(&raw mut *stack.as_slice_mut(), regions[0].0),
        MemoryRegion::new(&raw mut *heap.as_slice_mut(), MM_HEAP_START),
    ];
    {
        let ix = ctx.transaction_context.get_current_instruction_context()?;
        let mut remaining = params.as_slice_mut();
        let mut base = 0;
        for (n, offset) in shape.meta.iter().enumerate() {
            if selected.is_some_and(|p|!p.contains(&(3+2*n))) {continue;}
            let (_, rest) = remaining.split_at_mut(offset.start - base);
            let (part, rest) = rest.split_at_mut(offset.len());
            views.push(MemoryRegion::new(&raw mut *part, regions[2 + 2 * n].0));
            remaining = rest;
            base = offset.end;
            if let Some(&(j, i)) = shape.accounts.get(n) {
                let mut acct = ix.try_borrow_instruction_account(i)?;
                views.push(create_memory_region_of_account(&mut acct, regions[j].0)?);
            }
        }
    }
    // SAFETY: each view is immutable program memory, a disjoint slice of
    // stack/heap/parameters, or a direct account view constructed by Agave.
    // The original mapping and guards are scoped to the actual Rust CPI
    // syscall. That syscall is responsible for remapping on child realloc.
    // All local buffers outlive the guard, and none is touched while mapped.
    // Account access violations use the same transaction handler as vm.rs.
    let mapping = unsafe {
        MemoryMapping::new_with_access_violation_handler(
            views,
            &cfg,
            V,
            ctx.transaction_context.access_violation_handler(true, true),
        )?
    };
    let memory = MemoryContext::new(
        BpfAllocator::new(heap.len() as u64),
        metadata.clone(),
        mapping,
    );
    let value = {
        let height = ctx.get_stack_height();
        ctx.memory_contexts.push_placeholder();
        let scoped = Scope { ctx, height };
        scoped
            .ctx
            .memory_contexts
            .set_memory_context_abi_v1(memory)?;
        let [r1, r2, r3, r4, r5] = args;
        SyscallInvokeSignedRust::rust(scoped.ctx, r1, r2, r3, r4, r5)?
    };
    // Never retain or read pre-call direct pointers after child execution.
    // The live parent accounts are authoritative for bytes and permissions.
    dirty[0] = publish(&mut regions[0], true, stack.as_slice());
    if narrow && dirty[0]{return Err("stack write outside C91 contract".into())}
    dirty[1] = publish(&mut regions[1], true, heap.as_slice());
    if cfg!(save_observer) && selected.is_some(){ OBS175[3].fetch_add(1,Relaxed); }
    for (n, offset) in shape.meta.iter().enumerate() {
        let j = 2 + 2*n;
        if selected.is_some_and(|p| !p.contains(&(j+1))) {
            if cfg!(save_observer){assert_eq!(regions[j].2.as_ref(),&params.as_slice()[offset.clone()]);}
            continue;
        }
        dirty[j] = publish(&mut regions[j], true, &params.as_slice()[offset.clone()]);
    }
    let ix = ctx.transaction_context.get_current_instruction_context()?;
    for &(j, i) in &shape.accounts {
        if selected.is_some_and(|p|!p.contains(&j)) {
            if cfg!(save_observer) {
                let acct=ix.try_borrow_instruction_account(i)?;
                assert_eq!(regions[j].1,acct.can_data_be_changed().is_ok());
                assert_eq!(regions[j].2.as_ref(),acct.get_data());
                assert!(!dirty[j]);
                OBS175[4].fetch_add(1,Relaxed);
                OBS175[5].fetch_add(acct.get_data().len()as u64,Relaxed);
            }
            continue;
        }
        let acct = ix.try_borrow_instruction_account(i)?;
        let bytes = acct.get_data();
        if bytes.len() > metadata[i as usize].original_data_len + RESERVE {
            return Err(InstructionError::InvalidRealloc.into());
        }
        dirty[j] = publish(&mut regions[j], acct.can_data_be_changed().is_ok(), bytes);
    }
    Ok(value)
}

#[cfg(test)]
mod replacement_tests {
 use super::*;
 #[test] fn compare_full_region(){
    let mut d: Region<'_> = (20, false, Cow::Owned(vec![5; 262144]));
    assert!(!publish(&mut d,false,&vec![5;262144]));
    assert!(publish(&mut d,true,&vec![5;262144]));
    assert!(d.1);
    let mut bytes=vec![5;262144];bytes[262143]=7;
    assert!(publish(&mut d,true,&bytes));assert_eq!(d.2.as_ref(),bytes.as_slice());
    assert!(publish(&mut d,true,&[]));assert!(d.2.is_empty());
    assert!(!publish(&mut d,true,&[]));assert!(publish(&mut d,false,&[0;137]));
    assert_eq!(d.2.len(),137);assert!(!d.1);assert_eq!(d.0,20);
 }

 #[test]
 fn permission_changes_keep_the_borrow_and_mark_the_reply() {
    let raw = vec![11u8; 4096];
    let before = &raw[16..1040];
    let mut dst: Region<'_> = (42, false, Cow::Borrowed(before));
    let copied = before.to_vec();
    for (writable, expected) in [(false, false), (true, true), (true, false), (false, true)] {
        assert_eq!(publish(&mut dst, writable, &copied), expected);
        assert_eq!((dst.0, dst.1), (42, writable));
        assert!(matches!(&dst.2, Cow::Borrowed(s) if std::ptr::eq(*s, before)));
    }
 }

 #[test]
 fn changed_reply_owns_its_bytes_and_leaves_the_preimage_intact() {
    let raw = vec![5; 262144];
    let mut dst: Region<'_> = (20, true, Cow::Borrowed(&raw));
    let suspended = dst.clone();
    let mut live = raw.clone();
    live[262143] ^= 2;
    assert!(publish(&mut dst, true, &live));
    assert!(matches!(&dst.2, Cow::Owned(_)));
    assert_eq!(dst.2.as_ref(), live.as_slice());
    let owned_ptr = dst.2.as_ptr();
    live.fill(9);
    assert_eq!(dst.2[262143], 7);
    assert_eq!(suspended.2[262143], 5);
    assert!(matches!(&suspended.2, Cow::Borrowed(s) if std::ptr::eq(*s, raw.as_slice())));
    assert!(publish(&mut dst, false, &live[..137]));
    assert_eq!(dst.2.as_ptr(), owned_ptr);
    assert_eq!(dst.2.as_ref(), &live[..137]);
    assert!(!publish(&mut dst, false, &live[..137]));
    assert!(publish(&mut dst, false, &[]));
    assert!(dst.2.is_empty());
    assert!(raw.iter().all(|&b| b == 5));
 }

 #[test]
 fn empty_borrow_grows_without_caching_a_live_reference() {
    let mut dst: Region<'_> = (7, true, Cow::Borrowed(&[]));
    assert!(!publish(&mut dst, true, &[]));
    {
        let live = vec![3; 137];
        assert!(publish(&mut dst, false, &live));
    }
    assert!(matches!(&dst.2, Cow::Owned(_)));
    assert_eq!(dst.2.as_ref(), &[3; 137]);
    assert!(!dst.1);
 }
}
