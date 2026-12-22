//! THROWAWAY prototype (unproved) for RSX_CROSS bit 32: the usual CPI.
//! `plan` makes every check of `cpi_common` up to the call in one go and has no side effect. If anything is unusual or would fail it
//! answers None, and the stock code starts from the beginning: it finds the error, the units and the log line of that error.
//! `carry_out` then does what the stock code does after its checks, in the same order.
#![allow(clippy::all, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
use {
    super::*,
    crate::memory_context::MemoryContext,
    solana_sbpf::{
        cross::{self, broken, count, on},
        memory_region::MemoryRegion,
    },
    solana_transaction_context::instruction_accounts::InstructionAccount,
    std::{borrow::Cow, cell::Cell, mem::MaybeUninit},
};

const RUST: u8 = 1;
const METAS: usize = 64;
const INFOS: usize = 128;

#[inline(always)]
unsafe fn w(p: *const u8, at: usize) -> u64 {
    unsafe { p.add(at).cast::<u64>().read_unaligned() }
}
#[inline(always)]
unsafe fn w4(p: *const u8) -> [u64; 4] {
    unsafe { p.cast::<[u64; 4]>().read_unaligned() }
}
#[inline(always)]
fn aligned(p: *const u8) -> bool {
    p as usize & 7 == 0
}

/// program, stack and heap as plain ranges, everything else by the mapping's own search
struct Memory<'m> {
    area: [(u64, u64, u64, bool); 3],
    mapping: &'m MemoryMapping,
}
impl<'m> Memory<'m> {
    #[inline(always)]
    fn new(mapping: &'m MemoryMapping) -> Self {
        let a = |i| mapping.plain(i).unwrap_or((0, 0, 0, false));
        Memory { area: [a(0), a(1), a(2)], mapping }
    }
    /// host address of `len` > 0 bytes, None where `MemoryMapping::map` fails
    #[inline(always)]
    fn at(&self, addr: u64, len: u64, store: bool) -> Option<*mut u8> {
        let k = (addr >> 32).saturating_sub(1);
        if k < 3 {
            let (lo, host, n, writable) = self.area[k as usize];
            let off = addr.wrapping_sub(lo);
            if off <= n && len <= n - off && (writable || !store) {
                return Some((host + off) as *mut u8);
            }
        }
        self.mapping.probe(addr, len, store).map(|h| h as *mut u8)
    }
}

/// one account of the callee that is copied back and forth
#[derive(Clone, Copy)]
struct Account {
    /// the length in the caller's account info
    cell: *mut u64,
    cell_addr: u64,
    /// the header in the caller's parameters
    head: *mut u8,
    original_len: usize,
    data_addr: u64,
    region: u32,
    in_caller: IndexOfAccount,
    in_transaction: IndexOfAccount,
    writable: bool,
    update: bool,
}
struct Scratch {
    accounts: [MaybeUninit<Account>; METAS],
    dedup: [MaybeUninit<u8>; 256],
}
impl Scratch {
    #[inline(always)]
    fn new() -> Self {
        Scratch { accounts: [const { MaybeUninit::uninit() }; METAS], dedup: [const { MaybeUninit::uninit() }; 256] }
    }
}
struct Plan {
    /// compute units up to the entry in the instruction trace, and of everything before the call
    first: u64,
    units: u64,
    program: IndexOfAccount,
    callee: Vec<InstructionAccount>,
    /// length of the deduplication map in `Scratch`
    dedup: usize,
    data: (*const u8, usize),
    n: usize,
}

/// first words of the account keys
#[inline(always)]
fn ready(ic: &mut InvokeContext) {
    if ic.cross.keys.is_empty() {
        let accounts = ic.transaction_context.accounts();
        let n = ic.transaction_context.get_number_of_accounts();
        ic.cross.keys = (0..n).map(|i| unsafe { w(accounts.head(i).unwrap(), 0) }).collect();
        ic.cross.passed = vec![Cell::new(0); n as usize];
    }
}
/// `check_authorized_program` passes whatever the data is
#[cold]
#[inline(never)]
fn passes(ic: &InvokeContext, key: &Pubkey) -> bool {
    !solana_sdk_ids::bpf_loader_upgradeable::check_id(key) && check_authorized_program(key, &[], ic).is_ok()
}

#[inline(always)]
unsafe fn plan(ic: &InvokeContext, layout: u8, [ix_addr, infos_addr, infos_len, seeds_addr, seeds_len]: [u64; 5], out: &mut Scratch) -> Option<Plan> {
    unsafe {
        let tc = &*ic.transaction_context;
        let accounts = tc.accounts();
        let caller = tc.current_cross()?;
        let context: &MemoryContext = ic.memory_contexts.memory_context_abi_v1().ok()?;
        let (meta, hosts) = (&context.accounts_metadata[..], &context.hosts[..]);
        // the caller came in through the lean entry
        if hosts.len() != caller.accounts.len() || meta.len() != hosts.len() || !ic.check_aligned_fast() {
            return None;
        }
        let mem = Memory::new(&context.memory_mapping);
        let cost = ic.cost_fast();
        let unit = cost.cpi_bytes_per_unit;
        if unit == 0 {
            return None;
        }

        // ---- translate_instruction
        let rust = layout == RUST;
        let i = mem.at(ix_addr, if rust { 80 } else { 40 }, false)?;
        if !aligned(i) {
            return None;
        }
        let (program_id, metas_addr, nm, data_addr, nd) =
            if rust { (i.add(48), w(i, 0), w(i, 16), w(i, 24), w(i, 40)) } else { (mem.at(w(i, 0), 32, false)?, w(i, 8), w(i, 16), w(i, 24), w(i, 32)) };
        if nm > METAS as u64 || nd > MAX_INSTRUCTION_DATA_LEN as u64 {
            return None;
        }
        let size = if rust { 34 } else { 16 };
        let nothing = std::ptr::dangling_mut::<u64>().cast::<u8>();
        let metas = if nm == 0 { nothing } else { mem.at(metas_addr, nm * size, false)? };
        if !rust && !aligned(metas) {
            return None;
        }
        let data = if nd == 0 { nothing } else { mem.at(data_addr, nd, false)? };
        let first_units = cost.invoke_units + nd / unit + nm * 34 / unit;

        // ---- translate_signers
        let mut signers: [MaybeUninit<Pubkey>; MAX_SIGNERS] = [const { MaybeUninit::uninit() }; MAX_SIGNERS];
        let me = accounts.head(caller.program)?;
        if seeds_len > 0 {
            if seeds_len > MAX_SIGNERS as u64 {
                return None;
            }
            let list = mem.at(seeds_addr, seeds_len * 16, false)?;
            if !aligned(list) {
                return None;
            }
            for q in 0..seeds_len as usize {
                let (addr, n) = (w(list, 16 * q), w(list, 16 * q + 8));
                if n > MAX_SEEDS as u64 {
                    return None;
                }
                let one = if n == 0 { nothing } else { mem.at(addr, n * 16, false)? };
                if !aligned(one) {
                    return None;
                }
                let mut seeds: [&[u8]; MAX_SEEDS] = [&[]; MAX_SEEDS];
                for r in 0..n as usize {
                    let (addr, len) = (w(one, 16 * r), w(one, 16 * r + 8));
                    if len > 0 {
                        // longer seeds are an error, the stock code reports it
                        if len > 32 {
                            return None;
                        }
                        seeds[r] = std::slice::from_raw_parts(mem.at(addr, len, false)?, len as usize);
                    }
                }
                signers[q].write(crate::rsfast::create_program_address(&seeds[..n as usize], &*me.cast::<Pubkey>()).ok()?);
            }
        }
        let signed = |key: [u64; 4]| (0..seeds_len as usize).any(|q| w4(signers[q].as_ptr().cast()) == key);

        // ---- check_authorized_program, build_instruction_frame, verify_instruction_accounts
        let keys = &ic.cross.keys[..];
        let find = |key: *const u8| -> Option<usize> {
            let k = w4(key);
            let mut from = 0;
            loop {
                let t = from + keys[from..].iter().position(|x| *x == k[0])?;
                if w4(accounts.head(t as u16).unwrap_unchecked()) == k {
                    return Some(t);
                }
                from = t + 1;
            }
        };
        let in_caller = |t: usize| -> Option<usize> {
            let i = *caller.dedup.get(t)? as usize;
            (i < caller.accounts.len()).then_some(i)
        };
        let program = find(program_id)?;
        in_caller(program)?;
        let passed = &ic.cross.passed[program];
        if passed.get() == 0 {
            passed.set(1 + !passes(ic, &*accounts.head(program as u16)?.cast::<Pubkey>()) as u8);
        }
        if passed.get() != 1 {
            return None;
        }
        let nm = nm as usize;
        let mut callee: Vec<InstructionAccount> = Vec::with_capacity(nm);
        let dedup_len = keys.len().min(solana_transaction_context::MAX_ACCOUNTS_PER_TRANSACTION);
        const _: () = assert!(solana_transaction_context::MAX_ACCOUNTS_PER_TRANSACTION <= 256);
        out.dedup.as_mut_ptr().cast::<u8>().write_bytes(u8::MAX, dedup_len);
        let dedup: &mut [u8] = std::slice::from_raw_parts_mut(out.dedup.as_mut_ptr().cast(), dedup_len);
        let mut duplicates = false;
        for j in 0..nm {
            let m = metas.add(j * size as usize);
            let (key, signer, writable) = if rust { (m, *m.add(32), *m.add(33)) } else { (mem.at(w(m, 0), 32, false)?, *m.add(9), *m.add(8)) };
            if signer > 1 || writable > 1 {
                return None;
            }
            let t = find(key)?;
            let first = dedup.get_mut(t)?;
            let mut a = InstructionAccount::new(t as u16, signer != 0, writable != 0);
            if (*first as usize) < callee.len() {
                duplicates = true;
                let f = &mut callee[*first as usize];
                if !broken(7) {
                    f.set_is_signer(f.is_signer() || a.is_signer());
                    f.set_is_writable(f.is_writable() || a.is_writable());
                }
                a = *f;
            } else {
                *first = callee.len() as u8;
            }
            callee.push(a);
        }
        if duplicates {
            solana_transaction_context::transaction::TransactionContext::replicate_account_flags(&mut callee, dedup);
        }

        // ---- translate_accounts
        let info_size = if rust { 48u64 } else { 56 };
        if infos_len > INFOS as u64 || infos_addr.saturating_add(infos_len * info_size) >= ebpf::MM_INPUT_START {
            return None;
        }
        let infos = if infos_len == 0 { nothing } else { mem.at(infos_addr, infos_len * info_size, false)? };
        if !aligned(infos) {
            return None;
        }
        let mut units = first_units + infos_len * ACCOUNT_INFO_BYTE_SIZE as u64 / unit;
        let ni = infos_len as usize;
        let mut words: [MaybeUninit<u64>; INFOS] = [const { MaybeUninit::uninit() }; INFOS];
        let mut places: [MaybeUninit<*const u8>; INFOS] = [const { MaybeUninit::uninit() }; INFOS];
        let mut guess = 0usize;
        for k in 0..ni {
            // every key has to be readable, also those that are not used; most infos stand in the order of the caller's accounts
            let addr = w(infos, k * info_size as usize);
            let p = match meta.get(guess) {
                Some(m) if m.vm_key_addr == addr => hosts[guess].head.add(8).cast_const(),
                _ => match meta.iter().position(|m| m.vm_key_addr == addr) {
                    Some(g) => {
                        guess = g;
                        hosts[g].head.add(8).cast_const()
                    }
                    None => mem.at(addr, 32, false)?.cast_const(),
                },
            };
            guess += 1;
            words[k].write(w(p, 0));
            places[k].write(p);
        }
        let words: &[u64] = std::slice::from_raw_parts(words.as_ptr().cast(), ni);
        let mut n = 0;
        for j in 0..nm {
            let a = callee[j];
            let t = a.index_in_transaction;
            if dedup[t as usize] as usize != j {
                continue;
            }
            let ci = in_caller(t as usize)?;
            let c = caller.accounts[ci];
            let fields = accounts.head(t)?;
            let key = w4(fields);
            // privileges
            if a.is_writable() && !c.is_writable() {
                return None;
            }
            if a.is_signer() && !c.is_signer() && !signed(key) {
                return None;
            }
            if !accounts.free(t) {
                return None;
            }
            if tc.executable_fast(t)? {
                units += w(fields, 80) / unit;
                continue;
            }
            let mut from = 0;
            let k = loop {
                let k = from + words[from..].iter().position(|x| *x == key[0])?;
                if w4(places[k].assume_init()) == key {
                    break k;
                }
                from = k + 1;
            };
            let info = infos.add(k * info_size as usize);
            let m = &meta[ci];
            if w(info, 0) != m.vm_key_addr {
                return None;
            }
            let (cell_addr, cell) = if rust {
                let lamports = w(info, 8).wrapping_add(24);
                let slice = w(info, 16).wrapping_add(24);
                let len = w(info, 16).wrapping_add(32);
                if w(info, 24) != m.vm_owner_addr || lamports >= ebpf::MM_INPUT_START || slice >= ebpf::MM_INPUT_START || len >= ebpf::MM_INPUT_START {
                    return None;
                }
                let l = mem.at(lamports, 8, false)?;
                let s = mem.at(slice, 16, false)?;
                if !aligned(l) || !aligned(s) || w(l, 0) != m.vm_lamports_addr || w(s, 0) != m.vm_data_addr {
                    return None;
                }
                (len, mem.at(len, 8, true)?)
            } else {
                let len = infos_addr + k as u64 * info_size + 16;
                if w(info, 32) != m.vm_owner_addr || w(info, 8) != m.vm_lamports_addr || w(info, 24) != m.vm_data_addr || len >= ebpf::MM_INPUT_START {
                    return None;
                }
                (len, mem.at(len, 8, true)?)
            };
            let len = w(cell, 0);
            if len as usize > m.original_data_len.saturating_add(MAX_PERMITTED_DATA_INCREASE) {
                return None;
            }
            units += if broken(8) { 0 } else { len / unit };
            out.accounts[n].write(Account {
                cell: cell.cast(),
                cell_addr,
                head: hosts[ci].head,
                original_len: m.original_data_len,
                data_addr: m.vm_data_addr,
                region: hosts[ci].region,
                in_caller: ci as u16,
                in_transaction: t,
                writable: a.is_writable(),
                update: a.is_writable(),
            });
            n += 1;
        }
        if units > tc.compute_meter.get_remaining() {
            return None;
        }
        Some(Plan { first: first_units, units, program: program as u16, callee, dedup: dedup_len, data: (data, nd as usize), n })
    }
}

/// `update_callee_account` with virtual_address_space_adjustments and account_data_direct_mapping
#[inline(never)]
unsafe fn sync(tc: &solana_transaction_context::transaction::TransactionContext, a: &Account) -> Result<bool, Error> {
    count(12);
    let instruction = tc.get_current_instruction_context()?;
    let mut account = instruction.try_borrow_instruction_account(a.in_caller)?;
    let (owner, lamports, len) = unsafe { (a.head.add(40).cast::<[u8; 32]>().read(), w(a.head, 72), a.cell.read_unaligned() as usize) };
    let mut update = false;
    if account.get_lamports() != lamports {
        account.set_lamports(lamports)?;
    }
    if account.get_data().len() != len {
        account.set_data_length(len)?;
        update = true;
    }
    if account.get_owner().to_bytes() != owner {
        account.set_owner(&owner)?;
        update = true;
    }
    Ok(update)
}

#[inline(always)]
unsafe fn carry_out<S: SyscallInvokeSigned>(ic: &mut InvokeContext, p: Plan, scratch: &mut Scratch, args: [u64; 5]) -> Result<u64, Error> {
    unsafe {
        let list: &mut [Account] = std::slice::from_raw_parts_mut(scratch.accounts.as_mut_ptr().cast(), p.n);
        let dedup: &[u8] = std::slice::from_raw_parts(scratch.dedup.as_ptr().cast(), p.dedup);
        // an error of `configure_instruction_at_index` comes before the rest of the charge
        ic.transaction_context.compute_meter.consume_unchecked(p.first);
        let caller_index = ic.transaction_context.get_current_instruction_index()?;
        let at = ic.transaction_context.get_instruction_trace_length();
        let data = std::slice::from_raw_parts(p.data.0, p.data.1).to_vec();
        ic.transaction_context.configure_cross(at, p.program, p.callee, solana_transaction_context::transaction::Map::Lent(dedup), Cow::Owned(data), Some(caller_index as u16))?;
        ic.transaction_context.compute_meter.consume_unchecked(p.units - p.first);
        let mut checking = on(cross::CHECK).then(|| Copy::before::<S>(ic, args, list));

        // the caller's changes become visible to the callee
        let tc = &*ic.transaction_context;
        for a in list.iter_mut() {
            let fields = tc.accounts().head(a.in_transaction).unwrap();
            let h = a.head;
            let differ = (w(h, 40) ^ w(fields, 32)) | (w(h, 48) ^ w(fields, 40)) | (w(h, 56) ^ w(fields, 48)) | (w(h, 64) ^ w(fields, 56)) | (w(h, 72) ^ w(fields, 64)) | (a.cell.read_unaligned() ^ w(fields, 80));
            if differ != 0 && !broken(9) {
                a.update |= sync(tc, a)?;
            }
        }
        if let Some(c) = &checking {
            c.synced(ic, list);
        }

        let mut consumed = 0;
        match crate::cross::enter(ic, &mut consumed, None) {
            Some(r) => r?,
            None => ic.process_instruction_stock(&mut consumed, &mut ExecuteTimings::default())?,
        }

        // the callee's changes become visible to the caller
        let r = copy_back(ic, list);
        if let Some(c) = &mut checking {
            c.after(ic, &r, list);
        }
        r
    }
}
#[inline(always)]
unsafe fn copy_back(ic: &mut InvokeContext, list: &[Account]) -> Result<u64, Error> {
    unsafe {
        let tc = &*ic.transaction_context;
        let accounts = tc.accounts();
        let mapping = ic.memory_contexts.memory_mapping_mut()?;
        for a in list {
            if !accounts.free(a.in_transaction) {
                return Err(Box::new(InstructionError::AccountBorrowFailed));
            }
            if !a.writable {
                continue;
            }
            let fields = accounts.head(a.in_transaction).unwrap();
            // owner and lamports
            std::ptr::copy_nonoverlapping(fields.add(32), a.head.add(40), 40);
            let len = w(fields, 80);
            if len as usize > a.original_len.saturating_add(MAX_PERMITTED_DATA_INCREASE) {
                ic_msg!(ic, "Account data size realloc limited to {} in inner instructions", MAX_PERMITTED_DATA_INCREASE);
                return Err(Box::new(InstructionError::InvalidRealloc));
            }
            if a.cell.read_unaligned() != len && !broken(10) {
                a.cell.write_unaligned(len);
                mapping.mark_written(a.cell_addr, 8);
                a.head.add(80).cast::<u64>().write_unaligned(len);
            }
        }
        let caller = tc.current_cross().unwrap();
        let me = w4(accounts.head(caller.program).unwrap());
        for a in list {
            if !a.update {
                continue;
            }
            let fields = accounts.head(a.in_transaction).unwrap();
            let can = caller.accounts[a.in_caller as usize].is_writable() && w4(fields.add(32)) == me;
            let (_, data, len, writable) = accounts.data_region(a.in_transaction, can);
            let mut region = if writable {
                MemoryRegion::new(std::ptr::slice_from_raw_parts_mut(data, len), a.data_addr)
            } else {
                MemoryRegion::new(std::ptr::slice_from_raw_parts(data.cast_const(), len), a.data_addr)
            };
            region.access_violation_handler_payload = if can { Some(a.in_transaction) } else { None };
            mapping.replace_if_new(a.region as usize, region)?;
        }
        Ok(SUCCESS)
    }
}

/// None: nothing happened, the stock code has to do the whole system call
#[inline(always)]
pub(super) fn lean<S: SyscallInvokeSigned>(ic: &mut InvokeContext, args: [u64; 5]) -> Option<Result<u64, Error>> {
    if !on(cross::CPI) || S::LAYOUT == 0 {
        return None;
    }
    run::<S>(ic, args)
}
#[inline(never)]
fn run<S: SyscallInvokeSigned>(ic: &mut InvokeContext, args: [u64; 5]) -> Option<Result<u64, Error>> {
    ready(ic);
    if on(cross::CHECK) {
        check::<S>(ic, args);
    }
    // SAFETY: the plan holds addresses in guest memory and in the parameters of the caller, which stay where they are
    let mut scratch = Scratch::new();
    let Some(p) = (unsafe { plan(ic, S::LAYOUT, args, &mut scratch) }) else {
        count(10);
        return None;
    };
    count(11);
    Some(unsafe { carry_out::<S>(ic, p, &mut scratch, args) })
}

// ---------------------------------------------------------------- comparison with the stock functions (RSX_CROSS bit 20)
/// the plan against the stock steps, for the real arguments and for damaged ones
#[cold]
#[inline(never)]
fn check<S: SyscallInvokeSigned>(ic: &mut InvokeContext, args: [u64; 5]) {
    thread_local! { static SEED: Cell<u64> = const { Cell::new(0x2545_f491_4f6c_dd1d) }; }
    let rnd = |n: u64| {
        let mut x = SEED.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        SEED.set(x);
        (x >> 11) % n.max(1)
    };
    let (planned, good) = compare::<S>(ic, args);
    count(match (planned, good) { (true, _) => 44, (false, true) => 45, (false, false) => 46 });
    let load = |ic: &InvokeContext, addr: u64| ic.memory_contexts.memory_mapping().unwrap().probe(addr, 8, false).map(|h| unsafe { (h as *const u64).read_unaligned() });
    let [ix_addr, infos_addr, infos_len, seeds_addr, seeds_len] = args;
    let rust = S::LAYOUT == RUST;
    let info_size = if rust { 48 } else { 56 };
    for _ in 0..6 {
        // a word of one of the structures
        let word = match rnd(8) {
            0 => ix_addr + 8 * rnd(if rust { 10 } else { 5 }),
            1 | 2 => {
                let (list, n) = (load(ic, ix_addr + if rust { 0 } else { 8 }), load(ic, ix_addr + 16));
                let (Some(l), Some(n)) = (list, n) else { continue };
                if rust { l.wrapping_add(34 * rnd(n)).wrapping_add([0, 26, 32, 33][rnd(4) as usize]) } else { l.wrapping_add(16 * rnd(n)).wrapping_add([0, 8, 9][rnd(3) as usize]) }
            }
            3 | 4 => infos_addr.wrapping_add(info_size * rnd(infos_len)).wrapping_add(8 * rnd(info_size / 8)),
            5 | 6 if rust => {
                // the cells behind an account info
                let Some(rc) = load(ic, infos_addr.wrapping_add(48 * rnd(infos_len)).wrapping_add([8, 16][rnd(2) as usize])) else { continue };
                rc.wrapping_add([24, 32][rnd(2) as usize])
            }
            7 if seeds_len > 0 => {
                let a = seeds_addr.wrapping_add(16 * rnd(seeds_len));
                match (rnd(3), load(ic, a)) {
                    (0, _) | (_, None) => a + 8 * rnd(2),
                    (_, Some(b)) => b.wrapping_add(8 * rnd(4)),
                }
            }
            _ => 0,
        };
        let host = ic.memory_contexts.memory_mapping().unwrap().probe(word, 8, true).map(|h| h as *mut u64);
        let old = host.map(|h| unsafe { h.read_unaligned() });
        let mut changed = args;
        if let (Some(h), Some(o)) = (host, old) {
            let other = load(ic, infos_addr.wrapping_add(8 * rnd(infos_len * info_size / 8))).unwrap_or(0);
            let v = match rnd(9) {
                0 => o.wrapping_add(1),
                1 => o.wrapping_sub(1),
                2 => o.wrapping_add(8),
                3 => o ^ (1 << rnd(64)),
                4 => other,
                5 => 0,
                6 => o.wrapping_add(rnd(20000)),
                7 => o & !0xff | rnd(3),
                _ => o & !0xffff | rnd(2) << 8 | rnd(2),
            };
            unsafe { h.write_unaligned(v) };
        } else {
            let i = rnd(5) as usize;
            changed[i] = match rnd(4) {
                0 => args[i].wrapping_add(1),
                1 => args[i].wrapping_sub(1),
                2 => args[i].wrapping_add(8),
                _ => 0,
            };
        }
        // sometimes with few units left
        let meter = ic.transaction_context.compute_meter.get_remaining();
        if rnd(6) == 0 {
            ic.transaction_context.compute_meter.set_cross(rnd(3000));
        }
        let (planned, good) = compare::<S>(ic, changed);
        count(match (planned, good) { (true, _) => 47, (false, true) => 48, (false, false) => 49 });
        ic.transaction_context.compute_meter.set_cross(meter);
        if let (Some(h), Some(o)) = (host, old) {
            unsafe { h.write_unaligned(o) };
        }
    }
}
/// (the plan exists, the stock steps succeed). Leaves everything as it was.
fn compare<S: SyscallInvokeSigned>(ic: &mut InvokeContext, args: [u64; 5]) -> (bool, bool) {
    let [ix_addr, infos_addr, infos_len, seeds_addr, seeds_len] = args;
    let mut scratch = Scratch::new();
    let p = unsafe { plan(ic, S::LAYOUT, args, &mut scratch) };
    let meter = ic.transaction_context.compute_meter.get_remaining();
    let frame = ic.transaction_context.frame_cross();
    let logs = ic.get_log_collector().map(|l| {
        let l = l.borrow();
        (l.messages.len(), l.bytes_written, l.limit_warning)
    });
    let units = ic.cost_fast().invoke_units;
    let mut at_frame = 0;
    let stock = (|| -> Result<Vec<TranslatedAccount>, Error> {
        ic.consume_checked(units)?;
        let instruction = S::translate_instruction(ix_addr, ic)?;
        let program = *ic.transaction_context.get_current_instruction_context()?.get_program_key()?;
        let signers = translate_signers(&program, seeds_addr, seeds_len, ic)?;
        check_authorized_program(&instruction.program_id, &instruction.data, ic)?;
        at_frame = meter - ic.transaction_context.compute_meter.get_remaining();
        ic.build_instruction_frame(instruction)?;
        ic.verify_instruction_accounts(&signers)?;
        S::translate_accounts(infos_addr, infos_len, ic)
    })();
    let used = meter - ic.transaction_context.compute_meter.get_remaining();
    let good = stock.is_ok();
    if let Some(p) = &p {
        let Ok(stock) = &stock else { panic!("the plan exists, but stock says {:?}", stock.as_ref().err().map(|e| e.to_string())) };
        assert_eq!((p.first, p.units), (at_frame, used), "units");
        let next = ic.transaction_context.next_cross().expect("configured");
        assert_eq!(next.program, p.program);
        assert_eq!(next.accounts, &p.callee[..]);
        assert_eq!(next.dedup, unsafe { std::slice::from_raw_parts(scratch.dedup.as_ptr().cast::<u8>(), p.dedup) });
        assert_eq!(next.data, unsafe { std::slice::from_raw_parts(p.data.0, p.data.1) });
        assert_eq!(stock.len(), p.n, "number of accounts");
        for (k, s) in stock.iter().enumerate() {
            same_account(s, unsafe { scratch.accounts[k].assume_init_ref() });
        }
    }
    drop(stock);
    ic.transaction_context.compute_meter.set_cross(meter);
    if ic.transaction_context.next_cross().is_some() {
        ic.transaction_context.unconfigure_cross(frame);
    }
    if let (Some(l), Some((n, bytes, warning))) = (ic.get_log_collector(), logs) {
        let mut l = l.borrow_mut();
        l.messages.truncate(n);
        l.bytes_written = bytes;
        l.limit_warning = warning;
    }
    (p.is_some(), good)
}
fn same_account(s: &TranslatedAccount, a: &Account) {
    assert_eq!(s.index_in_caller, a.in_caller);
    assert_eq!(&raw const *s.caller_account.lamports as usize, a.head as usize + 72);
    assert_eq!(&raw const *s.caller_account.owner as usize, a.head as usize + 40);
    assert_eq!(&raw const *s.caller_account.ref_to_len_in_vm as usize, a.cell as usize);
    assert_eq!(s.caller_account.original_data_len, a.original_len);
    assert_eq!(s.caller_account.vm_data_addr, a.data_addr);
    assert_eq!(s.update_caller_account_info, a.writable);
}
/// the stock list of accounts next to the lean one
struct Copy {
    accounts: Vec<TranslatedAccount<'static>>,
    must: Vec<bool>,
}
impl Copy {
    fn before<S: SyscallInvokeSigned>(ic: &mut InvokeContext, args: [u64; 5], list: &[Account]) -> Self {
        let meter = ic.transaction_context.compute_meter.get_remaining();
        ic.transaction_context.compute_meter.set_cross(u64::MAX / 2);
        let accounts: Vec<TranslatedAccount<'static>> = S::translate_accounts(args[1], args[2], ic).expect("stock translation");
        ic.transaction_context.compute_meter.set_cross(meter);
        assert_eq!(accounts.len(), list.len());
        let instruction = ic.transaction_context.get_current_instruction_context().unwrap();
        let must = accounts
            .iter()
            .map(|s| {
                let c = instruction.try_borrow_instruction_account(s.index_in_caller).unwrap();
                c.get_data().len() != *s.caller_account.ref_to_len_in_vm as usize || c.get_owner() != s.caller_account.owner
            })
            .collect();
        Copy { accounts, must }
    }
    /// the stock function has nothing left to do
    fn synced(&self, ic: &InvokeContext, list: &[Account]) {
        let tc = &*ic.transaction_context;
        let before = (tc.accounts().digest_cross(), tc.digest_cross());
        let mapping = ic.memory_contexts.memory_mapping().unwrap();
        let instruction = tc.get_current_instruction_context().unwrap();
        for ((s, a), must) in self.accounts.iter().zip(list).zip(&self.must) {
            same_account(s, a);
            assert_eq!(a.update, a.writable || *must, "region flag");
            let callee = instruction.try_borrow_instruction_account(s.index_in_caller).unwrap();
            assert!(!update_callee_account(mapping, true, &s.caller_account, callee, true, true).unwrap());
        }
        assert!((tc.accounts().digest_cross(), tc.digest_cross()) == before, "sync left something out");
        count(50);
    }
    /// after the lean way back: the stock functions change nothing and give the same answer
    fn after(&mut self, ic: &mut InvokeContext, lean: &Result<u64, Error>, list: &[Account]) {
        let params = |ic: &InvokeContext| -> (Vec<Vec<u8>>, Vec<MemoryRegion>, Vec<u64>, Vec<bool>) {
            let m = ic.memory_contexts.memory_mapping().unwrap();
            let r = m.get_regions();
            let heads = r[3..].iter().enumerate().filter(|(i, _)| i % 2 == 0).map(|(_, r)| unsafe { &*r.host_buffer().ptr() }.to_vec()).collect();
            (heads, r.to_vec(), list.iter().map(|a| unsafe { a.cell.read_unaligned() }).collect(), ic.transaction_context.accounts().flags_cross())
        };
        let before = params(ic);
        let logs = ic.get_log_collector().map(|l| (l.borrow().messages.len(), l.borrow().bytes_written, l.borrow().limit_warning));
        let accounts = &mut self.accounts;
        let stock = (|| -> Result<u64, Error> {
            let instruction = ic.transaction_context.get_current_instruction_context()?;
            for s in accounts.iter_mut() {
                let mut callee = instruction.try_borrow_instruction_account(s.index_in_caller)?;
                if s.update_caller_account_info {
                    update_caller_account(ic, true, &mut s.caller_account, &mut callee, true, true)?;
                }
            }
            let mapping = ic.memory_contexts.memory_mapping_mut()?;
            for (s, a) in accounts.iter().zip(list) {
                let mut callee = instruction.try_borrow_instruction_account(s.index_in_caller)?;
                if a.update {
                    let (index, _) = mapping.find_region(s.caller_account.vm_data_addr).unwrap();
                    assert_eq!(index, a.region as usize, "region index");
                    unsafe { update_caller_account_region(mapping, true, &s.caller_account, &mut callee, true)? };
                }
            }
            Ok(SUCCESS)
        })();
        assert_eq!(stock.map_err(|e| e.to_string()), lean.as_ref().map(|x| *x).map_err(|e| e.to_string()), "way back");
        let after = params(ic);
        assert!(before.0 == after.0, "headers");
        assert!(before.1 == after.1, "regions");
        assert_eq!(before.2, after.2, "lengths");
        assert_eq!(before.3, after.3, "touched flags");
        if let (Some(l), Some((n, bytes, warning))) = (ic.get_log_collector(), logs) {
            let mut l = l.borrow_mut();
            l.messages.truncate(n);
            l.bytes_written = bytes;
            l.limit_warning = warning;
        }
        count(51);
    }
}
