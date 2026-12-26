// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Three kinds of pools in one program (`braid_venues.so`): constant product (`CPMM`), concentrated liquidity
//! over ticks (`CLMM`) and liquidity in bins (`DLMM`). Small models of these designs, written for this benchmark.
//!
//! Pool account layout (`1,536` bytes):
//!   `[0..8]`     `POOL_MAGIC` (`0x4252_4149_4450_4F4C`)
//!   `[8]`        `venue_kind` (`0 = CPMM`, `1 = CLMM`, `2 = DLMM`)
//!   `[9]`        `vault_auth_bump: u8`
//!   `[10..12]`   `fee_bps: u16`
//!   `[12..14]`   `protocol_fee_bps: u16`
//!   `[14..16]`   `pool_id: u16`
//!   `[16]`       `decimals_a: u8`
//!   `[17]`       `decimals_b: u8`
//!   `[32..64]`   `mint_a`
//!   `[64..96]`   `mint_b`
//!   `[96..128]`  `vault_a`
//!   `[128..160]` `vault_b`
//!   `[160..168]` `reserve_a: u64`
//!   `[168..176]` `reserve_b: u64`
//!   `[176..192]` `sqrt_price_x64: u128`
//!   `[192..208]` `liquidity: u128`
//!   `[208..212]` `active_index: i32` (tick index `0..31` or bin index `0..39`)
//!   `[212..216]` `volatility_accum: u32`
//!   `[216..224]` `protocol_fees_a: u64`
//!   `[224..232]` `protocol_fees_b: u64`
//!   `[232..240]` `last_slot: u64`
//!   `[240..248]` `swap_count: u64`
//!   `[248..256]` `cumulative_volume: u64`
//!   `[256..1536]` Venue-specific array (`1,280` bytes):
//!     - CPMM (`0`): 32 TWAP observation slots (`40` bytes each: `slot u64, price_x64 u128, vol_a u64, vol_b u64`)
//!     - CLMM (`1`): 32 concentrated-liquidity ticks (`40` bytes each: `liq_gross u64, liq_net i64, sqrt_p_x64 u128, fee_out u64`)
//!     - DLMM (`2`): 40 discrete price bins (`32` bytes each: `bin_res_a u64, bin_res_b u64, bin_price_x64 u128`)

#![no_std]

use braid_abi::{
    AccountView, ERR_ARITHMETIC_OVERFLOW, ERR_INSUFFICIENT_FUNDS, ERR_INVALID_ACCOUNT,
    ERR_INVALID_INSTRUCTION, ERR_MISSING_SIGNATURE, ERR_SLIPPAGE_EXCEEDED, SolAccountInfo,
    SolAccountMeta, SolClock, SolInstruction, SolSignerSeed, SolSignerSeeds,
    braid_program_entrypoint, isqrt_u128, mul_div_u128, pubkey_eq, rd_i32, rd_i64, rd_u16,
    rd_u32, rd_u64, rd_u128, sol_get_clock_sysvar, sol_invoke_signed_c, sol_set_return_data,
    wr_i32, wr_u32, wr_u64, wr_u128,
};

pub const POOL_MAGIC: u64 = 0x4252_4149_4450_4F4C;
pub const RELAYER_MAGIC: u64 = 0x4252_4149_4452_454C;
pub const POOL_LEN: usize = 1536;

pub const VENUE_CPMM: u8 = 0;
pub const VENUE_CLMM: u8 = 1;
pub const VENUE_DLMM: u8 = 2;

pub const IX_SWAP: u8 = 0x01;

const ONE_X64: u128 = 1u128 << 64;

fn cpi_token_transfer_checked(
    token_prog: &AccountView,
    src: &AccountView,
    mint: &AccountView,
    dst: &AccountView,
    auth: &AccountView,
    amount: u64,
    decimals: u8,
    seeds: Option<&[SolSignerSeed]>,
) -> Result<(), u64> {
    let mut data = [0u8; 10];
    data[0] = 0x0C;
    data[1..9].copy_from_slice(&amount.to_le_bytes());
    data[9] = decimals;

    let metas: [SolAccountMeta; 4] = [
        src.to_meta(false, true),
        mint.to_meta(false, false),
        dst.to_meta(false, true),
        auth.to_meta(true, false),
    ];
    let infos: [SolAccountInfo; 4] = [
        src.to_c_info(),
        mint.to_c_info(),
        dst.to_c_info(),
        auth.to_c_info(),
    ];
    let ix = SolInstruction {
        program_id_addr: token_prog.pubkey as u64,
        accounts_addr: metas.as_ptr() as u64,
        accounts_len: 4,
        data_addr: data.as_ptr() as u64,
        data_len: data.len() as u64,
    };

    let rc = match seeds {
        None => unsafe { sol_invoke_signed_c(&ix, infos.as_ptr(), 4, core::ptr::null(), 0) },
        Some(s) => {
            let group = [SolSignerSeeds {
                addr: s.as_ptr() as u64,
                len: s.len() as u64,
            }];
            unsafe { sol_invoke_signed_c(&ix, infos.as_ptr(), 4, group.as_ptr(), 1) }
        }
    };
    if rc == 0 { Ok(()) } else { Err(rc) }
}

/// CPMM `u128` constant-product quote + TWAP ring-buffer observation update.
fn exec_cpmm(pool: &mut [u8], net_in: u64, a_to_b: bool, slot: u64) -> Result<(u64, u64), u64> {
    let fee_bps = rd_u16(pool, 10) as u128;
    let proto_bps = rd_u16(pool, 12) as u128;
    let res_a = rd_u64(pool, 160);
    let res_b = rd_u64(pool, 168);
    let (res_in, res_out) = if a_to_b { (res_a, res_b) } else { (res_b, res_a) };
    if res_in == 0 || res_out == 0 {
        return Err(ERR_INSUFFICIENT_FUNDS);
    }

    let total_fee = (((net_in as u128) * fee_bps + 9_999) / 10_000) as u64;
    let proto_fee = (((total_fee as u128) * proto_bps) / 10_000) as u64;
    let eff_in = net_in.saturating_sub(total_fee);
    if eff_in == 0 {
        return Err(ERR_SLIPPAGE_EXCEEDED);
    }

    let denom = (res_in as u128) + (eff_in as u128);
    let amt_out = mul_div_u128(res_out as u128, eff_in as u128, denom)
        .ok_or(ERR_ARITHMETIC_OVERFLOW)? as u64;
    if amt_out == 0 || amt_out >= res_out / 2 {
        return Err(ERR_SLIPPAGE_EXCEEDED);
    }

    let new_in = res_in
        .checked_add(net_in.saturating_sub(proto_fee))
        .ok_or(ERR_ARITHMETIC_OVERFLOW)?;
    let new_out = res_out - amt_out;
    // Constant-product invariant verification `(new_in * new_out >= res_in * res_out)`
    if (new_in as u128) * (new_out as u128) < (res_in as u128) * (res_out as u128) {
        return Err(ERR_ARITHMETIC_OVERFLOW);
    }

    let (final_a, final_b) = if a_to_b {
        wr_u64(pool, 216, rd_u64(pool, 216).saturating_add(proto_fee));
        (new_in, new_out)
    } else {
        wr_u64(pool, 224, rd_u64(pool, 224).saturating_add(proto_fee));
        (new_out, new_in)
    };
    wr_u64(pool, 160, final_a);
    wr_u64(pool, 168, final_b);

    let price_x64 = mul_div_u128(final_b as u128, ONE_X64, final_a.max(1) as u128).unwrap_or(ONE_X64);
    let sqrt_p = isqrt_u128(price_x64) << 32;
    wr_u128(pool, 176, sqrt_p);

    let swaps = rd_u64(pool, 240);
    let obs_idx = (swaps as usize) & 31;
    let obs_off = 256 + obs_idx * 40;
    wr_u64(pool, obs_off, slot);
    wr_u128(pool, obs_off + 8, price_x64);
    wr_u64(pool, obs_off + 24, if a_to_b { net_in } else { amt_out });
    wr_u64(pool, obs_off + 32, if a_to_b { amt_out } else { net_in });

    Ok((amt_out, proto_fee))
}

/// CLMM concentrated-liquidity multi-tick traversal across 32 initialized ticks.
fn exec_clmm(pool: &mut [u8], net_in: u64, a_to_b: bool) -> Result<(u64, u64), u64> {
    let fee_bps = rd_u16(pool, 10) as u128;
    let proto_bps = rd_u16(pool, 12) as u128;
    let res_a = rd_u64(pool, 160);
    let res_b = rd_u64(pool, 168);
    let res_out = if a_to_b { res_b } else { res_a };

    let total_fee = (((net_in as u128) * fee_bps + 9_999) / 10_000) as u64;
    let proto_fee = (((total_fee as u128) * proto_bps) / 10_000) as u64;
    let mut rem_in = net_in.saturating_sub(total_fee) as u128;
    if rem_in == 0 {
        return Err(ERR_SLIPPAGE_EXCEEDED);
    }

    let mut cur_tick = rd_i32(pool, 208).clamp(1, 30) as usize;
    let mut liq = rd_u128(pool, 192).max(1_000_000);
    let mut sqrt_p = rd_u128(pool, 176).max(ONE_X64 >> 8);
    let mut total_out = 0u128;
    let mut steps = 0usize;

    while rem_in > 0 && steps < 12 {
        steps += 1;
        let target_tick = if a_to_b {
            cur_tick.saturating_sub(1)
        } else {
            (cur_tick + 1).min(31)
        };
        let t_off = 256 + target_tick * 40;
        let mut target_sqrt = rd_u128(pool, t_off + 16);
        if target_sqrt == 0 {
            target_sqrt = if a_to_b {
                sqrt_p.saturating_sub(sqrt_p >> 7).max(ONE_X64 >> 8)
            } else {
                sqrt_p.saturating_add(sqrt_p >> 7)
            };
        }

        // Capacity of current tick step in input units (scaled liquidity step)
        let delta_p = sqrt_p.abs_diff(target_sqrt).max(ONE_X64 >> 12);
        let step_cap = mul_div_u128(liq, delta_p, ONE_X64)
            .unwrap_or(rem_in)
            .max(1);
        let consume = rem_in.min(step_cap);

        // Compute output at current concentrated tick price `price = (sqrt_p / 2^64)^2`
        let price_x64 = mul_div_u128(sqrt_p, sqrt_p, ONE_X64).unwrap_or(ONE_X64).max(1);
        let step_out = if a_to_b {
            mul_div_u128(consume, price_x64, ONE_X64).unwrap_or(0)
        } else {
            mul_div_u128(consume, ONE_X64, price_x64).unwrap_or(0)
        };
        total_out = total_out.saturating_add(step_out);
        rem_in -= consume;

        if consume == step_cap && target_tick != cur_tick {
            // Cross tick boundary: update fee_outside & apply liquidity_net
            let fee_out = rd_u64(pool, t_off + 32).wrapping_add(total_fee / (steps as u64));
            wr_u64(pool, t_off + 32, fee_out);
            let liq_net = rd_i64(pool, t_off + 8);
            if (a_to_b && liq_net < 0) || (!a_to_b && liq_net > 0) {
                liq = liq.saturating_add(liq_net.unsigned_abs() as u128);
            } else {
                liq = liq.saturating_sub((liq_net.unsigned_abs() as u128).min(liq / 4));
            }
            sqrt_p = target_sqrt;
            cur_tick = target_tick;
            if cur_tick == 0 || cur_tick == 31 {
                break;
            }
        } else {
            let frac_delta = mul_div_u128(delta_p, consume, step_cap).unwrap_or(1);
            sqrt_p = if a_to_b {
                sqrt_p.saturating_sub(frac_delta).max(ONE_X64 >> 8)
            } else {
                sqrt_p.saturating_add(frac_delta)
            };
            break;
        }
    }

    // Cap against actual vault reserve so pool never over-promises vault liquidity
    let max_out = (res_out / 3).max(1);
    let amt_out = (total_out as u64).min(max_out);
    if amt_out == 0 || amt_out >= res_out {
        return Err(ERR_SLIPPAGE_EXCEEDED);
    }

    if a_to_b {
        wr_u64(pool, 160, res_a.saturating_add(net_in.saturating_sub(proto_fee)));
        wr_u64(pool, 168, res_b - amt_out);
        wr_u64(pool, 216, rd_u64(pool, 216).saturating_add(proto_fee));
    } else {
        wr_u64(pool, 168, res_b.saturating_add(net_in.saturating_sub(proto_fee)));
        wr_u64(pool, 160, res_a - amt_out);
        wr_u64(pool, 224, rd_u64(pool, 224).saturating_add(proto_fee));
    }
    wr_u128(pool, 176, sqrt_p);
    wr_u128(pool, 192, liq);
    wr_i32(pool, 208, cur_tick as i32);

    Ok((amt_out, proto_fee))
}

/// DLMM liquidity-book active-bin walk across 40 discrete bins + volatility surge fee.
fn exec_dlmm(pool: &mut [u8], net_in: u64, a_to_b: bool) -> Result<(u64, u64), u64> {
    let base_fee_bps = rd_u16(pool, 10) as u32;
    let proto_bps = rd_u16(pool, 12) as u128;
    let res_a = rd_u64(pool, 160);
    let res_b = rd_u64(pool, 168);
    let res_out = if a_to_b { res_b } else { res_a };

    let mut active_bin = rd_i32(pool, 208).clamp(1, 38) as usize;
    let mut vol_accum = rd_u32(pool, 212);

    let dyn_fee_bps = (base_fee_bps + (vol_accum / 128)).min(500) as u128;
    let total_fee = (((net_in as u128) * dyn_fee_bps + 9_999) / 10_000) as u64;
    let proto_fee = (((total_fee as u128) * proto_bps) / 10_000) as u64;
    let mut rem_in = net_in.saturating_sub(total_fee);
    if rem_in == 0 {
        return Err(ERR_SLIPPAGE_EXCEEDED);
    }

    let mut total_out = 0u64;
    let mut bins_crossed = 0u32;

    while rem_in > 0 && bins_crossed < 16 {
        let b_off = 256 + active_bin * 32;
        let bin_a = rd_u64(pool, b_off);
        let bin_b = rd_u64(pool, b_off + 8);
        let bin_p = rd_u128(pool, b_off + 16).max(ONE_X64 >> 8);

        let avail_out = if a_to_b { bin_b } else { bin_a };
        if avail_out > 16 {
            let quoted_out = if a_to_b {
                mul_div_u128(rem_in as u128, bin_p, ONE_X64).unwrap_or(0) as u64
            } else {
                mul_div_u128(rem_in as u128, ONE_X64, bin_p).unwrap_or(0) as u64
            };
            let take_out = quoted_out.min(avail_out - 8);
            let used_in = if quoted_out <= avail_out - 8 {
                rem_in
            } else if a_to_b {
                (mul_div_u128(take_out as u128, ONE_X64, bin_p).unwrap_or(1) as u64).min(rem_in)
            } else {
                (mul_div_u128(take_out as u128, bin_p, ONE_X64).unwrap_or(1) as u64).min(rem_in)
            };

            if a_to_b {
                wr_u64(pool, b_off, bin_a.saturating_add(used_in));
                wr_u64(pool, b_off + 8, bin_b - take_out);
            } else {
                wr_u64(pool, b_off + 8, bin_b.saturating_add(used_in));
                wr_u64(pool, b_off, bin_a - take_out);
            }
            total_out = total_out.saturating_add(take_out);
            rem_in = rem_in.saturating_sub(used_in.max(1));
            if rem_in == 0 {
                break;
            }
        }

        bins_crossed += 1;
        if a_to_b {
            if active_bin == 0 {
                break;
            }
            active_bin -= 1;
        } else {
            if active_bin >= 39 {
                break;
            }
            active_bin += 1;
        }
    }

    vol_accum = (vol_accum * 7 / 8).saturating_add(bins_crossed * 64);
    let amt_out = total_out.min(res_out / 3);
    if amt_out == 0 || amt_out >= res_out {
        return Err(ERR_SLIPPAGE_EXCEEDED);
    }

    if a_to_b {
        wr_u64(pool, 160, res_a.saturating_add(net_in.saturating_sub(proto_fee)));
        wr_u64(pool, 168, res_b - amt_out);
        wr_u64(pool, 216, rd_u64(pool, 216).saturating_add(proto_fee));
    } else {
        wr_u64(pool, 168, res_b.saturating_add(net_in.saturating_sub(proto_fee)));
        wr_u64(pool, 160, res_a - amt_out);
        wr_u64(pool, 224, rd_u64(pool, 224).saturating_add(proto_fee));
    }
    wr_i32(pool, 208, active_bin as i32);
    wr_u32(pool, 212, vol_accum);

    Ok((amt_out, proto_fee))
}

fn process(program_id: &[u8; 32], accts: &[AccountView], ix: &[u8]) -> Result<(), u64> {
    if ix.is_empty() || ix[0] != IX_SWAP || ix.len() < 19 || accts.len() < 10 {
        return Err(ERR_INVALID_INSTRUCTION);
    }
    // Accounts:
    //   [0] pool (w, owned by braid_venues)
    //   [1] vault_a (w)
    //   [2] vault_b (w)
    //   [3] vault_authority_pda (ro)
    //   [4] user_source_token (w)
    //   [5] user_dest_token (w)
    //   [6] user_authority (s)
    //   [7] mint_in (ro)
    //   [8] mint_out (ro)
    //   [9] braid_token_program (ro, executable)
    //   [10] optional shared relayer / fee-collector write-lock account (w)
    //
    // Data:
    //   [0]     0x01 (IX_SWAP)
    //   [1]     direction (`1 = A -> B`, `0 = B -> A`)
    //   [2]     relayer_touch_mode (`0` = untouched write-lock, `1` = credit monotone referral counter)
    //   [3..11] amount_in: u64
    //   [11..19] min_amount_out: u64
    let pool_acc = &accts[0];
    let vault_a = &accts[1];
    let vault_b = &accts[2];
    let vault_auth = &accts[3];
    let user_src = &accts[4];
    let user_dst = &accts[5];
    let user_auth = &accts[6];
    let mint_in = &accts[7];
    let mint_out = &accts[8];
    let token_prog = &accts[9];

    if !user_auth.is_signer {
        return Err(ERR_MISSING_SIGNATURE);
    }
    if !pool_acc.is_writable
        || !pubkey_eq(pool_acc.owner_key(), program_id)
        || pool_acc.data_len < POOL_LEN
    {
        return Err(ERR_INVALID_ACCOUNT);
    }

    let a_to_b = ix[1] != 0;
    let relayer_mode = ix[2];
    let amount_in = rd_u64(ix, 3);
    let min_out = rd_u64(ix, 11);
    if amount_in == 0 {
        return Err(ERR_INVALID_INSTRUCTION);
    }

    let (venue_kind, bump, pool_id, dec_in, dec_out) = {
        let p = pool_acc.data_slice();
        if rd_u64(p, 0) != POOL_MAGIC {
            return Err(ERR_INVALID_ACCOUNT);
        }
        let exp_va: &[u8; 32] = p[96..128].try_into().unwrap();
        let exp_vb: &[u8; 32] = p[128..160].try_into().unwrap();
        if !pubkey_eq(vault_a.key(), exp_va) || !pubkey_eq(vault_b.key(), exp_vb) {
            return Err(ERR_INVALID_ACCOUNT);
        }
        let (da, db) = (p[16], p[17]);
        (
            p[8],
            p[9],
            rd_u16(p, 14),
            if a_to_b { da } else { db },
            if a_to_b { db } else { da },
        )
    };

    let (vault_in, vault_out) = if a_to_b {
        (vault_a, vault_b)
    } else {
        (vault_b, vault_a)
    };

    // 1. Pull input tokens (`user_src -> vault_in`) through a CPI of the token program, which takes its transfer fee
    let pre_vault_in = rd_u64(vault_in.data_slice(), 64);
    cpi_token_transfer_checked(
        token_prog, user_src, mint_in, vault_in, user_auth, amount_in, dec_in, None,
    )?;
    let post_vault_in = rd_u64(vault_in.data_slice(), 64);
    let net_in = post_vault_in.saturating_sub(pre_vault_in);
    if net_in == 0 {
        return Err(ERR_SLIPPAGE_EXCEEDED);
    }

    // 2. Read Clock sysvar & execute venue curve (`CPMM` / `CLMM` / `DLMM`)
    let mut clk = SolClock::default();
    let _ = unsafe { sol_get_clock_sysvar(&mut clk) };
    let (amt_out, proto_fee) = {
        let pm = pool_acc.data_mut();
        let res = match venue_kind {
            VENUE_CPMM => exec_cpmm(pm, net_in, a_to_b, clk.slot),
            VENUE_CLMM => exec_clmm(pm, net_in, a_to_b),
            VENUE_DLMM => exec_dlmm(pm, net_in, a_to_b),
            _ => Err(ERR_INVALID_ACCOUNT),
        }?;
        if res.0 < min_out {
            return Err(ERR_SLIPPAGE_EXCEEDED);
        }
        wr_u64(pm, 232, clk.slot);
        wr_u64(pm, 240, rd_u64(pm, 240).wrapping_add(1));
        wr_u64(pm, 248, rd_u64(pm, 248).saturating_add(net_in));
        res
    };

    // 3. Push output tokens (`vault_out -> user_dst`) signed by Pool's PDA vault authority
    let id_bytes = pool_id.to_le_bytes();
    let bump_slice = [bump];
    let pda_seeds = [
        SolSignerSeed {
            addr: b"vault_auth".as_ptr() as u64,
            len: 10,
        },
        SolSignerSeed {
            addr: id_bytes.as_ptr() as u64,
            len: 2,
        },
        SolSignerSeed {
            addr: bump_slice.as_ptr() as u64,
            len: 1,
        },
    ];
    let pre_user_dst = rd_u64(user_dst.data_slice(), 64);
    cpi_token_transfer_checked(
        token_prog,
        vault_out,
        mint_out,
        user_dst,
        vault_auth,
        amt_out,
        dec_out,
        Some(&pda_seeds),
    )?;
    let net_user_out = rd_u64(user_dst.data_slice(), 64).saturating_sub(pre_user_dst);
    if net_user_out < min_out {
        return Err(ERR_SLIPPAGE_EXCEEDED);
    }

    // 4. Optional shared relayer / fee-collector write-lock account (`accts[10]`):
    //    When `relayer_mode == 0` (~92% of swaps), do NOT touch `accts[10].data` at all
    //    (as transactions of mainnet name accounts writable that they leave as they were).
    //    When `relayer_mode == 1` (~8% of swaps), add monotone referral fee points.
    if relayer_mode != 0 && accts.len() > 10 {
        let rel = &accts[10];
        if rel.is_writable && pubkey_eq(rel.owner_key(), program_id) && rel.data_len >= 32 {
            let rm = rel.data_mut();
            if rd_u64(rm, 0) == RELAYER_MAGIC {
                wr_u64(rm, 8, rd_u64(rm, 8).saturating_add(proto_fee.max(1)));
                wr_u64(rm, 16, rd_u64(rm, 16).wrapping_add(1));
            }
        }
    }

    let ret = net_user_out.to_le_bytes();
    unsafe { sol_set_return_data(ret.as_ptr(), 8) };
    Ok(())
}

braid_program_entrypoint!(process);
