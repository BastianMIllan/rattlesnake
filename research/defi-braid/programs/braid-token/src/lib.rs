// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! A small token program with a transfer fee (`braid_token.so`). It is written for this benchmark, in the
//! manner of SPL Token and of the transfer-fee extension of Token-2022; it is neither of them.
//!
//! Token Account layout (`168` bytes):
//!   `[0..32]`    `mint` pubkey
//!   `[32..64]`   `owner` authority pubkey
//!   `[64..72]`   `amount: u64`
//!   `[72..108]`  `delegate` option (`u32` + `[u8; 32]`)
//!   `[108]`      `state: u8` (`1` = Initialized)
//!   `[112..120]` `withheld_fee: u64` (as in the transfer-fee extension of Token-2022)
//!   `[120..128]` `transfer_count: u64`
//!   `[128..136]` `cumulative_volume: u64`
//!
//! Mint layout (`88` bytes):
//!   `[0..36]`    `mint_authority` (`u32` + `[u8; 32]`)
//!   `[36..44]`   `supply: u64`
//!   `[44]`       `decimals: u8`
//!   `[45]`       `is_initialized: u8` (`1`)
//!   `[48..50]`   `transfer_fee_bps: u16`
//!   `[56..64]`   `maximum_fee: u64`

#![no_std]

use braid_abi::{
    AccountView, ERR_ARITHMETIC_OVERFLOW, ERR_INSUFFICIENT_FUNDS, ERR_INVALID_ACCOUNT,
    ERR_INVALID_INSTRUCTION, ERR_MISSING_SIGNATURE, braid_program_entrypoint, pubkey_eq, rd_u16,
    rd_u64, sol_set_return_data, wr_u64,
};

pub const TOKEN_ACCOUNT_LEN: usize = 168;
pub const MINT_ACCOUNT_LEN: usize = 88;

pub const IX_TRANSFER: u8 = 0x03;
pub const IX_TRANSFER_CHECKED_FEE: u8 = 0x0C;
pub const IX_HARVEST_WITHHELD: u8 = 0x1A;

fn check_token_acct(acct: &AccountView, program_id: &[u8; 32], writable: bool) -> Result<(), u64> {
    if !pubkey_eq(acct.owner_key(), program_id) || acct.data_len < TOKEN_ACCOUNT_LEN {
        return Err(ERR_INVALID_ACCOUNT);
    }
    if writable && !acct.is_writable {
        return Err(ERR_INVALID_ACCOUNT);
    }
    if acct.data_slice()[108] != 1 {
        return Err(ERR_INVALID_ACCOUNT);
    }
    Ok(())
}

fn process(program_id: &[u8; 32], accts: &[AccountView], ix: &[u8]) -> Result<(), u64> {
    if ix.is_empty() {
        return Err(ERR_INVALID_INSTRUCTION);
    }
    match ix[0] {
        IX_TRANSFER => {
            // Accounts: [0] source (w), [1] destination (w), [2] authority (s)
            // Data: [0] 0x03, [1..9] amount: u64
            if ix.len() < 9 || accts.len() < 3 {
                return Err(ERR_INVALID_INSTRUCTION);
            }
            let src = &accts[0];
            let dst = &accts[1];
            let auth = &accts[2];
            if !auth.is_signer {
                return Err(ERR_MISSING_SIGNATURE);
            }
            check_token_acct(src, program_id, true)?;
            check_token_acct(dst, program_id, true)?;

            let amount = rd_u64(ix, 1);
            let src_bytes = src.data_slice();
            let dst_bytes = dst.data_slice();
            let src_mint: &[u8; 32] = src_bytes[0..32].try_into().unwrap();
            let dst_mint: &[u8; 32] = dst_bytes[0..32].try_into().unwrap();
            let src_owner: &[u8; 32] = src_bytes[32..64].try_into().unwrap();
            if !pubkey_eq(src_mint, dst_mint) || !pubkey_eq(src_owner, auth.key()) {
                return Err(ERR_INVALID_ACCOUNT);
            }

            let src_bal = rd_u64(src_bytes, 64);
            if src_bal < amount {
                return Err(ERR_INSUFFICIENT_FUNDS);
            }
            if !pubkey_eq(src.key(), dst.key()) {
                let dst_bal = rd_u64(dst_bytes, 64);
                let new_dst = dst_bal.checked_add(amount).ok_or(ERR_ARITHMETIC_OVERFLOW)?;
                let sm = src.data_mut();
                wr_u64(sm, 64, src_bal - amount);
                wr_u64(sm, 120, rd_u64(sm, 120).wrapping_add(1));
                wr_u64(sm, 128, rd_u64(sm, 128).saturating_add(amount));

                let dm = dst.data_mut();
                wr_u64(dm, 64, new_dst);
                wr_u64(dm, 120, rd_u64(dm, 120).wrapping_add(1));
            }
            let ret = amount.to_le_bytes();
            unsafe { sol_set_return_data(ret.as_ptr(), 8) };
            Ok(())
        }
        IX_TRANSFER_CHECKED_FEE => {
            // Accounts: [0] source (w), [1] mint (ro), [2] destination (w), [3] authority (s)
            // Data: [0] 0x0C, [1..9] amount: u64, [9] decimals: u8
            if ix.len() < 10 || accts.len() < 4 {
                return Err(ERR_INVALID_INSTRUCTION);
            }
            let src = &accts[0];
            let mint = &accts[1];
            let dst = &accts[2];
            let auth = &accts[3];
            if !auth.is_signer {
                return Err(ERR_MISSING_SIGNATURE);
            }
            check_token_acct(src, program_id, true)?;
            check_token_acct(dst, program_id, true)?;
            if !pubkey_eq(mint.owner_key(), program_id) || mint.data_len < MINT_ACCOUNT_LEN {
                return Err(ERR_INVALID_ACCOUNT);
            }
            let mint_bytes = mint.data_slice();
            if mint_bytes[45] != 1 || mint_bytes[44] != ix[9] {
                return Err(ERR_INVALID_ACCOUNT);
            }

            let src_bytes = src.data_slice();
            let dst_bytes = dst.data_slice();
            let src_mint: &[u8; 32] = src_bytes[0..32].try_into().unwrap();
            let dst_mint: &[u8; 32] = dst_bytes[0..32].try_into().unwrap();
            let src_owner: &[u8; 32] = src_bytes[32..64].try_into().unwrap();
            if !pubkey_eq(src_mint, mint.key())
                || !pubkey_eq(dst_mint, mint.key())
                || !pubkey_eq(src_owner, auth.key())
            {
                return Err(ERR_INVALID_ACCOUNT);
            }

            let amount = rd_u64(ix, 1);
            let fee_bps = rd_u16(mint_bytes, 48) as u128;
            let max_fee = rd_u64(mint_bytes, 56);
            let raw_fee = if fee_bps == 0 || amount == 0 {
                0u64
            } else {
                let num = (amount as u128)
                    .saturating_mul(fee_bps)
                    .saturating_add(9_999);
                ((num / 10_000) as u64).min(max_fee).min(amount)
            };
            let net_amount = amount - raw_fee;

            let src_bal = rd_u64(src_bytes, 64);
            if src_bal < amount {
                return Err(ERR_INSUFFICIENT_FUNDS);
            }
            if !pubkey_eq(src.key(), dst.key()) {
                let dst_bal = rd_u64(dst_bytes, 64);
                let dst_withheld = rd_u64(dst_bytes, 112);
                let new_dst = dst_bal
                    .checked_add(net_amount)
                    .ok_or(ERR_ARITHMETIC_OVERFLOW)?;
                let new_withheld = dst_withheld.saturating_add(raw_fee);

                let sm = src.data_mut();
                wr_u64(sm, 64, src_bal - amount);
                wr_u64(sm, 120, rd_u64(sm, 120).wrapping_add(1));
                wr_u64(sm, 128, rd_u64(sm, 128).saturating_add(amount));

                let dm = dst.data_mut();
                wr_u64(dm, 64, new_dst);
                wr_u64(dm, 112, new_withheld);
                wr_u64(dm, 120, rd_u64(dm, 120).wrapping_add(1));
            }
            let ret = net_amount.to_le_bytes();
            unsafe { sol_set_return_data(ret.as_ptr(), 8) };
            Ok(())
        }
        IX_HARVEST_WITHHELD => {
            // Sweeps withheld transfer fees from `accts[2..]` token accounts into `accts[0]` fee-treasury token account.
            // Accounts: [0] fee_treasury (w), [1] mint (ro), [2..] target_token_accts (w)
            if accts.len() < 3 {
                return Err(ERR_INVALID_INSTRUCTION);
            }
            let treasury = &accts[0];
            let mint = &accts[1];
            check_token_acct(treasury, program_id, true)?;
            let tre_mint: [u8; 32] = treasury.data_slice()[0..32].try_into().unwrap();
            if !pubkey_eq(&tre_mint, mint.key()) {
                return Err(ERR_INVALID_ACCOUNT);
            }
            let mut swept = 0u64;
            for target in &accts[2..] {
                check_token_acct(target, program_id, true)?;
                if pubkey_eq(target.key(), treasury.key()) {
                    continue;
                }
                let tm: [u8; 32] = target.data_slice()[0..32].try_into().unwrap();
                if !pubkey_eq(&tm, mint.key()) {
                    return Err(ERR_INVALID_ACCOUNT);
                }
                let w = rd_u64(target.data_slice(), 112);
                if w > 0 {
                    wr_u64(target.data_mut(), 112, 0);
                    swept = swept.saturating_add(w);
                }
            }
            if swept > 0 {
                let tm = treasury.data_mut();
                let cur = rd_u64(tm, 64);
                wr_u64(tm, 64, cur.checked_add(swept).ok_or(ERR_ARITHMETIC_OVERFLOW)?);
            }
            let ret = swept.to_le_bytes();
            unsafe { sol_set_return_data(ret.as_ptr(), 8) };
            Ok(())
        }
        _ => Err(ERR_INVALID_INSTRUCTION),
    }
}

braid_program_entrypoint!(process);
