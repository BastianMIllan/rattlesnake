// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! A router through two or three pools (`braid_router.so`).
//!
//! Each hop is a cross-program invocation of the venue, which invokes the token program
//! (`router -> venue -> token`, depth 3). What a hop brought in, after the transfer fee of the
//! token program, is what the next hop spends, and the last one has to bring in a minimum.

#![no_std]

use braid_abi::{
    AccountView, ERR_INVALID_ACCOUNT, ERR_INVALID_INSTRUCTION, ERR_MISSING_SIGNATURE,
    ERR_SLIPPAGE_EXCEEDED, SolAccountMeta, SolInstruction,
    braid_program_entrypoint, rd_u64, sol_get_return_data, sol_invoke_signed_c, sol_log_64_,
    sol_set_return_data,
};

pub const IX_ROUTE_2HOP: u8 = 0x02;
pub const IX_ROUTE_3HOP: u8 = 0x03;

#[allow(clippy::too_many_arguments)]
fn invoke_venue_hop(
    venue_prog: &AccountView,
    pool: &AccountView,
    vault_a: &AccountView,
    vault_b: &AccountView,
    vault_auth: &AccountView,
    user_src: &AccountView,
    user_dst: &AccountView,
    user_auth: &AccountView,
    mint_in: &AccountView,
    mint_out: &AccountView,
    token_prog: &AccountView,
    relayer: Option<&AccountView>,
    direction: u8,
    relayer_mode: u8,
    amount_in: u64,
    min_out: u64,
) -> Result<u64, u64> {
    let mut data = [0u8; 19];
    data[0] = 0x01; // IX_SWAP
    data[1] = direction;
    data[2] = relayer_mode;
    data[3..11].copy_from_slice(&amount_in.to_le_bytes());
    data[11..19].copy_from_slice(&min_out.to_le_bytes());

    let mut metas = [SolAccountMeta {
        pubkey_addr: 0,
        is_writable: 0,
        is_signer: 0,
        _padding: [0; 6],
    }; 11];
    let mut infos = [pool.to_c_info(); 11];

    let base_accts: [(&AccountView, bool, bool); 10] = [
        (pool, false, true),
        (vault_a, false, true),
        (vault_b, false, true),
        (vault_auth, false, false),
        (user_src, false, true),
        (user_dst, false, true),
        (user_auth, true, false),
        (mint_in, false, false),
        (mint_out, false, false),
        (token_prog, false, false),
    ];
    for (i, (a, sig, wr)) in base_accts.iter().enumerate() {
        metas[i] = a.to_meta(*sig, *wr);
        infos[i] = a.to_c_info();
    }
    let count = if let Some(rel) = relayer {
        metas[10] = rel.to_meta(false, rel.is_writable);
        infos[10] = rel.to_c_info();
        11
    } else {
        10
    };

    let ix = SolInstruction {
        program_id_addr: venue_prog.pubkey as u64,
        accounts_addr: metas.as_ptr() as u64,
        accounts_len: count as u64,
        data_addr: data.as_ptr() as u64,
        data_len: data.len() as u64,
    };
    let rc = unsafe { sol_invoke_signed_c(&ix, infos.as_ptr(), count as u64, core::ptr::null(), 0) };
    if rc != 0 {
        return Err(rc);
    }

    let mut ret_buf = [0u8; 8];
    let mut ret_prog = [0u8; 32];
    let n = unsafe { sol_get_return_data(ret_buf.as_mut_ptr(), 8, &mut ret_prog) };
    if n < 8 {
        return Err(ERR_INVALID_ACCOUNT);
    }
    Ok(u64::from_le_bytes(ret_buf))
}

fn process(_program_id: &[u8; 32], accts: &[AccountView], ix: &[u8]) -> Result<(), u64> {
    if ix.is_empty() {
        return Err(ERR_INVALID_INSTRUCTION);
    }
    match ix[0] {
        IX_ROUTE_2HOP => {
            // Accounts (18):
            //   [0]  user_auth (s)
            //   [1]  venue_prog (ro, exec)
            //   [2]  token_prog (ro, exec)
            //   [3]  relayer (w)
            //   [4]  user_tok_0 (w)
            //   [5]  user_tok_1 (w)
            //   [6]  user_tok_2 (w)
            //   [7]  mint_0 (ro)
            //   [8]  mint_1 (ro)
            //   [9]  mint_2 (ro)
            //   [10] pool_0 (w), [11] p0_va (w), [12] p0_vb (w), [13] p0_auth (ro)
            //   [14] pool_1 (w), [15] p1_va (w), [16] p1_vb (w), [17] p1_auth (ro)
            // Data (20 bytes):
            //   [0] 0x02, [1] dir0, [2] dir1, [3] relayer_mode, [4..12] amount_in, [12..20] min_final_out
            if ix.len() < 20 || accts.len() < 18 {
                return Err(ERR_INVALID_INSTRUCTION);
            }
            if !accts[0].is_signer {
                return Err(ERR_MISSING_SIGNATURE);
            }
            let (dir0, dir1, rel_mode) = (ix[1], ix[2], ix[3]);
            let amount_in = rd_u64(ix, 4);
            let min_final_out = rd_u64(ix, 12);

            let hop1_out = invoke_venue_hop(
                &accts[1], &accts[10], &accts[11], &accts[12], &accts[13],
                &accts[4], &accts[5], &accts[0], &accts[7], &accts[8], &accts[2],
                Some(&accts[3]), dir0, rel_mode, amount_in, 1,
            )?;
            let final_out = invoke_venue_hop(
                &accts[1], &accts[14], &accts[15], &accts[16], &accts[17],
                &accts[5], &accts[6], &accts[0], &accts[8], &accts[9], &accts[2],
                None, dir1, 0, hop1_out, min_final_out,
            )?;
            if final_out < min_final_out {
                return Err(ERR_SLIPPAGE_EXCEEDED);
            }
            unsafe { sol_log_64_(2, amount_in, hop1_out, final_out, min_final_out) };
            let ret = final_out.to_le_bytes();
            unsafe { sol_set_return_data(ret.as_ptr(), 8) };
            Ok(())
        }
        IX_ROUTE_3HOP => {
            // Accounts (24):
            //   [0..4]   user_auth (s), venue_prog, token_prog, relayer (w)
            //   [4..8]   user_tok_0, user_tok_1, user_tok_2, user_tok_3 (all w)
            //   [8..12]  mint_0, mint_1, mint_2, mint_3 (all ro)
            //   [12..16] pool_0, p0_va, p0_vb, p0_auth
            //   [16..20] pool_1, p1_va, p1_vb, p1_auth
            //   [20..24] pool_2, p2_va, p2_vb, p2_auth
            // Data (21 bytes):
            //   [0] 0x03, [1] dir0, [2] dir1, [3] dir2, [4] relayer_mode, [5..13] amount_in, [13..21] min_final_out
            if ix.len() < 21 || accts.len() < 24 {
                return Err(ERR_INVALID_INSTRUCTION);
            }
            if !accts[0].is_signer {
                return Err(ERR_MISSING_SIGNATURE);
            }
            let (dir0, dir1, dir2, rel_mode) = (ix[1], ix[2], ix[3], ix[4]);
            let amount_in = rd_u64(ix, 5);
            let min_final_out = rd_u64(ix, 13);

            let hop1_out = invoke_venue_hop(
                &accts[1], &accts[12], &accts[13], &accts[14], &accts[15],
                &accts[4], &accts[5], &accts[0], &accts[8], &accts[9], &accts[2],
                Some(&accts[3]), dir0, rel_mode, amount_in, 1,
            )?;
            let hop2_out = invoke_venue_hop(
                &accts[1], &accts[16], &accts[17], &accts[18], &accts[19],
                &accts[5], &accts[6], &accts[0], &accts[9], &accts[10], &accts[2],
                None, dir1, 0, hop1_out, 1,
            )?;
            let final_out = invoke_venue_hop(
                &accts[1], &accts[20], &accts[21], &accts[22], &accts[23],
                &accts[6], &accts[7], &accts[0], &accts[10], &accts[11], &accts[2],
                None, dir2, 0, hop2_out, min_final_out,
            )?;
            if final_out < min_final_out {
                return Err(ERR_SLIPPAGE_EXCEEDED);
            }
            unsafe { sol_log_64_(3, amount_in, hop1_out, hop2_out, final_out) };
            let ret = final_out.to_le_bytes();
            unsafe { sol_set_return_data(ret.as_ptr(), 8) };
            Ok(())
        }
        _ => Err(ERR_INVALID_INSTRUCTION),
    }
}

braid_program_entrypoint!(process);
