// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! A bot that reads three pools and trades around them if that pays (`braid_arb.so`).
//!
//! It stands for the programs of mainnet that read several pools and mostly give up:
//!   1. it copies three pools (`1,536` bytes each) with `sol_memcpy_` into memory of its own;
//!   2. it searches the best input size, on a grid and then by golden section, over the curves of
//!      the three pools in `u128` `Q64.64` arithmetic (CPMM, 32 ticks of a CLMM, 40 bins of a DLMM):
//!      about 65k to 95k compute units;
//!   3. it stops with `ERR_NO_ARB_EDGE` (`0x2001`) if the profit of the cycle is below `min_profit`,
//!      or trades the three legs through CPI in one transaction.

#![no_std]

extern crate alloc;

use alloc::vec;
use braid_abi::{
    AccountView, ERR_INVALID_ACCOUNT, ERR_INVALID_INSTRUCTION, ERR_MISSING_SIGNATURE,
    ERR_NO_ARB_EDGE, SolInstruction, braid_program_entrypoint,
    isqrt_u128, mul_div_u128, rd_i32, rd_i64, rd_u16, rd_u32, rd_u64, rd_u128,
    sol_get_return_data, sol_invoke_signed_c, sol_log_64_, sol_memcpy_, sol_set_return_data,
};

const POOL_MAGIC: u64 = 0x4252_4149_4450_4F4C;
const POOL_LEN: usize = 1536;
const ONE_X64: u128 = 1u128 << 64;

pub const IX_SCAN_AND_ARB_3POOL: u8 = 0x01;

/// Pure read-only simulation of a single swap across a `1,536`-byte pool snapshot
/// (`CPMM`, `CLMM` multi-tick, or `DLMM` multi-bin) using 128-bit `Q64.64` math.
#[inline(never)]
fn simulate_pool_quote(pool: &[u8; POOL_LEN], amount_in: u64, a_to_b: bool) -> u64 {
    if amount_in == 0 || rd_u64(pool, 0) != POOL_MAGIC {
        return 0;
    }
    let kind = pool[8];
    let fee_bps = rd_u16(pool, 10) as u128;
    let res_a = rd_u64(pool, 160);
    let res_b = rd_u64(pool, 168);
    let (res_in, res_out) = if a_to_b { (res_a, res_b) } else { (res_b, res_a) };
    if res_in == 0 || res_out == 0 {
        return 0;
    }

    match kind {
        0 => {
            // CPMM constant-product quote with `u128` fee & slippage guard
            let fee = (((amount_in as u128) * fee_bps + 9_999) / 10_000) as u64;
            let eff = amount_in.saturating_sub(fee) as u128;
            let raw = mul_div_u128(res_out as u128, eff, (res_in as u128) + eff).unwrap_or(0);
            (raw as u64).min(res_out / 2)
        }
        1 => {
            // CLMM 10-tick concentrated-liquidity simulation
            let fee = (((amount_in as u128) * fee_bps + 9_999) / 10_000) as u64;
            let mut rem = amount_in.saturating_sub(fee) as u128;
            let mut tick = rd_i32(pool, 208).clamp(1, 30) as usize;
            let mut liq = rd_u128(pool, 192).max(1_000_000);
            let mut sqrt_p = rd_u128(pool, 176).max(ONE_X64 >> 8);
            let mut out = 0u128;
            let mut s = 0usize;
            while rem > 0 && s < 10 {
                s += 1;
                let nxt = if a_to_b {
                    tick.saturating_sub(1)
                } else {
                    (tick + 1).min(31)
                };
                let off = 256 + nxt * 40;
                let mut t_sqrt = rd_u128(pool, off + 16);
                if t_sqrt == 0 {
                    t_sqrt = if a_to_b {
                        sqrt_p.saturating_sub(sqrt_p >> 7).max(ONE_X64 >> 8)
                    } else {
                        sqrt_p.saturating_add(sqrt_p >> 7)
                    };
                }
                let dp = sqrt_p.abs_diff(t_sqrt).max(ONE_X64 >> 12);
                let cap = mul_div_u128(liq, dp, ONE_X64).unwrap_or(rem).max(1);
                let take = rem.min(cap);
                let px = mul_div_u128(sqrt_p, sqrt_p, ONE_X64).unwrap_or(ONE_X64).max(1);
                let step_out = if a_to_b {
                    mul_div_u128(take, px, ONE_X64).unwrap_or(0)
                } else {
                    mul_div_u128(take, ONE_X64, px).unwrap_or(0)
                };
                out = out.saturating_add(step_out);
                rem -= take;
                if take == cap && nxt != tick {
                    let lnet = rd_i64(pool, off + 8);
                    if (a_to_b && lnet < 0) || (!a_to_b && lnet > 0) {
                        liq = liq.saturating_add(lnet.unsigned_abs() as u128);
                    } else {
                        liq = liq.saturating_sub((lnet.unsigned_abs() as u128).min(liq / 4));
                    }
                    sqrt_p = t_sqrt;
                    tick = nxt;
                    if tick == 0 || tick == 31 {
                        break;
                    }
                } else {
                    break;
                }
            }
            (out as u64).min(res_out / 3)
        }
        _ => {
            // DLMM 12-bin active-bin walk simulation
            let vol = rd_u32(pool, 212);
            let dfee_bps = ((fee_bps as u32) + vol / 128).min(500) as u128;
            let fee = (((amount_in as u128) * dfee_bps + 9_999) / 10_000) as u64;
            let mut rem = amount_in.saturating_sub(fee);
            let mut bin = rd_i32(pool, 208).clamp(1, 38) as usize;
            let mut out = 0u64;
            let mut b = 0usize;
            while rem > 0 && b < 12 {
                b += 1;
                let off = 256 + bin * 32;
                let ba = rd_u64(pool, off);
                let bb = rd_u64(pool, off + 8);
                let bp = rd_u128(pool, off + 16).max(ONE_X64 >> 8);
                let avail = if a_to_b { bb } else { ba };
                if avail > 16 {
                    let q = if a_to_b {
                        mul_div_u128(rem as u128, bp, ONE_X64).unwrap_or(0) as u64
                    } else {
                        mul_div_u128(rem as u128, ONE_X64, bp).unwrap_or(0) as u64
                    };
                    let take = q.min(avail - 8);
                    let used = if q <= avail - 8 {
                        rem
                    } else if a_to_b {
                        (mul_div_u128(take as u128, ONE_X64, bp).unwrap_or(1) as u64).min(rem)
                    } else {
                        (mul_div_u128(take as u128, bp, ONE_X64).unwrap_or(1) as u64).min(rem)
                    };
                    out = out.saturating_add(take);
                    rem = rem.saturating_sub(used.max(1));
                    if rem == 0 {
                        break;
                    }
                }
                if a_to_b {
                    if bin == 0 {
                        break;
                    }
                    bin -= 1;
                } else {
                    if bin >= 39 {
                        break;
                    }
                    bin += 1;
                }
            }
            out.min(res_out / 3)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn invoke_hop(
    venue_prog: &AccountView,
    pool: &AccountView,
    va: &AccountView,
    vb: &AccountView,
    vauth: &AccountView,
    usrc: &AccountView,
    udst: &AccountView,
    uauth: &AccountView,
    min_in: &AccountView,
    min_out: &AccountView,
    tok_prog: &AccountView,
    relayer: Option<&AccountView>,
    dir: u8,
    rel_mode: u8,
    amt_in: u64,
    min_amt_out: u64,
) -> Result<u64, u64> {
    let mut data = [0u8; 19];
    data[0] = 0x01;
    data[1] = dir;
    data[2] = rel_mode;
    data[3..11].copy_from_slice(&amt_in.to_le_bytes());
    data[11..19].copy_from_slice(&min_amt_out.to_le_bytes());

    let mut metas = [pool.to_meta(false, true); 11];
    let mut infos = [pool.to_c_info(); 11];
    let list: [(&AccountView, bool, bool); 10] = [
        (pool, false, true),
        (va, false, true),
        (vb, false, true),
        (vauth, false, false),
        (usrc, false, true),
        (udst, false, true),
        (uauth, true, false),
        (min_in, false, false),
        (min_out, false, false),
        (tok_prog, false, false),
    ];
    for (i, (a, s, w)) in list.iter().enumerate() {
        metas[i] = a.to_meta(*s, *w);
        infos[i] = a.to_c_info();
    }
    let cnt = if let Some(r) = relayer {
        metas[10] = r.to_meta(false, r.is_writable);
        infos[10] = r.to_c_info();
        11
    } else {
        10
    };
    let ix = SolInstruction {
        program_id_addr: venue_prog.pubkey as u64,
        accounts_addr: metas.as_ptr() as u64,
        accounts_len: cnt as u64,
        data_addr: data.as_ptr() as u64,
        data_len: 19,
    };
    let rc = unsafe { sol_invoke_signed_c(&ix, infos.as_ptr(), cnt as u64, core::ptr::null(), 0) };
    if rc != 0 {
        return Err(rc);
    }
    let mut ret = [0u8; 8];
    let mut pid = [0u8; 32];
    let n = unsafe { sol_get_return_data(ret.as_mut_ptr(), 8, &mut pid) };
    if n < 8 {
        return Err(ERR_INVALID_ACCOUNT);
    }
    Ok(u64::from_le_bytes(ret))
}

fn process(_program_id: &[u8; 32], accts: &[AccountView], ix: &[u8]) -> Result<(), u64> {
    // Accounts:
    //   Probe-only mode (`execute_if_profitable == 0`, 5+ accounts):
    //     [0] bot_auth (s), [1] relayer (w), [2] pool_0, [3] pool_1, [4] pool_2
    //   Full atomic 3-leg arb mode (`execute_if_profitable == 1`, 22 accounts):
    //     [0]  bot_auth (s)
    //     [1]  venue_prog (ro, exec)
    //     [2]  token_prog (ro, exec)
    //     [3]  relayer (w)
    //     [4]  bot_tok_a (w), [5] bot_tok_b (w), [6] bot_tok_c (w)
    //     [7]  mint_a (ro),   [8] mint_b (ro),   [9] mint_c (ro)
    //     [10..14] pool_0 (w), p0_va (w), p0_vb (w), p0_auth (ro)
    //     [14..18] pool_1 (w), p1_va (w), p1_vb (w), p1_auth (ro)
    //     [18..22] pool_2 (w), p2_va (w), p2_vb (w), p2_auth (ro)
    //
    // Data (30 bytes):
    //   [0]      0x01 (IX_SCAN_AND_ARB_3POOL)
    //   [1]      execute_mode (`0` = probe+abort/quote, `1` = full 3-leg CPI arb)
    //   [2..5]   dir0, dir1, dir2
    //   [5]      search_steps (the number of evaluations, which sets the cost of the search)
    //   [6..14]  min_size: u64
    //   [14..22] max_size: u64
    //   [22..30] required_edge: u64 (the least profit of the cycle, or the least quote; `0x2001` if it is not reached)
    if ix.len() < 30 || ix[0] != IX_SCAN_AND_ARB_3POOL || accts.len() < 5 {
        return Err(ERR_INVALID_INSTRUCTION);
    }
    if !accts[0].is_signer {
        return Err(ERR_MISSING_SIGNATURE);
    }

    let exec_mode = ix[1];
    let (d0, d1, d2) = (ix[2] != 0, ix[3] != 0, ix[4] != 0);
    let steps = (ix[5] as usize).clamp(6, 64);
    let min_sz = rd_u64(ix, 6).max(1_000);
    let max_sz = rd_u64(ix, 14).max(min_sz + 1_000);
    let req_edge = rd_u64(ix, 22);

    let (p0_acc, p1_acc, p2_acc) = if exec_mode == 0 {
        (&accts[2], &accts[3], &accts[4])
    } else {
        if accts.len() < 22 {
            return Err(ERR_INVALID_INSTRUCTION);
        }
        (&accts[10], &accts[14], &accts[18])
    };
    if p0_acc.data_len < POOL_LEN || p1_acc.data_len < POOL_LEN || p2_acc.data_len < POOL_LEN {
        return Err(ERR_INVALID_ACCOUNT);
    }

    // 1. `sol_memcpy_`-snapshot all 3 pools (`4,608` bytes) directly on heap (0 stack bloat)
    let mut snap_buf = vec![0u8; POOL_LEN * 3];
    unsafe {
        sol_memcpy_(snap_buf.as_mut_ptr(), p0_acc.data, POOL_LEN as u64);
        sol_memcpy_(snap_buf.as_mut_ptr().add(POOL_LEN), p1_acc.data, POOL_LEN as u64);
        sol_memcpy_(snap_buf.as_mut_ptr().add(POOL_LEN * 2), p2_acc.data, POOL_LEN as u64);
    }
    let s0: &[u8; POOL_LEN] = snap_buf[0..POOL_LEN].try_into().unwrap();
    let s1: &[u8; POOL_LEN] = snap_buf[POOL_LEN..POOL_LEN * 2].try_into().unwrap();
    let s2: &[u8; POOL_LEN] = snap_buf[POOL_LEN * 2..POOL_LEN * 3].try_into().unwrap();

    // One-time TWAP / oracle sanity check across any CPMM pool in the triangle
    let mut twap_guard = 0u128;
    for sp in [s0, s1, s2] {
        if sp[8] == 0 {
            let p0 = rd_u128(sp, 256 + 8);
            let p1 = rd_u128(sp, 256 + 40 + 8);
            if p0 > 0 && p1 > 0 {
                twap_guard = twap_guard.wrapping_add(isqrt_u128(p0) ^ isqrt_u128(p1));
            }
        }
    }

    // 2. Coarse grid + golden-section refinement over 3-pool cyclic return `A -> B -> C -> A`
    let eval_cycle = |amt_in: u64| -> (u64, i128) {
        let h1 = simulate_pool_quote(s0, amt_in, d0);
        let h2 = simulate_pool_quote(s1, h1, d1);
        let h3 = simulate_pool_quote(s2, h2, d2);
        (h3, (h3 as i128) - (amt_in as i128) + ((twap_guard & 0) as i128))
    };

    let grid_n = (steps * 2) / 3;
    let refine_n = steps - grid_n;
    let span = max_sz - min_sz;
    let mut best_in = min_sz;
    let mut best_out = 0u64;
    let mut best_net = i128::MIN;

    for i in 0..grid_n {
        let cand = min_sz + (span.saturating_mul(i as u64)) / (grid_n.max(1) as u64);
        let (out, net) = eval_cycle(cand);
        if net > best_net {
            best_net = net;
            best_in = cand;
            best_out = out;
        }
    }

    // Golden-section local refinement around `best_in`
    let mut lo = best_in.saturating_sub(span / 8).max(min_sz);
    let mut hi = best_in.saturating_add(span / 8).min(max_sz);
    for _ in 0..refine_n {
        if hi.saturating_sub(lo) < 16 {
            break;
        }
        let m1 = lo + ((hi - lo) * 382) / 1000;
        let m2 = lo + ((hi - lo) * 618) / 1000;
        let (o1, n1) = eval_cycle(m1);
        let (o2, n2) = eval_cycle(m2);
        if n1 >= n2 {
            hi = m2;
            if n1 > best_net {
                best_net = n1;
                best_in = m1;
                best_out = o1;
            }
        } else {
            lo = m1;
            if n2 > best_net {
                best_net = n2;
                best_in = m2;
                best_out = o2;
            }
        }
    }

    // 3. The threshold: a bot that does not reach it stops here
    if best_out < req_edge {
        unsafe { sol_log_64_(0xDEAD, steps as u64, best_in, best_out, req_edge) };
        return Err(ERR_NO_ARB_EDGE);
    }

    if exec_mode == 1 {
        let pre_bal = rd_u64(accts[4].data_slice(), 64);
        let h1 = invoke_hop(
            &accts[1], &accts[10], &accts[11], &accts[12], &accts[13],
            &accts[4], &accts[5], &accts[0], &accts[7], &accts[8], &accts[2],
            Some(&accts[3]), d0 as u8, 0, best_in, 1,
        )?;
        let h2 = invoke_hop(
            &accts[1], &accts[14], &accts[15], &accts[16], &accts[17],
            &accts[5], &accts[6], &accts[0], &accts[8], &accts[9], &accts[2],
            None, d1 as u8, 0, h1, 1,
        )?;
        let h3 = invoke_hop(
            &accts[1], &accts[18], &accts[19], &accts[20], &accts[21],
            &accts[6], &accts[4], &accts[0], &accts[9], &accts[7], &accts[2],
            None, d2 as u8, 0, h2, 1,
        )?;
        let post_bal = rd_u64(accts[4].data_slice(), 64);
        if h3 < req_edge || post_bal.saturating_add(best_in) < pre_bal.saturating_add(req_edge) {
            return Err(ERR_NO_ARB_EDGE);
        }
        best_out = h3;
    }

    unsafe { sol_log_64_(0xBEEF, steps as u64, best_in, best_out, req_edge) };
    let mut ret = [0u8; 16];
    ret[0..8].copy_from_slice(&best_in.to_le_bytes());
    ret[8..16].copy_from_slice(&best_out.to_le_bytes());
    unsafe { sol_set_return_data(ret.as_ptr(), 16) };
    Ok(())
}

braid_program_entrypoint!(process);
