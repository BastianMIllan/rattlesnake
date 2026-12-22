//! Diagnostic slot comparison. Only the adapted side loader cache
//! changes. Inputs come from its live instruction context. No network access.
use solana_instruction_error::InstructionError;
use solana_program_runtime::{
    
    invoke_context::InvokeContext,
    program_cache_entry::ProgramCacheEntry,
    serialization::serialize_parameters,
    solana_sbpf::{program::BuiltinFunctionDefinition, vm::ContextObject},
};
use solana_pubkey::Pubkey;
use solana_runtime::bank::Bank;
use solana_svm_log_collector::ic_logger_msg;
use std::{
    io::Write,
    path::PathBuf,
    process::Command,
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};
use tempfile::NamedTempFile;

pub const MEMO: Pubkey = Pubkey::from_str_const("MemoSq4gqABAXKb96qnH8TysNcWxMyWCqXgDLGmfcHr");
pub const TOKEN: Pubkey = Pubkey::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
pub static HITS: AtomicU64 = AtomicU64::new(0);
pub static STEPS: AtomicU64 = AtomicU64::new(0);
pub static TOKEN_HITS: AtomicU64 = AtomicU64::new(0);
pub static TOKEN_STEPS: AtomicU64 = AtomicU64::new(0);
pub static WRITES: AtomicU64 = AtomicU64::new(0);
static SETUP: OnceLock<(PathBuf, PathBuf, PathBuf)> = OnceLock::new();
const INPUT: u64 = 0x4_0000_0000;

fn hex_bytes(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

mod worker;
pub struct Session {
    _memo: NamedTempFile,
    _token: NamedTempFile,
}
impl Drop for Session {
    fn drop(&mut self) {
        let ok = worker::finish();
        if !std::thread::panicking() {
            assert!(ok, "worker shutdown failed");
        }
    }
}

#[derive(PartialEq, Eq)]
struct Output {
    units: u64,
    steps: u64,
    code: u64,
    messages: Vec<String>,
    regions: Vec<(u64, Vec<u8>)>,
}

fn run(plain: &[u8], budget: u64, program: Pubkey) -> Option<Output> {
    let (binary, memo, token) = SETUP.get()?;
    let reply =
        worker::run(binary, memo, token, plain, budget, program)?;
    if std::env::var_os("CHECK_SINGLE_AGAIN").is_some() && single(plain, budget, program)? != reply {
        eprintln!("worker and one-shot output differ");
        return None;
    }
    Some(reply)
}

fn single(plain: &[u8], budget: u64, program: Pubkey) -> Option<Output> {
    let (binary, memo, token) = SETUP.get()?;
    let elf = if program == MEMO { memo } else { token };
    let mut case = NamedTempFile::new().ok()?;
    for n in [budget, 32768, plain.len() as u64] {
        case.write_all(&n.to_le_bytes()).ok()?;
    }
    case.write_all(plain).ok()?;
    case.flush().ok()?;
    let result = Command::new(binary)
        .arg("jit-show")
        .arg(elf)
        .arg(case.path())
        .env("MAINNET", "1")
        .env("JIT_METER", "1")
        .env("REGION_REPORT", "0")
        .env("MATERIALIZE", "0")
        .output()
        .ok()?;
    if !result.status.success() {
        return None;
    }
    let out = std::str::from_utf8(&result.stdout).ok()?;
    let lines: Vec<_> = out.lines().collect();
    if lines.len() != 3 || !lines[0].starts_with("1 ") || !lines[0].ends_with(" 1") {
        return None;
    }
    let words: Vec<_> = lines[1].split_whitespace().collect();
    if !matches!(words.len(), 7 | 9) || words[..2] != ["1", "E"] || words[4..6] != ["-", "0"] {
        return None;
    }
    let units: u64 = words[3].parse().ok()?;
    let code = words[2].parse().ok()?;
    if units == 0 || units > budget {
        return None;
    }
    let mut messages = vec![];
    if words.len() == 9 {
        if words[7] != "L" {
            return None;
        }
        for h in words[8].split(',') {
            let message = String::from_utf8(hex_bytes(h)?).ok()?;
            if !message.starts_with("Program log: ") {
                return None;
            }
            messages.push(message);
        }
    }
    let mut regions = vec![];
    for region in lines[2].strip_prefix("M ")?.split_whitespace() {
        let (addr, bytes) = region.split_once(':')?;
        regions.push((u64::from_str_radix(addr, 16).ok()?, hex_bytes(bytes)?));
    }
    let stderr = std::str::from_utf8(&result.stderr).ok()?;
    let fields: Vec<_> = stderr
        .lines()
        .find(|s| s.starts_with("case 1 "))?
        .split_whitespace()
        .collect();
    if fields.len() != 8
        || fields[2] != "units"
        || fields[4] != "compiled"
        || fields[3].parse::<u64>().ok()? != units
    {
        return None;
    }
    let steps: u64 = fields[5].parse().ok()?;
    if steps > units {
        return None;
    }
    Some(Output {
        units,
        steps,
        code,
        messages,
        regions,
    })
}

fn invoke(ctx: &mut InvokeContext) -> Result<(), InstructionError> {
    let ix = ctx.transaction_context.get_current_instruction_context()?;
    let program = *ix.get_program_key()?;
    let count = ix.get_number_of_instruction_accounts();
    let data = ix.get_instruction_data();
    // Recheck the complete domain at dispatch. No retry on a VM error.
    if !route(ctx)? {return Err(InstructionError::UnsupportedProgramId);}
    let ordinary=program==TOKEN && count==3;
    // The runner's input is flat ABI v1. Its mainnet path splits it back
    // into metadata and separate account regions before guest execution.
    let ser = serialize_parameters(&ix, false, false, true)?; let (serialized, meta, ix_address) = (ser.parameter_bytes,ser.accounts_metadata,ser.instruction_data_offset);
    let before = serialized.as_slice();
    let data_at = ix_address
        .checked_sub(INPUT as usize)
        .ok_or(InstructionError::InvalidInstructionData)?;
    if before.get(
        data_at
            ..data_at
                .checked_add(data.len())
                .ok_or(InstructionError::InvalidInstructionData)?,
    ) != Some(data)
    {
        return Err(InstructionError::InvalidInstructionData);
    }
    let budget = ctx.get_remaining();
    let out = run(before, budget, program).ok_or(InstructionError::ProgramFailedToComplete)?;
    let invalid = InstructionError::InvalidAccountData;
    if out.regions.len() != 2 * meta.len() + 1
        || (program == MEMO
            && (out.messages.len() != 1
                || (out.code != 0
                    && InstructionError::from(out.code)
                        != InstructionError::InvalidInstructionData)))
    {
        return Err(invalid);
    }
    // Require the exact expected segmentation. The only accepted writes
    // are the two SPL amounts, each on its own distinct writable account.
    let mut cursor = INPUT;
    for (i, (addr, bytes)) in out.regions.iter().enumerate() {
        if *addr != cursor {
            return Err(invalid);
        }
        let start = usize::try_from(cursor - INPUT).map_err(|_| invalid.clone())?;
        let stop = if i % 2 == 1 {
            start + meta[i / 2].original_data_len
        } else if i / 2 < meta.len() {
            (meta[i / 2].vm_data_addr - INPUT) as usize
        } else {
            before.len()
        };
        let original = before.get(start..stop).ok_or(invalid.clone())?;
        if bytes.len() != original.len() {
            return Err(invalid);
        }
        if program == TOKEN && out.code == 0 && (i == 1 || i == if ordinary { 3 } else { 5 }) {
            if bytes.len() != 165 || original[..64] != bytes[..64] || original[72..] != bytes[72..]
            {
                return Err(invalid);
            }
        } else if bytes != original {
            return Err(invalid);
        }
        cursor += bytes.len() as u64 + if i % 2 != 0 { 10240 } else { 0 };
    }
    ctx.transaction_context.compute_meter
        .consume_checked(out.units)
        .map_err(|_| InstructionError::ComputationalBudgetExceeded)?;
    let log = ctx.get_log_collector();
    for message in out.messages {
        ic_logger_msg!(log, "{}", message);
    }
    ic_logger_msg!(
        log,
        "Program {} consumed {} of {} compute units",
        program,
        out.units,
        budget
    );
    if out.steps == 0 {
        return Err(invalid);
    }
    if program == MEMO {
        HITS.fetch_add(1, Ordering::Relaxed);
        STEPS.fetch_add(out.steps, Ordering::Relaxed);
        // Propagate the error returned by the loaded Memo program after
        // validating memory and accounting for the actual charge and log.
        return if out.code == 0 {
            Ok(())
        } else {
            Err(InstructionError::from(out.code))
        };
    }
    TOKEN_HITS.fetch_add(1, Ordering::Relaxed);
    TOKEN_STEPS.fetch_add(out.steps, Ordering::Relaxed);
    if out.code != 0 {
        return Err(InstructionError::from(out.code));
    }
    let mut source = ix.try_borrow_instruction_account(0)?;
    let mut dest = ix.try_borrow_instruction_account(if ordinary { 1 } else { 2 })?;
    if source.get_key() == dest.get_key()
        || source.get_owner() != &TOKEN
        || dest.get_owner() != &TOKEN
        || !source.is_writable()
        || !dest.is_writable()
    {
        return Err(invalid);
    }
    let amount = |b: &[u8]| u64::from_le_bytes(b[64..72].try_into().unwrap());
    let value = u64::from_le_bytes(data[1..9].try_into().unwrap());
    let after_src = &out.regions[1].1;
    let after_dst = &out.regions[if ordinary { 3 } else { 5 }].1;
    if amount(source.get_data()).checked_sub(value) != Some(amount(after_src))
        || amount(dest.get_data()).checked_add(value) != Some(amount(after_dst))
    {
        return Err(invalid);
    }
    let src = source.get_data_mut()?;
    let dst = dest.get_data_mut()?;
    src[64..72].copy_from_slice(&after_src[64..72]);
    dst[64..72].copy_from_slice(&after_dst[64..72]);
    WRITES.fetch_add(1, Ordering::Relaxed);
    Ok(())
}



// Only the two public fixture images are staged here. Keep the exact same
// private file ownership, lifetime and worker loader path as the disk case.
// Timed runs with an explicit directory fail if it cannot be used. This
// keeps an unavailable staging configuration out of the comparison.
fn stage_images(memo: &[u8], token: &[u8]) -> std::io::Result<Session> {
    let tmpfs = true;
    let make = || {
        if tmpfs {
            NamedTempFile::new_in("/dev/shm")
        } else {
            NamedTempFile::new()
        }
    };
    let mut me = make()?;
    let mut te = make()?;
    me.write_all(memo)?;
    te.write_all(token)?;
    Ok(Session {
        _memo: me,
        _token: te,
    })
}


use solana_account::ReadableAccount;
use solana_program_runtime::solana_sbpf::declare_builtin_function;
use std::sync::{Mutex,atomic::Ordering::Relaxed};
static SESSION: Mutex<Option<Session>>=Mutex::new(None);
static PASSES: AtomicU64 = AtomicU64::new(0);
static ATTEMPTS: AtomicU64 = AtomicU64::new(0);

// The current worker reports only completed calls. Longer escaped or
// multibyte Memo text can exceed the budget even at the nominal cutoff.
// Leave these inputs on the stock path before any worker attempt.
fn memo_domain(data: &[u8]) -> bool {
    data.len() <= 8
        || (data.len() <= 80
            && data
                .iter()
                .all(|&b| matches!(b, 32..=126) && b != 34 && b != 92))
}

// Borrowing an unchanged amount mutably still marks the account as touched.
// Defer both zero-transfer forms to the original loader before guest selection.
fn positive_transfer(n: u16, data: &[u8]) -> Option<(u16, u16)> {
    let positions = match (n, data.len(), data.first()) {
        (3, 9, Some(3)) => (1, 2),
        (4, 10, Some(12)) => (2, 3),
        _ => return None,
    };
    let value = u64::from_le_bytes(data[1..9].try_into().unwrap());
    (value != 0).then_some(positions)
}

#[cfg(test)]
mod tests115 {
    use super::positive_transfer;

    fn check(n: u16, tag: u8, expected: (u16, u16)) {
        for amount in [0u64, 1, u64::MAX] {
            let mut data = vec![tag];
            data.extend_from_slice(&amount.to_le_bytes());
            if tag == 12 {
                // A nonzero mint-decimals byte cannot make amount zero positive.
                data.push(9);
            }
            assert_eq!(positive_transfer(n, &data), (amount > 0).then_some(expected));
            for i in 0..data.len() {
                assert_eq!(positive_transfer(n, &data[..i]), None);
            }
            for bad in [0, n - 1, n + 1, u16::MAX] {
                assert_eq!(positive_transfer(bad, &data), None);
            }
            let mut malformed = data.clone();
            malformed[0] = if tag == 12 { 3 } else { 12 };
            assert_eq!(positive_transfer(n, &malformed), None);
            data.push(0);
            assert_eq!(positive_transfer(n, &data), None);
        }
    }

    #[test]
    fn ordinary_zero_and_boundaries() {
        check(3, 3, (1, 2));
    }

    #[test]
    fn checked_zero_and_boundaries() {
        check(4, 12, (2, 3));
    }
}

// Account rights come from the bank's live instruction context, including CPI.
// Only allow the subset for which the worker fully validates all writes.
fn route(ctx: &InvokeContext) -> Result<bool, InstructionError> {
    let ix=ctx.transaction_context.get_current_instruction_context()?;
    let program=*ix.get_program_key()?;
    if ctx.get_compute_budget().heap_size!=32768 {return Ok(false);}
    let n=ix.get_number_of_instruction_accounts();
    let data=ix.get_instruction_data();
    if program==MEMO {
        return Ok(ctx.get_stack_height()==1 && n==0 && memo_domain(data)
            && ix.get_program_owner()?==solana_sdk_ids::bpf_loader::id()
            && ctx.get_remaining()>=32768);
    }
    if program!=TOKEN || ix.get_program_owner()?!=solana_sdk_ids::bpf_loader_upgradeable::id()
        || ctx.get_remaining()<4096 || !(1..=4).contains(&ctx.get_stack_height()) {return Ok(false);}
    let Some((dst,auth))=positive_transfer(n,data) else {return Ok(false);};
    for i in 0..n {
        for j in 0..i {if ix.get_key_of_instruction_account(i)?==ix.get_key_of_instruction_account(j)?{return Ok(false);}}
    }
    if !ix.is_instruction_account_signer(auth)? || !ix.is_instruction_account_writable(0)?
        || !ix.is_instruction_account_writable(dst)? || !ix.try_borrow_instruction_account(auth)?.get_data().is_empty() {
        return Ok(false);
    }
    let mut mint=[0u8;32];
    for i in [0,dst] {
        let a=ix.try_borrow_instruction_account(i)?;
        let b=a.get_data();
        if *a.get_owner()!=TOKEN || b.len()!=165 || b[108]!=1 || b[72..76]!=[0;4] || b[109..113]!=[0;4] {return Ok(false);}
        if i==0 {
            if b[32..64]!=ix.get_key_of_instruction_account(auth)?.to_bytes(){return Ok(false);}
            mint.copy_from_slice(&b[..32]);
        }else if b[..32]!=mint {return Ok(false);}
    }
    if n==4 {
        let m=ix.try_borrow_instruction_account(1)?;
        if *m.get_owner()!=TOKEN || m.get_data().len()!=82 || m.get_data()[45]!=1 ||
           m.get_key().to_bytes()!=mint || m.get_data()[44]!=data[9] {return Ok(false);}
    }
    Ok(true)
}
declare_builtin_function!(
    Mixed,
    fn rust(
        ctx: &mut InvokeContext<'static, 'static>,
        a: u64,
        b: u64,
        c: u64,
        d: u64,
        e: u64,
    ) -> Result<u64, Box<dyn std::error::Error>> {
        if crate::pump::enabled() && *ctx.transaction_context.get_current_instruction_context()?.get_program_key()?==crate::pump::ID {
            return crate::pump::invoke(ctx);
        }
        if !route(ctx)? {
            PASSES.fetch_add(1, Relaxed);
            return solana_bpf_loader_program::Entrypoint::rust(ctx, a, b, c, d, e);
        }
        ATTEMPTS.fetch_add(1, Relaxed);
        invoke(ctx)?;
        Ok(0)
    }
);


// Fixture explicitly pinned to two read-only images and read-only executable references.
// Never treat mutable programs or a different ELF as interchangeable with this capture.
pub fn bind(bank:&Bank) {
    let Some(runner)=std::env::var_os("SLOT_WORKER") else{return};
    let mut lock=SESSION.lock().unwrap();
    let session=&mut *lock;
    let processor=bank.get_transaction_processor();
    let m=bank.get_account(&MEMO).expect("Memo missing");
    let tp=bank.get_account(&TOKEN).expect("P-Token missing");
    let tid=Pubkey::from_str_const("3gvYRKWyXRR9xKWe1ZjPhLY5ZJRN7KDB4rFZFGoJfFk2");
    let t=bank.get_account(&tid).expect("ProgramData missing");
    assert!(m.executable() && tp.executable() && !t.executable());
    assert_eq!(*m.owner(),solana_sdk_ids::bpf_loader::id());
    assert_eq!(*tp.owner(),solana_sdk_ids::bpf_loader_upgradeable::id());
    assert_eq!(tp.owner(),t.owner());
    assert_eq!(&tp.data()[..4],&2u32.to_le_bytes());
    assert_eq!(&tp.data()[4..],tid.as_ref());
    assert_eq!(&t.data()[..4],&3u32.to_le_bytes());
    assert!(u64::from_le_bytes(t.data()[4..12].try_into().unwrap())<bank.slot());
    use sha2::{Digest,Sha256};
    assert_eq!(format!("{:x}",Sha256::digest(m.data())),"f520eaf096361abbb9639ea4dc3e5388a87b9330e121f476607b87c46ef67954");
    assert_eq!(format!("{:x}",Sha256::digest(&t.data()[45..])),"8190d3f7ceb6cb7a7a8d8924bff89f9f611e15ce1f806f2b6237f3311a98f697");
    assert_eq!(format!("{:x}",Sha256::digest(std::fs::read(&runner).unwrap())),"cc1a4d0f2738eb17252d9fb0b288c8bfa7ec11f703fd335f725aa975b9cd541e");
    if session.is_none() {
        let sess = stage_images(m.data(), &t.data()[45..]).unwrap();
        SETUP
            .set((
                PathBuf::from(runner),
                sess._memo.path().to_path_buf(),
                sess._token.path().to_path_buf(),
            ))
            .expect("one worker");
        *session = Some(sess);
    } else {
        let s = session.as_ref().unwrap();
        assert!(std::fs::read(s._memo.path()).unwrap() == m.data());
        assert!(std::fs::read(s._token.path()).unwrap() == t.data()[45..]);
    }
    for loader in [
        solana_sdk_ids::bpf_loader::id(),
        solana_sdk_ids::bpf_loader_upgradeable::id(),
    ] {
        processor
            .global_program_cache
            .write()
            .unwrap()
            .remove_programs(std::iter::once(loader));
        processor.add_builtin(
            loader,
            ProgramCacheEntry::new_builtin(Mixed::register),
        );
    }
}
pub fn counts() -> [u64; 6] {
    [&PASSES, &ATTEMPTS, &HITS, &TOKEN_HITS, &STEPS, &TOKEN_STEPS].map(|v| v.load(Relaxed))
}

pub fn finish() {
    let mut session=SESSION.lock().unwrap();
    let [_,attempts,memos,tokens,_,_]=counts();
    assert_eq!(attempts,memos+tokens);
    if std::env::var_os("SLOT_WORKER").is_some(){
        assert!(attempts>0 && session.is_some());
        drop(session.take());
    } else { assert_eq!(counts(),[0u64;6]); }
}
pub(crate) fn child_check(cpu:usize)->usize{worker::child_check(cpu)}

// C129 analysis only. The labels describe what Mixed would select.
// The only executing engine in this control is the original stock loader.
static SELECTED: [AtomicU64;4]=[const { AtomicU64::new(0) };4];
static SELECTOR: OnceLock<()> = OnceLock::new();
fn selection(ctx:&InvokeContext)->Result<usize,InstructionError> {
    let key=*ctx.transaction_context.get_current_instruction_context()?.get_program_key()?;
    if key==crate::pump::ID {return Ok(1);}
    if !route(ctx)? {return Ok(0);}
    if key==MEMO {Ok(2)} else {assert_eq!(key,TOKEN); Ok(3)}
}
declare_builtin_function!(
    SelectionOnly,
    fn rust(
        ctx:&mut InvokeContext<'static,'static>,
        a:u64,b:u64,c:u64,d:u64,e:u64,
    )->Result<u64, Box<dyn std::error::Error>> {
        assert!(SELECTOR.get().is_some());
        #[cfg(save_observer)]
        let span={
            let ix=ctx.transaction_context.get_current_instruction_context()?;
            crate::measure::enter(ctx.get_stack_height() as usize,*ix.get_program_key()?,ix.get_instruction_data(),ctx.get_remaining())
        };
        let kind=selection(ctx)?;
        SELECTED[kind].fetch_add(1,Relaxed);
        let result=solana_bpf_loader_program::Entrypoint::rust(ctx,a,b,c,d,e);
        #[cfg(save_observer)]
        span.finish(kind as u8,ctx.get_remaining(),result.is_err());
        result
    }
);
pub fn selection_only(bank:&Bank) {
    assert!(!crate::pump::enabled() && SETUP.get().is_none());
    SELECTOR.get_or_init(||());
    let processor=bank.get_transaction_processor();
    for loader in [
        solana_sdk_ids::bpf_loader::id(),
        solana_sdk_ids::bpf_loader_upgradeable::id(),
    ] {
        processor
            .global_program_cache
            .write()
            .unwrap()
            .remove_programs(std::iter::once(loader));
        processor.add_builtin(
            loader,
            ProgramCacheEntry::new_builtin(SelectionOnly::register),
        );
    }
}

pub fn verify_selection() {
    let v=SELECTED.each_ref().map(|x|x.load(Relaxed));
    assert_eq!(v,[21471,1188,40,878]);
    assert_eq!(counts(),[0;6]);
    assert_eq!(crate::pump::counts(),[0;6]);
    eprintln!("C129 {v:?}");
}
