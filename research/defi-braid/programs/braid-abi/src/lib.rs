// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

#![no_std]

use core::{
    alloc::{GlobalAlloc, Layout},
    slice,
};

pub const SUCCESS: u64 = 0;
pub const MAX_PERMITTED_DATA_INCREASE: usize = 10_240;
pub const NON_DUP_MARKER: u8 = 0xFF;
pub const MAX_ACCOUNTS: usize = 32;

pub const ERR_INVALID_INSTRUCTION: u64 = 1;
pub const ERR_INVALID_ACCOUNT: u64 = 2;
pub const ERR_MISSING_SIGNATURE: u64 = 3;
pub const ERR_INSUFFICIENT_FUNDS: u64 = 4;
pub const ERR_ARITHMETIC_OVERFLOW: u64 = 5;
pub const ERR_SLIPPAGE_EXCEEDED: u64 = 0x1001;
pub const ERR_NO_ARB_EDGE: u64 = 0x2001;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SolAccountInfo {
    pub pubkey_addr: u64,
    pub lamports_addr: u64,
    pub data_len: u64,
    pub data_addr: u64,
    pub owner_addr: u64,
    pub rent_epoch: u64,
    pub is_signer: u8,
    pub is_writable: u8,
    pub executable: u8,
    pub _padding: [u8; 5],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SolAccountMeta {
    pub pubkey_addr: u64,
    pub is_writable: u8,
    pub is_signer: u8,
    pub _padding: [u8; 6],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SolInstruction {
    pub program_id_addr: u64,
    pub accounts_addr: u64,
    pub accounts_len: u64,
    pub data_addr: u64,
    pub data_len: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SolSignerSeed {
    pub addr: u64,
    pub len: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SolSignerSeeds {
    pub addr: u64,
    pub len: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SolClock {
    pub slot: u64,
    pub epoch_start_timestamp: i64,
    pub epoch: u64,
    pub leader_schedule_epoch: u64,
    pub unix_timestamp: i64,
}

unsafe extern "C" {
    pub fn abort() -> !;
    pub fn sol_invoke_signed_c(
        instruction_addr: *const SolInstruction,
        account_infos_addr: *const SolAccountInfo,
        account_infos_len: u64,
        signers_seeds_addr: *const SolSignerSeeds,
        signers_seeds_len: u64,
    ) -> u64;

    pub fn sol_memcpy_(dst: *mut u8, src: *const u8, n: u64);
    pub fn sol_memset_(dst: *mut u8, c: u8, n: u64);
    pub fn sol_memcmp_(s1: *const u8, s2: *const u8, n: u64, result: *mut i32);
    pub fn sol_log_(msg: *const u8, len: u64);
    pub fn sol_log_64_(a: u64, b: u64, c: u64, d: u64, e: u64);
    pub fn sol_set_return_data(data: *const u8, len: u64);
    pub fn sol_get_return_data(data: *mut u8, len: u64, program_id: *mut [u8; 32]) -> u64;
    pub fn sol_get_clock_sysvar(out: *mut SolClock) -> u64;
}

#[derive(Clone, Copy)]
pub struct AccountView {
    pub pubkey: *const [u8; 32],
    pub owner: *const [u8; 32],
    pub lamports: *mut u64,
    pub data: *mut u8,
    pub data_len: usize,
    pub rent_epoch: u64,
    pub is_signer: bool,
    pub is_writable: bool,
    pub executable: bool,
}

impl AccountView {
    pub const EMPTY: Self = Self {
        pubkey: core::ptr::null(),
        owner: core::ptr::null(),
        lamports: core::ptr::null_mut(),
        data: core::ptr::null_mut(),
        data_len: 0,
        rent_epoch: 0,
        is_signer: false,
        is_writable: false,
        executable: false,
    };

    #[inline(always)]
    pub fn key(&self) -> &[u8; 32] {
        unsafe { &*self.pubkey }
    }

    #[inline(always)]
    pub fn owner_key(&self) -> &[u8; 32] {
        unsafe { &*self.owner }
    }

    #[inline(always)]
    pub fn data_slice(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.data, self.data_len) }
    }

    #[inline(always)]
    pub fn data_mut(&self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.data, self.data_len) }
    }

    #[inline(always)]
    pub fn to_c_info(&self) -> SolAccountInfo {
        SolAccountInfo {
            pubkey_addr: self.pubkey as u64,
            lamports_addr: self.lamports as u64,
            data_len: self.data_len as u64,
            data_addr: self.data as u64,
            owner_addr: self.owner as u64,
            rent_epoch: self.rent_epoch,
            is_signer: self.is_signer as u8,
            is_writable: self.is_writable as u8,
            executable: self.executable as u8,
            _padding: [0u8; 5],
        }
    }

    #[inline(always)]
    pub fn to_meta(&self, signer: bool, writable: bool) -> SolAccountMeta {
        SolAccountMeta {
            pubkey_addr: self.pubkey as u64,
            is_writable: writable as u8,
            is_signer: signer as u8,
            _padding: [0u8; 6],
        }
    }
}

/// Zero-copy Solana BPF input deserializer. Does not touch any account's `data`
/// region, preserving lazy data-region read tracking for unread accounts.
///
/// # Safety
/// `input` must point to the start of the VM input region (`0x400000000`).
pub unsafe fn deserialize_input<'a>(
    input: *mut u8,
    accts: &mut [AccountView; MAX_ACCOUNTS],
) -> Result<(usize, &'a [u8], &'a [u8; 32]), u64> {
    unsafe {
        let mut p = input;
        let num = (p as *const u64).read_unaligned() as usize;
        if num > MAX_ACCOUNTS {
            return Err(ERR_INVALID_ACCOUNT);
        }
        p = p.add(8);

        for i in 0..num {
            let dup = *p;
            if dup != NON_DUP_MARKER {
                let src = dup as usize;
                if src >= i {
                    return Err(ERR_INVALID_ACCOUNT);
                }
                accts[i] = accts[src];
                p = p.add(8);
            } else {
                let is_signer = *p.add(1) != 0;
                let is_writable = *p.add(2) != 0;
                let executable = *p.add(3) != 0;
                let pubkey = p.add(8) as *const [u8; 32];
                let owner = p.add(40) as *const [u8; 32];
                let lamports = p.add(72) as *mut u64;
                let data_len = (p.add(80) as *const u64).read_unaligned() as usize;
                let data = p.add(88);
                p = data.add(data_len + MAX_PERMITTED_DATA_INCREASE);
                let align_rem = (p as usize) & 7;
                if align_rem != 0 {
                    p = p.add(8 - align_rem);
                }
                let rent_epoch = (p as *const u64).read_unaligned();
                p = p.add(8);

                accts[i] = AccountView {
                    pubkey,
                    owner,
                    lamports,
                    data,
                    data_len,
                    rent_epoch,
                    is_signer,
                    is_writable,
                    executable,
                };
            }
        }

        let ix_len = (p as *const u64).read_unaligned() as usize;
        p = p.add(8);
        let ix_data = slice::from_raw_parts(p, ix_len);
        p = p.add(ix_len);
        let program_id = &*(p as *const [u8; 32]);
        Ok((num, ix_data, program_id))
    }
}

#[inline(always)]
pub fn pubkey_eq(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut i = 0;
    let mut diff = 0u64;
    while i < 32 {
        let wa = u64::from_le_bytes([
            a[i], a[i + 1], a[i + 2], a[i + 3], a[i + 4], a[i + 5], a[i + 6], a[i + 7],
        ]);
        let wb = u64::from_le_bytes([
            b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7],
        ]);
        diff |= wa ^ wb;
        i += 8;
    }
    diff == 0
}

#[inline(always)]
pub fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

#[inline(always)]
pub fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline(always)]
pub fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline(always)]
pub fn wr_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline(always)]
pub fn rd_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline(always)]
pub fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline(always)]
pub fn rd_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off], b[off + 1], b[off + 2], b[off + 3],
        b[off + 4], b[off + 5], b[off + 6], b[off + 7],
    ])
}

#[inline(always)]
pub fn wr_u64(b: &mut [u8], off: usize, v: u64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

#[inline(always)]
pub fn rd_i64(b: &[u8], off: usize) -> i64 {
    i64::from_le_bytes([
        b[off], b[off + 1], b[off + 2], b[off + 3],
        b[off + 4], b[off + 5], b[off + 6], b[off + 7],
    ])
}

#[inline(always)]
pub fn rd_u128(b: &[u8], off: usize) -> u128 {
    let lo = rd_u64(b, off) as u128;
    let hi = rd_u64(b, off + 8) as u128;
    lo | (hi << 64)
}

#[inline(always)]
pub fn wr_u128(b: &mut [u8], off: usize, v: u128) {
    wr_u64(b, off, v as u64);
    wr_u64(b, off + 8, (v >> 64) as u64);
}

/// Exact `floor((a * b) / d)` for 128-bit operands whose quotient fits in `u128`.
#[inline(always)]
pub fn mul_div_u128(a: u128, b: u128, d: u128) -> Option<u128> {
    if d == 0 {
        return None;
    }
    if let Some(prod) = a.checked_mul(b) {
        return Some(prod / d);
    }
    // 256-bit schoolbook fallback when `a * b` overflows `u128`
    let a_lo = a & 0xFFFF_FFFF_FFFF_FFFF;
    let a_hi = a >> 64;
    let b_lo = b & 0xFFFF_FFFF_FFFF_FFFF;
    let b_hi = b >> 64;

    let p0 = a_lo * b_lo;
    let p1 = a_lo * b_hi;
    let p2 = a_hi * b_lo;
    let p3 = a_hi * b_hi;

    let mid = (p0 >> 64) + (p1 & 0xFFFF_FFFF_FFFF_FFFF) + (p2 & 0xFFFF_FFFF_FFFF_FFFF);
    let hi = p3 + (p1 >> 64) + (p2 >> 64) + (mid >> 64);
    let lo = (p0 & 0xFFFF_FFFF_FFFF_FFFF) | (mid << 64);
    if hi >= d {
        return None;
    }
    if d == (1u128 << 64) {
        return Some((hi << 64) | (lo >> 64));
    }
    let mut rem = hi;
    let mut quo = 0u128;
    let mut bit = 127i32;
    while bit >= 0 {
        let carry = rem >> 127;
        rem = (rem << 1) | ((lo >> (bit as u32)) & 1);
        if carry != 0 || rem >= d {
            rem = rem.wrapping_sub(d);
            quo |= 1u128 << (bit as u32);
        }
        bit -= 1;
    }
    Some(quo)
}

/// Integer square root `floor(sqrt(x))` via Newton-Raphson.
#[inline(always)]
pub fn isqrt_u128(x: u128) -> u128 {
    if x < 2 {
        return x;
    }
    let shift = (128 - x.leading_zeros() + 1) >> 1;
    let mut r = 1u128 << shift;
    loop {
        let nr = (r + x / r) >> 1;
        if nr >= r {
            return r;
        }
        r = nr;
    }
}

pub struct BumpAllocator;

const HEAP_START: usize = 0x3_0000_0000;
const HEAP_LEN: usize = 32 * 1024;

unsafe impl GlobalAlloc for BumpAllocator {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe {
            let pos_ptr = HEAP_START as *mut usize;
            let mut pos = *pos_ptr;
            if pos == 0 {
                pos = HEAP_START + 8;
            }
            let align = layout.align().max(8);
            pos = (pos + align - 1) & !(align - 1);
            let next = pos.saturating_add(layout.size());
            if next > HEAP_START + HEAP_LEN {
                return core::ptr::null_mut();
            }
            *pos_ptr = next;
            pos as *mut u8
        }
    }

    #[inline]
    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {}
}

#[macro_export]
macro_rules! braid_program_entrypoint {
    ($process_fn:ident) => {
        #[global_allocator]
        static ALLOC: $crate::BumpAllocator = $crate::BumpAllocator;

        #[cfg(not(test))]
        #[panic_handler]
        fn panic(_info: &core::panic::PanicInfo) -> ! {
            unsafe { $crate::abort() }
        }

        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn entrypoint(input: *mut u8) -> u64 {
            let mut accts = [$crate::AccountView::EMPTY; $crate::MAX_ACCOUNTS];
            match unsafe { $crate::deserialize_input(input, &mut accts) } {
                Ok((n, ix_data, program_id)) => match $process_fn(program_id, &accts[..n], ix_data) {
                    Ok(()) => $crate::SUCCESS,
                    Err(code) => code,
                },
                Err(code) => code,
            }
        }
    };
}
