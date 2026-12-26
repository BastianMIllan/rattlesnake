// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The blocks of DeFi Braid, and the files of the window (../../one-hour/data/FORMAT.md).
//!
//! A block is made in ten batches, each with
//!   1. 10 swaps on single pools, eight of them on the two hot pools;
//!   2. 18 routes through two or three pools (version 0, with lookup tables);
//!   3. 12 bots with durable nonces that read three pools, search for a cycle that pays, and stop if there is none;
//!   4. up to 58 more such bots (version 0), one in six of which trades the cycle if it pays.
//! The bots of the fourth kind fill the block up to a ceiling of cost below the limits of a block.
//! A swap may also name one of 16 relayer accounts writable; most of them leave it as it was.
//! The transactions carry Ed25519 signatures of one or two signers. They are then packed into entries
//! in which no two transactions conflict.

use {
    crate::{
        parent::BuiltParent,
        state::{
            BraidWorld, EPOCH, NUM_MINTS, NUM_NONCE_BOTS, NUM_POOLS, NUM_RELAYERS, NUM_TRADERS,
            Rng64, SHRED_VERSION, det_seed,
        },
    },
    serde_json::{Value, json},
    sha2::{Digest, Sha256},
    solana_compute_budget_interface::ComputeBudgetInstruction,
    solana_hash::Hash,
    solana_instruction::{AccountMeta, Instruction},
    solana_keypair::Keypair,
    solana_message::{AddressLookupTableAccount, VersionedMessage, legacy, v0},
    solana_nonce::state::DurableNonce,
    solana_pubkey::Pubkey,
    solana_signer::Signer,
    solana_system_interface::instruction as system_instruction,
    solana_transaction::versioned::VersionedTransaction,
    std::{
        collections::HashMap,
        fs::{self, File},
        io::Write,
        path::Path,
    },
};

const ROW_LEN: usize = 384;
const RECEIPT_LEN: usize = 72;

// Safe per-block and per-writable-account cost ceilings inside Solana's 100M / 40M SIMD-0286 limits
const MAX_SAFE_BLOCK_COST: u64 = 98_500_000;
const MAX_SAFE_ACCT_COST: u64 = 38_500_000;

struct BuiltTx {
    wire: Vec<u8>,
    sigs: Vec<[u8; 64]>,
    is_v0: bool,
    est_cost: u64,
    writable_keys: Vec<Pubkey>,
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

fn sha256_file(p: &Path) -> String {
    let bytes = fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    format!("{:x}", Sha256::digest(&bytes))
}

fn signature_merkle_root(sigs: &[[u8; 64]]) -> [u8; 32] {
    let mut level: Vec<[u8; 32]> = sigs.iter().map(|s| sha256(&[&[0u8], s])).collect();
    while level.len() > 1 {
        level = level
            .chunks(2)
            .map(|pair| sha256(&[&[1u8], &pair[0], pair.last().unwrap()]))
            .collect();
    }
    level[0]
}

fn zstd_pack_with_size(raw: &[u8]) -> Vec<u8> {
    let mut cctx = zstd::zstd_safe::CCtx::create();
    cctx.set_parameter(zstd::zstd_safe::CParameter::CompressionLevel(3))
        .unwrap();
    cctx.set_parameter(zstd::zstd_safe::CParameter::ContentSizeFlag(true))
        .unwrap();
    cctx.set_pledged_src_size(Some(raw.len() as u64)).unwrap();
    let mut out = vec![0u8; zstd::zstd_safe::compress_bound(raw.len())];
    let n = cctx.compress2(&mut out, raw).unwrap();
    out.truncate(n);
    out
}

fn encode_header_marker(parent_slot: u64, parent_block_id: &[u8; 32]) -> Vec<u8> {
    let mut b = Vec::with_capacity(54);
    b.extend_from_slice(&0u64.to_le_bytes()); // marker tag
    b.extend_from_slice(&1u16.to_le_bytes()); // VersionedBlockMarker::V1
    b.push(1u8); // BlockMarkerV1::BlockHeader
    b.extend_from_slice(&41u16.to_le_bytes()); // 1 + 8 + 32
    b.push(1u8); // VersionedBlockHeader::V1
    b.extend_from_slice(&parent_slot.to_le_bytes());
    b.extend_from_slice(parent_block_id);
    b
}

fn encode_footer_marker(bank_hash: &[u8; 32], nanos: u64) -> Vec<u8> {
    let agent = b"defi-braid/1.0";
    let payload_len = (1 + 32 + 8 + 1 + agent.len() + 3) as u16;
    let mut b = Vec::with_capacity(13 + payload_len as usize);
    b.extend_from_slice(&0u64.to_le_bytes()); // marker tag
    b.extend_from_slice(&1u16.to_le_bytes()); // VersionedBlockMarker::V1
    b.push(0u8); // BlockMarkerV1::BlockFooter
    b.extend_from_slice(&payload_len.to_le_bytes());
    b.push(1u8); // VersionedBlockFooter::V1
    b.extend_from_slice(bank_hash);
    b.extend_from_slice(&nanos.to_le_bytes());
    b.push(agent.len() as u8);
    b.extend_from_slice(agent);
    b.extend_from_slice(&[0u8, 0u8, 0u8]); // no finalization / skip / notar reward certs
    b
}

fn join_components(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(parts.len() as u32).to_le_bytes());
    for p in parts {
        out.extend_from_slice(&(p.len() as u32).to_le_bytes());
    }
    out.resize((out.len() + 7) & !7, 0);
    for p in parts {
        out.extend_from_slice(p);
    }
    out
}

fn split_components(b: &[u8]) -> Vec<Vec<u8>> {
    let n = u32::from_le_bytes(b[0..4].try_into().unwrap()) as usize;
    let mut at = (4 + 4 * n + 7) & !7;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let len = u32::from_le_bytes(b[4 + 4 * i..8 + 4 * i].try_into().unwrap()) as usize;
        out.push(b[at..at + len].to_vec());
        at += len;
    }
    out
}

fn sign_tx(
    payer: &Keypair,
    extra_signer: Option<&Keypair>,
    ixs: &[Instruction],
    recent_bh: Hash,
    alts: &[AddressLookupTableAccount],
    cu_limit: u32,
) -> BuiltTx {
    let mut writable_keys = Vec::new();
    writable_keys.push(payer.pubkey());
    for ix in ixs {
        for m in &ix.accounts {
            if m.is_writable && !writable_keys.contains(&m.pubkey) {
                writable_keys.push(m.pubkey);
            }
        }
    }

    let (msg, is_v0) = if !alts.is_empty() {
        let m = v0::Message::try_compile(&payer.pubkey(), ixs, alts, recent_bh)
            .expect("compile v0 message");
        let uses_alt = !m.address_table_lookups.is_empty();
        if uses_alt {
            (VersionedMessage::V0(m), true)
        } else {
            (
                VersionedMessage::Legacy(legacy::Message::new_with_blockhash(
                    ixs,
                    Some(&payer.pubkey()),
                    &recent_bh,
                )),
                false,
            )
        }
    } else {
        (
            VersionedMessage::Legacy(legacy::Message::new_with_blockhash(
                ixs,
                Some(&payer.pubkey()),
                &recent_bh,
            )),
            false,
        )
    };

    let vtx = match extra_signer {
        Some(es) if es.pubkey() != payer.pubkey() => {
            VersionedTransaction::try_new(msg, &[payer, es]).expect("sign 2-signer tx")
        }
        _ => VersionedTransaction::try_new(msg, &[payer]).expect("sign 1-signer tx"),
    };
    let wire = wincode::serialize(&vtx).expect("wincode serialize tx");
    let sigs: Vec<[u8; 64]> = vtx
        .signatures
        .iter()
        .map(|s| <[u8; 64]>::from(*s))
        .collect();
    // Exact upper bound on Solana CostModel::estimate_cost:
    //   720/sig + 300/write-lock + data_bytes/4 + 64 (256 KiB loaded-data limit) + cu_limit
    let est_cost = (sigs.len() as u64) * 720
        + (writable_keys.len() as u64) * 300
        + ((wire.len() as u64) / 4)
        + 128
        + (cu_limit as u64);

    BuiltTx {
        wire,
        sigs,
        is_v0,
        est_cost,
        writable_keys,
    }
}

fn admit_tx(
    tx: BuiltTx,
    block_cost: &mut u64,
    acct_cost: &mut HashMap<Pubkey, u64>,
    tx_versions: &mut [u64; 3],
    block_txs: &mut Vec<BuiltTx>,
) -> bool {
    if *block_cost + tx.est_cost > MAX_SAFE_BLOCK_COST {
        return false;
    }
    for k in &tx.writable_keys {
        if acct_cost.get(k).copied().unwrap_or(0) + tx.est_cost > MAX_SAFE_ACCT_COST {
            return false;
        }
    }
    *block_cost += tx.est_cost;
    for k in &tx.writable_keys {
        *acct_cost.entry(*k).or_insert(0) += tx.est_cost;
    }
    if tx.is_v0 {
        tx_versions[1] += 1;
    } else {
        tx_versions[0] += 1;
    }
    block_txs.push(tx);
    true
}

pub fn generate_blocks(
    world: &BraidWorld,
    parent: &BuiltParent,
    num_blocks: usize,
    out_window: &Path,
) {
    // Precompute 2-hop paths `(pool0, dir0, mid_tok, pool1, dir1, out_tok)` for every input token,
    // 3-hop paths `(p0, d0, p1, d1, p2, d2, t0, t1, t2, t3)`, and cycles of three pools
    let mut routes_2hop: Vec<(usize, u8, usize, u8, [usize; 3])> = Vec::new();
    for p0 in &world.pools {
        for &(t0, t1, d0) in &[(p0.token_a, p0.token_b, 1u8), (p0.token_b, p0.token_a, 0u8)] {
            for p1 in &world.pools {
                if p1.id == p0.id {
                    continue;
                }
                for &(m1, t2, d1) in &[(p1.token_a, p1.token_b, 1u8), (p1.token_b, p1.token_a, 0u8)]
                {
                    if m1 == t1 && t2 != t0 {
                        routes_2hop.push((p0.id, d0, p1.id, d1, [t0, t1, t2]));
                    }
                }
            }
        }
    }

    let mut routes_3hop: Vec<(usize, u8, usize, u8, usize, u8, [usize; 4])> = Vec::new();
    let mut cycles_3pool: Vec<(usize, u8, usize, u8, usize, u8, [usize; 3])> = Vec::new();
    for &(p0, d0, p1, d1, [t0, t1, t2]) in &routes_2hop {
        for p2 in &world.pools {
            if p2.id == p0 || p2.id == p1 {
                continue;
            }
            for &(m2, t3, d2) in &[(p2.token_a, p2.token_b, 1u8), (p2.token_b, p2.token_a, 0u8)] {
                if m2 == t2 {
                    if t3 == t0 {
                        cycles_3pool.push((p0, d0, p1, d1, p2.id, d2, [t0, t1, t2]));
                    } else if t3 != t1 {
                        routes_3hop.push((p0, d0, p1, d1, p2.id, d2, [t0, t1, t2, t3]));
                    }
                }
            }
        }
    }
    assert!(!routes_2hop.is_empty() && !routes_3hop.is_empty() && !cycles_3pool.is_empty());

    let alt_accounts: Vec<AddressLookupTableAccount> = world
        .alts
        .iter()
        .map(|a| AddressLookupTableAccount {
            key: a.pubkey,
            addresses: a.addresses.clone(),
        })
        .collect();

    // Helper returning the relevant ALTs `[global0, global1, optional_trader_alt]` for `trader_idx`
    let alts_for_trader = |trader_idx: usize| -> Vec<AddressLookupTableAccount> {
        let mut v = vec![alt_accounts[0].clone(), alt_accounts[1].clone()];
        let grp = trader_idx / 30;
        if 2 + grp < alt_accounts.len() {
            v.push(alt_accounts[2 + grp].clone());
        }
        v
    };

    // Track advancing durable nonces across blocks (`DurableNonce::from_blockhash(&prev_block_tip)`)
    let mut bot_nonces: Vec<Hash> = vec![*parent.initial_durable_nonce.as_hash(); NUM_NONCE_BOTS];
    let mut recent_hashes: Vec<Hash> = parent.blockhash_queue.clone();

    let mut slots_idx = Vec::with_capacity((num_blocks + 1) * ROW_LEN);
    // Row 0: parent slot row
    {
        let mut r0 = [0u8; ROW_LEN];
        r0[0..8].copy_from_slice(&parent.parent_slot.to_le_bytes());
        r0[8..16].copy_from_slice(&parent.parent_of_parent_slot.to_le_bytes());
        r0[16..20].copy_from_slice(&4u32.to_le_bytes()); // PARENT flag
        r0[72..80].copy_from_slice(&parent.parent_height.to_le_bytes());
        r0[80..88].copy_from_slice(&parent.parent_time_secs.to_le_bytes());
        r0[88..90].copy_from_slice(&parent.parent_leader_rank.to_le_bytes());
        r0[90..92].copy_from_slice(&parent.parent_leader_pub_rank.to_le_bytes());
        r0[96..128].copy_from_slice(parent.parent_leader_id.as_ref());
        r0[128..160].copy_from_slice(parent.parent_leader_vote.as_ref());
        r0[160..192].copy_from_slice(parent.parent_block_id.as_ref());
        r0[224..256].copy_from_slice(parent.parent_bank_hash.as_ref());
        r0[256..288].copy_from_slice(parent.parent_blockhash.as_ref());
        slots_idx.extend_from_slice(&r0);
    }

    let mut blocks_file = File::create(out_window.join("blocks.bin")).unwrap();
    let mut blocks_offset = 0u64;
    let mut total_txs = 0u64;
    let mut total_sigs = 0u64;
    let mut total_entries = 0u64;
    let mut total_raw_bytes = 0u64;
    let mut tx_versions = [0u64; 3]; // [legacy, v0, v1]

    let mut prev_slot = parent.parent_slot;
    let mut prev_block_id: [u8; 32] = parent.parent_block_id.to_bytes();
    let mut prev_blockhash: [u8; 32] = parent.parent_blockhash.to_bytes();
    let mut prev_height = parent.parent_height;

    let mut rng = Rng64(0xDEF1_B2A1_D202_6125);

    // Weights of the 16 relayers, skewed towards the first five
    let relayer_weights: [u64; NUM_RELAYERS] = [
        220, 180, 140, 110, 85, 65, 50, 40, 32, 26, 20, 16, 14, 12, 10, 8,
    ];
    let relayer_sum: u64 = relayer_weights.iter().sum();

    for b_idx in 0..num_blocks {
        let slot = parent.parent_slot + 1 + (b_idx as u64);
        let height = prev_height + 1;
        let nanos = ((parent.parent_time_secs as u64) * 1_000_000_000)
            + ((b_idx as u64 + 1) * 400_000_000);
        let time_secs = (nanos / 1_000_000_000) as i64;

        let sched_rank = parent.schedule[((slot % 432_000) / 4) as usize];
        let (leader_vote, leader_id, leader_pub_rank) = parent.leaders_by_rank[sched_rank as usize];

        let mut block_cost = 0u64;
        let mut acct_cost: HashMap<Pubkey, u64> = HashMap::with_capacity(2048);
        let mut block_txs: Vec<BuiltTx> = Vec::with_capacity(800);

        let pick_relayer = |rng: &mut Rng64, acct_cost: &HashMap<Pubkey, u64>, need_cu: u64| -> usize {
            let mut draw = rng.next() % relayer_sum;
            let mut chosen = 0usize;
            for (i, &w) in relayer_weights.iter().enumerate() {
                if draw < w {
                    chosen = i;
                    break;
                }
                draw -= w;
            }
            for off in 0..NUM_RELAYERS {
                let idx = (chosen + off) % NUM_RELAYERS;
                if acct_cost.get(&world.relayers[idx]).copied().unwrap_or(0) + need_cu + 4000
                    <= MAX_SAFE_ACCT_COST
                {
                    return idx;
                }
            }
            chosen
        };

        // A recent blockhash from one of the last 64 blocks
        let pick_bh = |rng: &mut Rng64, recent: &[Hash]| -> Hash {
            let age = (rng.next() % 64) as usize;
            recent[recent.len() - 1 - age.min(recent.len() - 1)]
        };

        let trader_base = (b_idx * 773) % NUM_TRADERS;
        let mut trader_cursor = 0usize;
        let nonce_group = (b_idx % 4) * 120; // 120 durable-nonce bots fire per block (each bot every 4 blocks)
        let mut tx_seq = (b_idx as u64) * 10_000;

        for batch in 0..10usize {
            // 1. 10 swaps on single pools per batch (100 per block)
            for s_i in 0..10usize {
                let t_idx = (trader_base + NUM_NONCE_BOTS + trader_cursor)
                    % (NUM_TRADERS - NUM_NONCE_BOTS)
                    + NUM_NONCE_BOTS;
                trader_cursor += 1;
                let pool_id = match s_i {
                    0..=3 => 0, // Hot Pool #1: SOL/MEME1 (CPMM)
                    4..=7 => 8, // Hot Pool #2: SOL/MEME2 (CLMM)
                    8 => 16 + (batch & 1),
                    _ => (rng.next() as usize) % NUM_POOLS,
                };
                let p = &world.pools[pool_id];
                let a_to_b = ((b_idx + batch + s_i) & 1) as u8;
                let (m_in, m_out) = if a_to_b != 0 {
                    (p.token_a, p.token_b)
                } else {
                    (p.token_b, p.token_a)
                };
                let cu_limit = 34_000u32;
                let rel_idx = pick_relayer(&mut rng, &acct_cost, cu_limit as u64);
                let rel_mode = u8::from((rng.next() % 100) < 8);
                let co_sign = (rng.next() % 100) < 15;
                let amt_in = rng.range(200_000, 4_000_000);
                let min_out = if (rng.next() % 20) == 0 {
                    u64::MAX / 2
                } else {
                    1
                };

                let mut ix_data = [0u8; 19];
                ix_data[0] = 0x01;
                ix_data[1] = a_to_b;
                ix_data[2] = rel_mode;
                ix_data[3..11].copy_from_slice(&amt_in.to_le_bytes());
                ix_data[11..19].copy_from_slice(&min_out.to_le_bytes());

                tx_seq += 1;
                let ixs = [
                    ComputeBudgetInstruction::set_compute_unit_limit(cu_limit),
                    ComputeBudgetInstruction::set_loaded_accounts_data_size_limit(256 * 1024),
                    ComputeBudgetInstruction::set_compute_unit_price(1_200 + tx_seq),
                    Instruction {
                        program_id: world.prog_venues,
                        accounts: vec![
                            AccountMeta::new(p.pubkey, false),
                            AccountMeta::new(p.vault_a, false),
                            AccountMeta::new(p.vault_b, false),
                            AccountMeta::new_readonly(p.vault_auth, false),
                            AccountMeta::new(world.trader_tokens[t_idx][m_in], false),
                            AccountMeta::new(world.trader_tokens[t_idx][m_out], false),
                            AccountMeta::new_readonly(world.traders[t_idx].pubkey(), true),
                            AccountMeta::new_readonly(world.mints[m_in], false),
                            AccountMeta::new_readonly(world.mints[m_out], false),
                            AccountMeta::new_readonly(world.prog_token, false),
                            AccountMeta::new(world.relayers[rel_idx], co_sign),
                        ],
                        data: ix_data.to_vec(),
                    },
                ];
                let bh = pick_bh(&mut rng, &recent_hashes);
                let alts = if (s_i & 1) == 0 {
                    alts_for_trader(t_idx)
                } else {
                    vec![]
                };
                let tx = sign_tx(
                    &world.traders[t_idx],
                    co_sign.then(|| &world.relayer_signers[rel_idx]),
                    &ixs,
                    bh,
                    &alts,
                    cu_limit,
                );
                let _ = admit_tx(tx, &mut block_cost, &mut acct_cost, &mut tx_versions, &mut block_txs);
            }

            // 2. 18 routes through two or three pools per batch (180 per block, version 0 with lookup tables)
            for r_i in 0..18usize {
                let t_idx = (trader_base + NUM_NONCE_BOTS + trader_cursor)
                    % (NUM_TRADERS - NUM_NONCE_BOTS)
                    + NUM_NONCE_BOTS;
                trader_cursor += 1;
                let is_3hop = (r_i % 3) == 2; // 12 x 2-hop + 6 x 3-hop per batch
                let amt_in = rng.range(250_000, 2_500_000);
                let tight_slip = (rng.next() % 12) == 0; // ~8.3% slippage abort
                let min_final = if tight_slip { u64::MAX / 2 } else { 1 };
                let rel_mode = u8::from((rng.next() % 100) < 8);

                if !is_3hop {
                    let cu_limit = 56_000u32;
                    let rel_idx = pick_relayer(&mut rng, &acct_cost, cu_limit as u64);
                    let &(p0_id, d0, p1_id, d1, [m0, m1, m2]) =
                        &routes_2hop[(rng.next() as usize) % routes_2hop.len()];
                    let (p0, p1) = (&world.pools[p0_id], &world.pools[p1_id]);
                    let mut data = [0u8; 20];
                    data[0] = 0x02;
                    data[1] = d0;
                    data[2] = d1;
                    data[3] = rel_mode;
                    data[4..12].copy_from_slice(&amt_in.to_le_bytes());
                    data[12..20].copy_from_slice(&min_final.to_le_bytes());

                    tx_seq += 1;
                    let ixs = [
                        ComputeBudgetInstruction::set_compute_unit_limit(cu_limit),
                        ComputeBudgetInstruction::set_loaded_accounts_data_size_limit(256 * 1024),
                        ComputeBudgetInstruction::set_compute_unit_price(2_000 + tx_seq),
                        Instruction {
                            program_id: world.prog_router,
                            accounts: vec![
                                AccountMeta::new_readonly(world.traders[t_idx].pubkey(), true),
                                AccountMeta::new_readonly(world.prog_venues, false),
                                AccountMeta::new_readonly(world.prog_token, false),
                                AccountMeta::new(world.relayers[rel_idx], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m0], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m1], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m2], false),
                                AccountMeta::new_readonly(world.mints[m0], false),
                                AccountMeta::new_readonly(world.mints[m1], false),
                                AccountMeta::new_readonly(world.mints[m2], false),
                                AccountMeta::new(p0.pubkey, false),
                                AccountMeta::new(p0.vault_a, false),
                                AccountMeta::new(p0.vault_b, false),
                                AccountMeta::new_readonly(p0.vault_auth, false),
                                AccountMeta::new(p1.pubkey, false),
                                AccountMeta::new(p1.vault_a, false),
                                AccountMeta::new(p1.vault_b, false),
                                AccountMeta::new_readonly(p1.vault_auth, false),
                            ],
                            data: data.to_vec(),
                        },
                    ];
                    let bh = pick_bh(&mut rng, &recent_hashes);
                    let tx = sign_tx(
                        &world.traders[t_idx],
                        None,
                        &ixs,
                        bh,
                        &alts_for_trader(t_idx),
                        cu_limit,
                    );
                    let _ = admit_tx(tx, &mut block_cost, &mut acct_cost, &mut tx_versions, &mut block_txs);
                } else {
                    let cu_limit = 80_000u32;
                    let rel_idx = pick_relayer(&mut rng, &acct_cost, cu_limit as u64);
                    let &(p0_id, d0, p1_id, d1, p2_id, d2, [m0, m1, m2, m3]) =
                        &routes_3hop[(rng.next() as usize) % routes_3hop.len()];
                    let (p0, p1, p2) = (
                        &world.pools[p0_id],
                        &world.pools[p1_id],
                        &world.pools[p2_id],
                    );
                    let mut data = [0u8; 21];
                    data[0] = 0x03;
                    data[1] = d0;
                    data[2] = d1;
                    data[3] = d2;
                    data[4] = rel_mode;
                    data[5..13].copy_from_slice(&amt_in.to_le_bytes());
                    data[13..21].copy_from_slice(&min_final.to_le_bytes());

                    tx_seq += 1;
                    let ixs = [
                        ComputeBudgetInstruction::set_compute_unit_limit(cu_limit),
                        ComputeBudgetInstruction::set_loaded_accounts_data_size_limit(256 * 1024),
                        ComputeBudgetInstruction::set_compute_unit_price(2_500 + tx_seq),
                        Instruction {
                            program_id: world.prog_router,
                            accounts: vec![
                                AccountMeta::new_readonly(world.traders[t_idx].pubkey(), true),
                                AccountMeta::new_readonly(world.prog_venues, false),
                                AccountMeta::new_readonly(world.prog_token, false),
                                AccountMeta::new(world.relayers[rel_idx], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m0], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m1], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m2], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m3], false),
                                AccountMeta::new_readonly(world.mints[m0], false),
                                AccountMeta::new_readonly(world.mints[m1], false),
                                AccountMeta::new_readonly(world.mints[m2], false),
                                AccountMeta::new_readonly(world.mints[m3], false),
                                AccountMeta::new(p0.pubkey, false),
                                AccountMeta::new(p0.vault_a, false),
                                AccountMeta::new(p0.vault_b, false),
                                AccountMeta::new_readonly(p0.vault_auth, false),
                                AccountMeta::new(p1.pubkey, false),
                                AccountMeta::new(p1.vault_a, false),
                                AccountMeta::new(p1.vault_b, false),
                                AccountMeta::new_readonly(p1.vault_auth, false),
                                AccountMeta::new(p2.pubkey, false),
                                AccountMeta::new(p2.vault_a, false),
                                AccountMeta::new(p2.vault_b, false),
                                AccountMeta::new_readonly(p2.vault_auth, false),
                            ],
                            data: data.to_vec(),
                        },
                    ];
                    let bh = pick_bh(&mut rng, &recent_hashes);
                    let tx = sign_tx(
                        &world.traders[t_idx],
                        None,
                        &ixs,
                        bh,
                        &alts_for_trader(t_idx),
                        cu_limit,
                    );
                    let _ = admit_tx(tx, &mut block_cost, &mut acct_cost, &mut tx_versions, &mut block_txs);
                }
            }

            // 3. 12 bots with durable nonces that read three pools per batch (120 per block)
            for nb in 0..12usize {
                let bot_idx = nonce_group + batch * 12 + nb;
                let &(p0_id, d0, p1_id, d1, p2_id, d2, _) =
                    &cycles_3pool[(rng.next() as usize) % cycles_3pool.len()];
                let search_steps = 22u8; // about 68k to 95k compute units of search over the three curves
                let min_sz = 100_000u64;
                let max_sz = 5_000_000u64;
                // 7 of 12 ask for a profit that no cycle gives, and stop with `ERR_NO_ARB_EDGE` after the whole search
                let will_abort = ((nb + batch) % 12) < 7;
                let req_edge = if will_abort { u64::MAX / 2 } else { 1 };
                let cu_limit = 114_000u32;
                let rel_idx = pick_relayer(&mut rng, &acct_cost, cu_limit as u64);

                let mut data = [0u8; 30];
                data[0] = 0x01;
                data[1] = 0; // probe + quote/abort mode (read-locks the 3 pools, write-locks nonce + relayer)
                data[2] = d0;
                data[3] = d1;
                data[4] = d2;
                data[5] = search_steps;
                data[6..14].copy_from_slice(&min_sz.to_le_bytes());
                data[14..22].copy_from_slice(&max_sz.to_le_bytes());
                data[22..30].copy_from_slice(&req_edge.to_le_bytes());

                let advance_ix = system_instruction::advance_nonce_account(
                    &world.nonces[bot_idx],
                    &world.traders[bot_idx].pubkey(),
                );
                let arb_ix = Instruction {
                    program_id: world.prog_arb,
                    accounts: vec![
                        AccountMeta::new_readonly(world.traders[bot_idx].pubkey(), true),
                        AccountMeta::new(world.relayers[rel_idx], false),
                        AccountMeta::new_readonly(world.pools[p0_id].pubkey, false),
                        AccountMeta::new_readonly(world.pools[p1_id].pubkey, false),
                        AccountMeta::new_readonly(world.pools[p2_id].pubkey, false),
                    ],
                    data: data.to_vec(),
                };
                tx_seq += 1;
                let ixs = [
                    advance_ix,
                    ComputeBudgetInstruction::set_compute_unit_limit(cu_limit),
                    ComputeBudgetInstruction::set_loaded_accounts_data_size_limit(256 * 1024),
                    ComputeBudgetInstruction::set_compute_unit_price(3_000 + tx_seq),
                    arb_ix,
                ];
                let stored_nonce_hash = bot_nonces[bot_idx];
                let tx = sign_tx(
                    &world.traders[bot_idx],
                    None,
                    &ixs,
                    stored_nonce_hash,
                    &[],
                    cu_limit,
                );
                if admit_tx(tx, &mut block_cost, &mut acct_cost, &mut tx_versions, &mut block_txs) {
                    // The nonce advances to `DurableNonce::from_blockhash(&prev_blockhash)`
                    let bank_last_bh = Hash::new_from_array(prev_blockhash);
                    bot_nonces[bot_idx] = *DurableNonce::from_blockhash(&bank_last_bh).as_hash();
                }
            }

            // 4. Up to 58 more such bots per batch, version 0 with lookup tables; 550 per block are admitted
            for ab in 0..58usize {
                if block_cost + 165_000 > MAX_SAFE_BLOCK_COST {
                    break;
                }
                let t_idx = (trader_base + NUM_NONCE_BOTS + trader_cursor)
                    % (NUM_TRADERS - NUM_NONCE_BOTS)
                    + NUM_NONCE_BOTS;
                trader_cursor += 1;
                let &(p0_id, d0, p1_id, d1, p2_id, d2, [m0, m1, m2]) =
                    &cycles_3pool[(rng.next() as usize) % cycles_3pool.len()];
                let exec_full_cpi = (ab % 6) == 0; // one in six trades the cycle through CPI, the others only read and search
                let will_abort = if exec_full_cpi {
                    (ab % 12) == 0
                } else {
                    (ab % 10) < 6 // more than half of the bots stop with `ERR_NO_ARB_EDGE`
                };
                let search_steps = if exec_full_cpi { 15u8 } else { 23u8 };
                let req_edge = if will_abort { u64::MAX / 2 } else { 1 };
                let min_sz = 120_000u64;
                let max_sz = 3_600_000u64;

                let mut data = [0u8; 30];
                data[0] = 0x01;
                data[1] = u8::from(exec_full_cpi);
                data[2] = d0;
                data[3] = d1;
                data[4] = d2;
                data[5] = search_steps;
                data[6..14].copy_from_slice(&min_sz.to_le_bytes());
                data[14..22].copy_from_slice(&max_sz.to_le_bytes());
                data[22..30].copy_from_slice(&req_edge.to_le_bytes());

                if !exec_full_cpi {
                    let cu_limit = 116_000u32;
                    let rel_idx = pick_relayer(&mut rng, &acct_cost, cu_limit as u64);
                    tx_seq += 1;
                    let ixs = [
                        ComputeBudgetInstruction::set_compute_unit_limit(cu_limit),
                        ComputeBudgetInstruction::set_loaded_accounts_data_size_limit(256 * 1024),
                        ComputeBudgetInstruction::set_compute_unit_price(2_200 + tx_seq),
                        Instruction {
                            program_id: world.prog_arb,
                            accounts: vec![
                                AccountMeta::new_readonly(world.traders[t_idx].pubkey(), true),
                                AccountMeta::new(world.relayers[rel_idx], false),
                                AccountMeta::new_readonly(world.pools[p0_id].pubkey, false),
                                AccountMeta::new_readonly(world.pools[p1_id].pubkey, false),
                                AccountMeta::new_readonly(world.pools[p2_id].pubkey, false),
                            ],
                            data: data.to_vec(),
                        },
                    ];
                    let bh = pick_bh(&mut rng, &recent_hashes);
                    let tx = sign_tx(
                        &world.traders[t_idx],
                        None,
                        &ixs,
                        bh,
                        &alts_for_trader(t_idx),
                        cu_limit,
                    );
                    let _ = admit_tx(tx, &mut block_cost, &mut acct_cost, &mut tx_versions, &mut block_txs);
                } else {
                    let cu_limit = 152_000u32;
                    let rel_idx = pick_relayer(&mut rng, &acct_cost, cu_limit as u64);
                    let (p0, p1, p2) = (
                        &world.pools[p0_id],
                        &world.pools[p1_id],
                        &world.pools[p2_id],
                    );
                    tx_seq += 1;
                    let ixs = [
                        ComputeBudgetInstruction::set_compute_unit_limit(cu_limit),
                        ComputeBudgetInstruction::set_loaded_accounts_data_size_limit(256 * 1024),
                        ComputeBudgetInstruction::set_compute_unit_price(4_000 + tx_seq),
                        Instruction {
                            program_id: world.prog_arb,
                            accounts: vec![
                                AccountMeta::new_readonly(world.traders[t_idx].pubkey(), true),
                                AccountMeta::new_readonly(world.prog_venues, false),
                                AccountMeta::new_readonly(world.prog_token, false),
                                AccountMeta::new(world.relayers[rel_idx], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m0], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m1], false),
                                AccountMeta::new(world.trader_tokens[t_idx][m2], false),
                                AccountMeta::new_readonly(world.mints[m0], false),
                                AccountMeta::new_readonly(world.mints[m1], false),
                                AccountMeta::new_readonly(world.mints[m2], false),
                                AccountMeta::new(p0.pubkey, false),
                                AccountMeta::new(p0.vault_a, false),
                                AccountMeta::new(p0.vault_b, false),
                                AccountMeta::new_readonly(p0.vault_auth, false),
                                AccountMeta::new(p1.pubkey, false),
                                AccountMeta::new(p1.vault_a, false),
                                AccountMeta::new(p1.vault_b, false),
                                AccountMeta::new_readonly(p1.vault_auth, false),
                                AccountMeta::new(p2.pubkey, false),
                                AccountMeta::new(p2.vault_a, false),
                                AccountMeta::new(p2.vault_b, false),
                                AccountMeta::new_readonly(p2.vault_auth, false),
                            ],
                            data: data.to_vec(),
                        },
                    ];
                    let bh = pick_bh(&mut rng, &recent_hashes);
                    let tx = sign_tx(
                        &world.traders[t_idx],
                        None,
                        &ixs,
                        bh,
                        &alts_for_trader(t_idx),
                        cu_limit,
                    );
                    let _ = admit_tx(tx, &mut block_cost, &mut acct_cost, &mut tx_versions, &mut block_txs);
                }
            }
        }

        // Within one entry no two transactions may conflict in their account locks: Agave refuses such a block.
        // So the transactions are packed greedily into conflict-free entries, as a leader packs them, and the
        // entries are grouped into 8 batches.
        let mut entries_raw: Vec<Vec<usize>> = Vec::new();
        let mut entry_wr: Vec<std::collections::HashSet<Pubkey>> = Vec::new();
        let mut entry_ro: Vec<std::collections::HashSet<Pubkey>> = Vec::new();

        // The read and write locks of each transaction, with the addresses of its lookup tables
        let alt_map: HashMap<Pubkey, &[Pubkey]> = world
            .alts
            .iter()
            .map(|a| (a.pubkey, a.addresses.as_slice()))
            .collect();

        for (ti, btx) in block_txs.iter().enumerate() {
            let vtx: VersionedTransaction =
                wincode::deserialize(&btx.wire).expect("deserialize built tx");
            let mut wr_set = Vec::new();
            let mut ro_set = Vec::new();
            let static_keys = vtx.message.static_account_keys();
            let hdr = vtx.message.header();
            let n_sig = hdr.num_required_signatures as usize;
            let n_ro_sig = hdr.num_readonly_signed_accounts as usize;
            let n_ro_unsig = hdr.num_readonly_unsigned_accounts as usize;
            for (ki, k) in static_keys.iter().enumerate() {
                let is_wr = if ki < n_sig {
                    ki < n_sig.saturating_sub(n_ro_sig)
                } else {
                    ki < static_keys.len().saturating_sub(n_ro_unsig)
                };
                if is_wr {
                    wr_set.push(*k);
                } else {
                    ro_set.push(*k);
                }
            }
            if let Some(lookups) = vtx.message.address_table_lookups() {
                for l in lookups {
                    let tbl = alt_map[&l.account_key];
                    for &wi in &l.writable_indexes {
                        wr_set.push(tbl[wi as usize]);
                    }
                    for &ri in &l.readonly_indexes {
                        ro_set.push(tbl[ri as usize]);
                    }
                }
            }

            // Place into the earliest recent open entry (searching last 16 entries) without a lock conflict
            let search_from = entries_raw.len().saturating_sub(16);
            let mut placed = None;
            for ei in search_from..entries_raw.len() {
                if entries_raw[ei].len() >= 32 {
                    continue;
                }
                let conflict = wr_set
                    .iter()
                    .any(|k| entry_wr[ei].contains(k) || entry_ro[ei].contains(k))
                    || ro_set.iter().any(|k| entry_wr[ei].contains(k));
                if !conflict {
                    placed = Some(ei);
                    break;
                }
            }
            let ei = match placed {
                Some(ei) => ei,
                None => {
                    entries_raw.push(Vec::new());
                    entry_wr.push(std::collections::HashSet::new());
                    entry_ro.push(std::collections::HashSet::new());
                    entries_raw.len() - 1
                }
            };
            entries_raw[ei].push(ti);
            entry_wr[ei].extend(wr_set);
            entry_ro[ei].extend(ro_set);
        }

        // Serialize `BlockHeaderV1`, 8 `EntryBatch`es in the order of the entries, `BlockFooterV1`, and the final tick `EntryBatch`
        let header_comp = encode_header_marker(prev_slot, &prev_block_id);
        let footer_comp = encode_footer_marker(&[0u8; 32], nanos);

        let mut ordered_tx_count = 0u32;
        let mut block_sig_count = 0u32;
        let mut chain_hash = prev_blockhash;

        let num_batches = 8usize.min(entries_raw.len().max(1));
        let mut components: Vec<Vec<u8>> = Vec::with_capacity(num_batches + 3);
        components.push(header_comp.clone());

        for bi in 0..num_batches {
            let lo = (entries_raw.len() * bi) / num_batches;
            let hi = (entries_raw.len() * (bi + 1)) / num_batches;
            if lo >= hi {
                continue;
            }
            let mut batch_bytes = Vec::new();
            batch_bytes.extend_from_slice(&((hi - lo) as u64).to_le_bytes());
            for entry_txs in &entries_raw[lo..hi] {
                let mut entry_sigs: Vec<[u8; 64]> = Vec::new();
                for &ti in entry_txs {
                    entry_sigs.extend_from_slice(&block_txs[ti].sigs);
                }
                block_sig_count += entry_sigs.len() as u32;
                ordered_tx_count += entry_txs.len() as u32;
                let sig_root = signature_merkle_root(&entry_sigs);
                chain_hash = sha256(&[&chain_hash, &sig_root]);

                batch_bytes.extend_from_slice(&1u64.to_le_bytes()); // num_hashes = 1
                batch_bytes.extend_from_slice(&chain_hash);
                batch_bytes.extend_from_slice(&(entry_txs.len() as u64).to_le_bytes());
                for &ti in entry_txs {
                    batch_bytes.extend_from_slice(&block_txs[ti].wire);
                }
            }
            components.push(batch_bytes);
        }

        components.push(footer_comp.clone());

        // Final tick batch: 1 entry, `num_hashes = 1`, `0` transactions
        chain_hash = sha256(&[&chain_hash]);
        let mut tick_batch = Vec::with_capacity(56);
        tick_batch.extend_from_slice(&1u64.to_le_bytes()); // 1 entry in batch
        tick_batch.extend_from_slice(&1u64.to_le_bytes()); // num_hashes = 1
        tick_batch.extend_from_slice(&chain_hash);
        tick_batch.extend_from_slice(&0u64.to_le_bytes()); // 0 transactions (tick)
        components.push(tick_batch);

        let block_entries = (entries_raw.len() + 1) as u32;
        let raw_block = join_components(&components);
        let packed_block = zstd_pack_with_size(&raw_block);
        let block_id = det_seed("block_id", slot);

        let mut row = [0u8; ROW_LEN];
        row[0..8].copy_from_slice(&slot.to_le_bytes());
        row[8..16].copy_from_slice(&prev_slot.to_le_bytes());
        row[16..20].copy_from_slice(&2u32.to_le_bytes()); // PACKED
        row[20..24].copy_from_slice(&(components.len() as u32).to_le_bytes());
        row[24..32].copy_from_slice(&blocks_offset.to_le_bytes());
        row[32..40].copy_from_slice(&(packed_block.len() as u64).to_le_bytes());
        row[40..48].copy_from_slice(&total_txs.to_le_bytes());
        row[48..52].copy_from_slice(&ordered_tx_count.to_le_bytes());
        row[52..56].copy_from_slice(&block_entries.to_le_bytes());
        row[60..64].copy_from_slice(&block_sig_count.to_le_bytes());
        row[72..80].copy_from_slice(&height.to_le_bytes());
        row[80..88].copy_from_slice(&time_secs.to_le_bytes());
        row[88..90].copy_from_slice(&sched_rank.to_le_bytes());
        row[90..92].copy_from_slice(&leader_pub_rank.to_le_bytes());
        row[96..128].copy_from_slice(leader_id.as_ref());
        row[128..160].copy_from_slice(leader_vote.as_ref());
        row[160..192].copy_from_slice(&block_id);
        row[192..224].copy_from_slice(&prev_block_id);
        row[256..288].copy_from_slice(&chain_hash);
        row[288..292].copy_from_slice(&((header_comp.len() - 8) as u32).to_le_bytes());
        row[292..296].copy_from_slice(&((footer_comp.len() - 8) as u32).to_le_bytes());
        row[296..304].copy_from_slice(&(raw_block.len() as u64).to_le_bytes());
        slots_idx.extend_from_slice(&row);

        blocks_file.write_all(&packed_block).unwrap();
        blocks_offset += packed_block.len() as u64;
        let pad = ((8 - (blocks_offset % 8)) % 8) as usize;
        if pad > 0 {
            blocks_file.write_all(&[0u8; 8][..pad]).unwrap();
            blocks_offset += pad as u64;
        }

        total_txs += ordered_tx_count as u64;
        total_sigs += block_sig_count as u64;
        total_entries += block_entries as u64;
        total_raw_bytes += raw_block.len() as u64;

        recent_hashes.push(Hash::new_from_array(chain_hash));
        prev_slot = slot;
        prev_block_id = block_id;
        prev_blockhash = chain_hash;
        prev_height = height;
    }

    blocks_file.flush().unwrap();
    fs::write(out_window.join("slots.idx"), &slots_idx).unwrap();
    // Placeholder zeroed `receipts.bin` before stock Agave `--record` pass fills bank hashes & receipts
    fs::write(
        out_window.join("receipts.bin"),
        vec![0u8; (total_txs as usize) * RECEIPT_LEN],
    )
    .unwrap();

    write_window_json(
        out_window,
        num_blocks as u64,
        total_txs,
        0,
        total_sigs,
        0,
        total_entries,
        total_raw_bytes,
        tx_versions,
        parent.accounts_count,
        parent.accounts_absent,
        parent.accounts_bytes,
        parent.programs_count,
        parent.program_data_bytes,
    );
    println!(
        "generated {num_blocks} DeFi Braid blocks: {total_txs} transactions ({total_sigs} signatures, {total_entries} entries, v0={}, legacy={})",
        tx_versions[1], tx_versions[0]
    );
    let _ = NUM_MINTS;
}

#[allow(clippy::too_many_arguments)]
fn write_window_json(
    out_window: &Path,
    num_blocks: u64,
    transactions: u64,
    failed: u64,
    signatures: u64,
    units: u64,
    entries: u64,
    bytes_of_blocks: u64,
    tx_versions: [u64; 3],
    present_accounts: usize,
    absent_accounts: usize,
    account_bytes: u64,
    programs: usize,
    program_data_bytes: u64,
) {
    let slots_bytes = fs::read(out_window.join("slots.idx")).unwrap();
    let mut leaders = std::collections::BTreeSet::new();
    for r in slots_bytes.chunks_exact(ROW_LEN).skip(1) {
        if u32::from_le_bytes(r[16..20].try_into().unwrap()) & 1 == 0 {
            leaders.insert(r[96..128].to_vec());
        }
    }

    let parent_json: Value =
        serde_json::from_slice(&fs::read(out_window.join("parent/parent.json")).unwrap()).unwrap();
    let mut files = serde_json::Map::new();
    fn walk_files(base: &Path, cur: &Path, out: &mut serde_json::Map<String, Value>) {
        let mut entries: Vec<_> = fs::read_dir(cur).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk_files(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
                if rel != "window.json" && rel != "SHA256SUMS" && !rel.ends_with(".part") {
                    out.insert(rel, json!(sha256_file(&p)));
                }
            }
        }
    }
    walk_files(out_window, out_window, &mut files);

    let w = json!({
        "format": 3,
        "parent": parent_json,
        "shred_version": SHRED_VERSION,
        "epoch": EPOCH,
        "slots": num_blocks,
        "produced": num_blocks,
        "skipped": 0,
        "totals": {
            "transactions": transactions,
            "failed": failed,
            "signatures": signatures,
            "units": units,
            "entries": entries,
            "bytes_of_blocks": bytes_of_blocks,
            "leaders": leaders.len(),
            "logs_cut": 0,
            "transaction_versions": tx_versions,
        },
        "accounts": {
            "present": present_accounts,
            "absent": absent_accounts,
            "bytes": account_bytes,
            "programs": programs,
            "program_data_bytes": program_data_bytes,
        },
        "sources": {
            "blocks": "research/defi-braid/generator (seed 0xDEF1_B2A1_D202_6125)",
            "receipts": "stock Agave 4.5.1 serial replay (--record)",
            "accounts": "synthetic Alpenglow MainnetBeta parent Bank at slot 484000000 (epoch 1120)",
            "parent": "solana_runtime::snapshot_bank_utils::bank_to_full_snapshot_archive",
        },
        "files": files,
    });
    fs::write(
        out_window.join("window.json"),
        format!("{}\n", serde_json::to_string_pretty(&w).unwrap()),
    )
    .unwrap();
}

/// Injects stock Agave 4.5.1's recorded bank hashes, leaders, and 72-byte receipts into
/// `blocks.bin` (re-packing each zstd frame), `slots.idx`, `receipts.bin`, `window.json`, and `SHA256SUMS`.
pub fn finalize_window(out_window: &Path, record_path: &Path) {
    let mut rows = fs::read(out_window.join("slots.idx")).expect("slots.idx");
    let old_blocks = fs::read(out_window.join("blocks.bin")).expect("blocks.bin");
    let record = fs::read(record_path).expect("record file");
    let w_old: Value =
        serde_json::from_slice(&fs::read(out_window.join("window.json")).unwrap()).unwrap();

    let count = rows.chunks_exact(ROW_LEN).skip(1).count();
    let (banks, receipts) = record.split_at(96 * count);
    let total_txs = receipts.len() / RECEIPT_LEN;

    let mut new_blocks = File::create(out_window.join("blocks.bin")).unwrap();
    let mut new_offset = 0u64;
    let mut total_failed = 0u64;
    let mut total_units = 0u64;
    let mut min_block_cu = u64::MAX;
    let mut max_block_cu = 0u64;

    for (r, bank) in rows
        .chunks_exact_mut(ROW_LEN)
        .skip(1)
        .zip(banks.chunks_exact(96))
    {
        let (hash, leader) = bank.split_at(32);
        let old_at = u64::from_le_bytes(r[24..32].try_into().unwrap()) as usize;
        let old_len = u64::from_le_bytes(r[32..40].try_into().unwrap()) as usize;
        let raw_len = u64::from_le_bytes(r[296..304].try_into().unwrap()) as usize;

        let raw = zstd::bulk::decompress(&old_blocks[old_at..old_at + old_len], raw_len)
            .expect("decompress block");
        let mut parts = split_components(&raw);
        let footer_idx = parts.len() - 2;
        parts[footer_idx][14..46].copy_from_slice(hash);
        let updated_raw = join_components(&parts);
        assert_eq!(updated_raw.len(), raw_len);
        let packed = zstd_pack_with_size(&updated_raw);

        let first_tx = u64::from_le_bytes(r[40..48].try_into().unwrap()) as usize;
        let n_tx = u32::from_le_bytes(r[48..52].try_into().unwrap()) as usize;
        let block_recs = &receipts[first_tx * RECEIPT_LEN..(first_tx + n_tx) * RECEIPT_LEN];

        let mut failed = 0u32;
        let mut units = 0u64;
        let mut fee_only = 0u32;
        for rec in block_recs.chunks_exact(RECEIPT_LEN) {
            if rec[0] != 0 {
                failed += 1;
            }
            if (u32::from_le_bytes(rec[36..40].try_into().unwrap()) & 6) != 0 {
                fee_only += 1;
            }
            units += u32::from_le_bytes(rec[32..36].try_into().unwrap()) as u64;
        }
        assert_eq!(
            fee_only, 0,
            "unexpected FeesOnly transaction in DeFi Braid block"
        );

        r[24..32].copy_from_slice(&new_offset.to_le_bytes());
        r[32..40].copy_from_slice(&(packed.len() as u64).to_le_bytes());
        r[56..60].copy_from_slice(&failed.to_le_bytes());
        r[64..72].copy_from_slice(&units.to_le_bytes());
        r[96..160].copy_from_slice(leader);
        r[224..256].copy_from_slice(hash);

        new_blocks.write_all(&packed).unwrap();
        new_offset += packed.len() as u64;
        let pad = ((8 - (new_offset % 8)) % 8) as usize;
        if pad > 0 {
            new_blocks.write_all(&[0u8; 8][..pad]).unwrap();
            new_offset += pad as u64;
        }

        total_failed += failed as u64;
        total_units += units;
        min_block_cu = min_block_cu.min(units);
        max_block_cu = max_block_cu.max(units);
    }
    new_blocks.flush().unwrap();
    fs::write(out_window.join("slots.idx"), &rows).unwrap();
    fs::write(out_window.join("receipts.bin"), receipts).unwrap();

    let tv = w_old["totals"]["transaction_versions"].as_array().unwrap();
    let tx_versions = [
        tv[0].as_u64().unwrap(),
        tv[1].as_u64().unwrap(),
        tv[2].as_u64().unwrap(),
    ];
    write_window_json(
        out_window,
        count as u64,
        total_txs as u64,
        total_failed,
        w_old["totals"]["signatures"].as_u64().unwrap(),
        total_units,
        w_old["totals"]["entries"].as_u64().unwrap(),
        w_old["totals"]["bytes_of_blocks"].as_u64().unwrap(),
        tx_versions,
        w_old["accounts"]["present"].as_u64().unwrap() as usize,
        w_old["accounts"]["absent"].as_u64().unwrap() as usize,
        w_old["accounts"]["bytes"].as_u64().unwrap(),
        w_old["accounts"]["programs"].as_u64().unwrap() as usize,
        w_old["accounts"]["program_data_bytes"].as_u64().unwrap(),
    );

    // Write `SHA256SUMS` over every file in the window
    let mut all_paths = Vec::new();
    fn list_all(base: &Path, cur: &Path, out: &mut Vec<String>) {
        let mut entries: Vec<_> = fs::read_dir(cur).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                list_all(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
                if rel != "SHA256SUMS" {
                    out.push(rel);
                }
            }
        }
    }
    list_all(out_window, out_window, &mut all_paths);
    all_paths.sort();
    let mut sums = String::new();
    for rel in &all_paths {
        sums.push_str(&format!("{}  {}\n", sha256_file(&out_window.join(rel)), rel));
    }
    fs::write(out_window.join("SHA256SUMS"), &sums).unwrap();

    println!(
        "finalized {count} blocks: {total_txs} transactions ({total_failed} failed = {:.1}%), total CU = {total_units} (avg {:.2}M CU/block, min {:.2}M, max {:.2}M)",
        100.0 * (total_failed as f64) / (total_txs.max(1) as f64),
        (total_units as f64) / ((count.max(1) as f64) * 1e6),
        (min_block_cu as f64) / 1e6,
        (max_block_cu as f64) / 1e6,
    );
}
