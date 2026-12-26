// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The state of DeFi Braid before the first block: the four programs, 8 mints of braid-token,
//! 24 pools (CPMM, CLMM, DLMM) with 48 vaults and 24 PDA authorities, 16 relayer accounts,
//! 16 address lookup tables, 512 durable nonces, and 1,536 traders and bots. Every key comes
//! from `det_seed`, a SHA-256 of a label and a number.

use {
    sha2::{Digest, Sha256},
    solana_account::{AccountSharedData, WritableAccount},
    solana_hash::Hash,
    solana_keypair::Keypair,
    solana_nonce::{
        state::{Data as NonceData, DurableNonce, State as NonceState},
        versions::Versions as NonceVersions,
    },
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::genesis_utils::ValidatorVoteKeypairs,
    solana_sdk_ids::{address_lookup_table, bpf_loader_upgradeable, system_program},
    solana_signer::Signer,
    std::{collections::BTreeMap, fs, path::Path},
};

pub const PARENT_SLOT: u64 = 484_000_000;
pub const EPOCH: u64 = PARENT_SLOT / 432_000; // 1120
pub const SHRED_VERSION: u16 = 50093;

pub const NUM_VALIDATORS: usize = 8;
pub const NUM_MINTS: usize = 8;
pub const NUM_POOLS: usize = 24;
pub const NUM_RELAYERS: usize = 16;
pub const NUM_ALTS: usize = 16;
pub const NUM_NONCE_BOTS: usize = 512;
pub const NUM_TRADERS: usize = 1536;

pub const POOL_MAGIC: u64 = 0x4252_4149_4450_4F4C;
pub const RELAYER_MAGIC: u64 = 0x4252_4149_4452_454C;
pub const POOL_LEN: usize = 1536;
pub const TOKEN_LEN: usize = 168;
pub const MINT_LEN: usize = 88;
pub const RELAYER_LEN: usize = 64;
const ONE_X64: u128 = 1u128 << 64;

/// Reason bitmask in `accounts.idx` (byte 94, `u16`).
pub const WHY_TX: u16 = 1;
pub const WHY_ALT: u16 = 2;
pub const WHY_PROGRAM_DATA: u16 = 4;
pub const WHY_FIXED: u16 = 8;
pub const WHY_FEATURE: u16 = 16;
pub const WHY_VOTE: u16 = 32;
pub const WHY_LEADER: u16 = 64;

#[derive(Clone, Copy)]
pub struct Rng64(pub u64);

impl Rng64 {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + (self.next() % (hi - lo))
    }
}

pub fn det_seed(domain: &str, idx: u64) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"defi-braid-v1:");
    h.update(domain.as_bytes());
    h.update(b":");
    h.update(idx.to_le_bytes());
    h.finalize().into()
}

pub fn det_keypair(domain: &str, idx: u64) -> Keypair {
    Keypair::new_from_array(det_seed(domain, idx))
}

pub fn det_pubkey(domain: &str, idx: u64) -> Pubkey {
    Pubkey::new_from_array(det_seed(domain, idx))
}

#[derive(Clone)]
pub struct PoolSpec {
    pub id: usize,
    pub kind: u8, // 0 = CPMM, 1 = CLMM, 2 = DLMM
    pub token_a: usize,
    pub token_b: usize,
    pub fee_bps: u16,
    pub proto_bps: u16,
    pub pubkey: Pubkey,
    pub vault_a: Pubkey,
    pub vault_b: Pubkey,
    pub vault_auth: Pubkey,
    pub bump: u8,
}

#[derive(Clone)]
pub struct AltSpec {
    pub pubkey: Pubkey,
    pub addresses: Vec<Pubkey>,
}

pub struct BraidWorld {
    pub validators: Vec<ValidatorVoteKeypairs>,
    pub validator_stakes: Vec<u64>,

    pub prog_token: Pubkey,
    pub prog_venues: Pubkey,
    pub prog_router: Pubkey,
    pub prog_arb: Pubkey,

    pub mints: [Pubkey; NUM_MINTS],
    pub mint_decimals: [u8; NUM_MINTS],
    pub mint_fee_bps: [u16; NUM_MINTS],

    pub pools: Vec<PoolSpec>,
    pub relayers: [Pubkey; NUM_RELAYERS],
    pub relayer_signers: Vec<Keypair>,
    pub alts: Vec<AltSpec>,

    pub traders: Vec<Keypair>,
    /// `trader_tokens[trader_idx][mint_idx]`
    pub trader_tokens: Vec<[Pubkey; NUM_MINTS]>,
    /// Durable nonce pubkeys for `traders[0..NUM_NONCE_BOTS]`
    pub nonces: Vec<Pubkey>,
}

impl BraidWorld {
    pub fn new() -> Self {
        let mut validators = Vec::with_capacity(NUM_VALIDATORS);
        let mut validator_stakes = Vec::with_capacity(NUM_VALIDATORS);
        for i in 0..NUM_VALIDATORS {
            let node = det_keypair("val_node", i as u64);
            let vote = det_keypair("val_vote", i as u64);
            let stake = det_keypair("val_stake", i as u64);
            validators.push(ValidatorVoteKeypairs::new(node, vote, stake));
            // Distinct stakes (1.6M SOL down to 0.9M SOL) for deterministic rank ordering
            validator_stakes.push((1_600_000 - (i as u64) * 100_000) * 1_000_000_000);
        }

        let prog_token = det_pubkey("prog_token", 0);
        let prog_venues = det_pubkey("prog_venues", 0);
        let prog_router = det_pubkey("prog_router", 0);
        let prog_arb = det_pubkey("prog_arb", 0);

        // 8 tokens, named after what they stand for: SOL, USDC, USDT, WBTC, JLP, MEME1 (hot #1), MEME2 (hot #2), BONK
        let mint_decimals: [u8; NUM_MINTS] = [9, 6, 6, 8, 6, 6, 6, 5];
        let mint_fee_bps: [u16; NUM_MINTS] = [0, 0, 2, 5, 10, 25, 30, 15];
        let mints: [Pubkey; NUM_MINTS] = core::array::from_fn(|i| det_pubkey("mint", i as u64));

        // 24 overlapping pools across 3 venue paradigms (CPMM 0..8, CLMM 8..16, DLMM 16..24):
        // Pool 0 (SOL/MEME1, CPMM) and pool 8 (SOL/MEME2, CLMM) are the two hot pools
        let pairs: [(usize, usize, u16); NUM_POOLS] = [
            // CPMM (0..8)
            (0, 5, 30), // 0: SOL/MEME1 [HOT #1]
            (0, 1, 10), // 1: SOL/USDC
            (1, 2, 4),  // 2: USDC/USDT
            (0, 3, 15), // 3: SOL/WBTC
            (3, 1, 15), // 4: WBTC/USDC
            (0, 4, 20), // 5: SOL/JLP
            (4, 1, 20), // 6: JLP/USDC
            (5, 1, 30), // 7: MEME1/USDC
            // CLMM (8..16)
            (0, 6, 30), // 8: SOL/MEME2 [HOT #2]
            (0, 1, 8),  // 9: SOL/USDC
            (1, 4, 15), // 10: USDC/JLP
            (2, 3, 15), // 11: USDT/WBTC
            (6, 1, 30), // 12: MEME2/USDC
            (0, 7, 25), // 13: SOL/BONK
            (7, 1, 25), // 14: BONK/USDC
            (5, 6, 35), // 15: MEME1/MEME2
            // DLMM (16..24)
            (0, 5, 25), // 16: SOL/MEME1
            (0, 6, 25), // 17: SOL/MEME2
            (0, 1, 10), // 18: SOL/USDC
            (1, 2, 3),  // 19: USDC/USDT
            (4, 3, 20), // 20: JLP/WBTC
            (7, 0, 25), // 21: BONK/SOL
            (5, 7, 35), // 22: MEME1/BONK
            (6, 2, 30), // 23: MEME2/USDT
        ];

        let mut pools = Vec::with_capacity(NUM_POOLS);
        for (id, &(ta, tb, fee_bps)) in pairs.iter().enumerate() {
            let kind = (id / 8) as u8;
            let pubkey = det_pubkey("pool", id as u64);
            let vault_a = det_pubkey("vault_a", id as u64);
            let vault_b = det_pubkey("vault_b", id as u64);
            let id_le = (id as u16).to_le_bytes();
            let (vault_auth, bump) =
                Pubkey::find_program_address(&[b"vault_auth", &id_le], &prog_venues);
            pools.push(PoolSpec {
                id,
                kind,
                token_a: ta,
                token_b: tb,
                fee_bps,
                proto_bps: 2000, // 20% of LP fee goes to protocol
                pubkey,
                vault_a,
                vault_b,
                vault_auth,
                bump,
            });
        }

        let relayer_signers: Vec<Keypair> =
            (0..NUM_RELAYERS).map(|i| det_keypair("relayer", i as u64)).collect();
        let relayers: [Pubkey; NUM_RELAYERS] =
            core::array::from_fn(|i| relayer_signers[i].pubkey());

        let mut traders = Vec::with_capacity(NUM_TRADERS);
        let mut trader_tokens = Vec::with_capacity(NUM_TRADERS);
        for t in 0..NUM_TRADERS {
            traders.push(det_keypair("trader", t as u64));
            let toks: [Pubkey; NUM_MINTS] = core::array::from_fn(|m| {
                det_pubkey("trader_tok", (t as u64) * 16 + (m as u64))
            });
            trader_tokens.push(toks);
        }

        let nonces: Vec<Pubkey> = (0..NUM_NONCE_BOTS)
            .map(|i| det_pubkey("nonce", i as u64))
            .collect();

        // Build 16 Address Lookup Tables (max 256 addresses each):
        //   ALT 0: all 4 programs, 8 mints, 16 relayers, and pools 0..12 (+ vaults + vault_auths) = 28 + 48 = 76 addrs
        //   ALT 1: all 4 programs, 8 mints, 16 relayers, and pools 12..24 (+ vaults + vault_auths) = 28 + 48 = 76 addrs
        //   ALTs 2..16 (14 tables): pack trader token accounts in groups of 30 traders * 8 mints = 240 addresses per table
        //   (traders 0..420 are reached through a lookup table)
        let mut alts = Vec::with_capacity(NUM_ALTS);
        for half in 0..2usize {
            let mut addrs = Vec::with_capacity(128);
            addrs.extend([prog_token, prog_venues, prog_router, prog_arb]);
            addrs.extend(mints);
            addrs.extend(relayers);
            for p in &pools[half * 12..(half + 1) * 12] {
                addrs.extend([p.pubkey, p.vault_a, p.vault_b, p.vault_auth]);
            }
            alts.push(AltSpec {
                pubkey: det_pubkey("alt", half as u64),
                addresses: addrs,
            });
        }
        for ti in 2..NUM_ALTS {
            let base_trader = (ti - 2) * 30;
            let mut addrs = Vec::with_capacity(248);
            for t in base_trader..(base_trader + 30).min(NUM_TRADERS) {
                addrs.extend(trader_tokens[t]);
            }
            alts.push(AltSpec {
                pubkey: det_pubkey("alt", ti as u64),
                addresses: addrs,
            });
        }

        Self {
            validators,
            validator_stakes,
            prog_token,
            prog_venues,
            prog_router,
            prog_arb,
            mints,
            mint_decimals,
            mint_fee_bps,
            pools,
            relayers,
            relayer_signers,
            alts,
            traders,
            trader_tokens,
            nonces,
        }
    }

    /// Serializes all DeFi Braid accounts (`(Pubkey, AccountSharedData, why_mask)`).
    pub fn build_accounts(
        &self,
        programs_dir: &Path,
        deploy_slot: u64,
        init_nonce_blockhash: Hash,
    ) -> Vec<(Pubkey, AccountSharedData, u16)> {
        let rent = Rent::default();
        let mut map: BTreeMap<Pubkey, (AccountSharedData, u16)> = BTreeMap::new();
        let mut put = |k: Pubkey, acc: AccountSharedData, why: u16| {
            map.entry(k)
                .and_modify(|e| e.1 |= why)
                .or_insert((acc, why));
        };

        // 1. Four upgradeable sBPF programs (`Program` + `ProgramData`)
        for (prog_id, file, tag) in [
            (self.prog_token, "braid_token.so", 0u64),
            (self.prog_venues, "braid_venues.so", 1u64),
            (self.prog_router, "braid_router.so", 2u64),
            (self.prog_arb, "braid_arb.so", 3u64),
        ] {
            let elf = fs::read(programs_dir.join(file))
                .unwrap_or_else(|e| panic!("missing {}: {e}", programs_dir.join(file).display()));
            let pdata_id = det_pubkey("prog_data", tag);

            // `UpgradeableLoaderState::Program { programdata_address }`: bincode u32 = 2 + 32B pubkey (36 bytes)
            let mut p_bytes = Vec::with_capacity(36);
            p_bytes.extend_from_slice(&2u32.to_le_bytes());
            p_bytes.extend_from_slice(pdata_id.as_ref());
            let mut p_acc = AccountSharedData::new(
                rent.minimum_balance(p_bytes.len()).max(1_000_000),
                p_bytes.len(),
                &bpf_loader_upgradeable::id(),
            );
            p_acc.set_data_from_slice(&p_bytes);
            p_acc.set_executable(true);
            put(prog_id, p_acc, WHY_TX);

            // `UpgradeableLoaderState::ProgramData { slot, upgrade_authority_address: None }` (45 bytes) + ELF
            let mut pd_bytes = Vec::with_capacity(45 + elf.len());
            pd_bytes.extend_from_slice(&3u32.to_le_bytes());
            pd_bytes.extend_from_slice(&deploy_slot.to_le_bytes());
            pd_bytes.push(0u8); // Option::None (1 byte in bincode; the header is padded to 45 bytes)
            pd_bytes.resize(45, 0u8);
            pd_bytes.extend_from_slice(&elf);
            let mut pd_acc = AccountSharedData::new(
                rent.minimum_balance(pd_bytes.len()).max(10_000_000),
                pd_bytes.len(),
                &bpf_loader_upgradeable::id(),
            );
            pd_acc.set_data_from_slice(&pd_bytes);
            put(pdata_id, pd_acc, WHY_PROGRAM_DATA);
        }

        // 2. Eight mints of braid-token (`88` bytes)
        for m in 0..NUM_MINTS {
            let mut d = [0u8; MINT_LEN];
            d[0..4].copy_from_slice(&1u32.to_le_bytes());
            d[4..36].copy_from_slice(self.prog_venues.as_ref());
            d[36..44].copy_from_slice(&9_000_000_000_000_000_000u64.to_le_bytes());
            d[44] = self.mint_decimals[m];
            d[45] = 1; // is_initialized
            d[48..50].copy_from_slice(&self.mint_fee_bps[m].to_le_bytes());
            d[56..64].copy_from_slice(&50_000_000u64.to_le_bytes()); // max_fee
            let mut acc = AccountSharedData::new(
                rent.minimum_balance(MINT_LEN).max(10_000_000),
                MINT_LEN,
                &self.prog_token,
            );
            acc.set_data_from_slice(&d);
            put(self.mints[m], acc, WHY_TX);
        }

        // A token account of braid-token (`168` bytes)
        let make_tok = |mint: Pubkey, owner: Pubkey, amount: u64| -> AccountSharedData {
            let mut d = [0u8; TOKEN_LEN];
            d[0..32].copy_from_slice(mint.as_ref());
            d[32..64].copy_from_slice(owner.as_ref());
            d[64..72].copy_from_slice(&amount.to_le_bytes());
            d[108] = 1; // Initialized
            let mut acc = AccountSharedData::new(
                rent.minimum_balance(TOKEN_LEN).max(2_500_000),
                TOKEN_LEN,
                &self.prog_token,
            );
            acc.set_data_from_slice(&d);
            acc
        };

        // 3. Twenty-four overlapping pools + 48 vaults + 24 PDA authorities
        for p in &self.pools {
            let res_a: u64 = 400_000_000_000_000;
            // Prices differ by about 1.4% between the venues, so that some cycles pay
            let skew_ppm: u128 = match p.kind {
                0 => 1_000_000,
                1 => 1_014_000,
                _ => 988_000,
            };
            let res_b: u64 = ((400_000_000_000_000u128 * skew_ppm) / 1_000_000) as u64;

            let mut d = [0u8; POOL_LEN];
            d[0..8].copy_from_slice(&POOL_MAGIC.to_le_bytes());
            d[8] = p.kind;
            d[9] = p.bump;
            d[10..12].copy_from_slice(&p.fee_bps.to_le_bytes());
            d[12..14].copy_from_slice(&p.proto_bps.to_le_bytes());
            d[14..16].copy_from_slice(&(p.id as u16).to_le_bytes());
            d[16] = self.mint_decimals[p.token_a];
            d[17] = self.mint_decimals[p.token_b];
            d[32..64].copy_from_slice(self.mints[p.token_a].as_ref());
            d[64..96].copy_from_slice(self.mints[p.token_b].as_ref());
            d[96..128].copy_from_slice(p.vault_a.as_ref());
            d[128..160].copy_from_slice(p.vault_b.as_ref());
            d[160..168].copy_from_slice(&res_a.to_le_bytes());
            d[168..176].copy_from_slice(&res_b.to_le_bytes());

            let price_x64 = ((res_b as u128) << 64) / (res_a as u128);
            let sqrt_p = isqrt(price_x64) << 32;
            let liq: u128 = 80_000_000_000_000;
            d[176..192].copy_from_slice(&sqrt_p.to_le_bytes());
            d[192..208].copy_from_slice(&liq.to_le_bytes());
            let active_idx: i32 = if p.kind == 2 { 20 } else { 16 };
            d[208..212].copy_from_slice(&active_idx.to_le_bytes());
            d[212..216].copy_from_slice(&128u32.to_le_bytes()); // volatility_accum
            d[232..240].copy_from_slice(&deploy_slot.to_le_bytes());

            match p.kind {
                0 => {
                    // Initialize 16 TWAP observations
                    for k in 0..16usize {
                        let off = 256 + k * 40;
                        let sl = deploy_slot.saturating_sub((16 - k) as u64);
                        d[off..off + 8].copy_from_slice(&sl.to_le_bytes());
                        d[off + 8..off + 24].copy_from_slice(&price_x64.to_le_bytes());
                        d[off + 24..off + 32].copy_from_slice(&1_000_000u64.to_le_bytes());
                        d[off + 32..off + 40].copy_from_slice(&1_000_000u64.to_le_bytes());
                    }
                }
                1 => {
                    // Initialize 32 concentrated-liquidity ticks around tick 16
                    for t in 0..32usize {
                        let off = 256 + t * 40;
                        let diff = (t as i64) - 16;
                        // ~0.4% sqrt_price step per tick
                        let t_sqrt = if diff >= 0 {
                            sqrt_p + (sqrt_p * (diff as u128) * 4) / 1000
                        } else {
                            sqrt_p - (sqrt_p * ((-diff) as u128) * 4) / 1000
                        };
                        let liq_gross: u64 = 5_000_000_000_000;
                        let liq_net: i64 = if t < 16 { 1_500_000_000_000 } else { -1_500_000_000_000 };
                        d[off..off + 8].copy_from_slice(&liq_gross.to_le_bytes());
                        d[off + 8..off + 16].copy_from_slice(&liq_net.to_le_bytes());
                        d[off + 16..off + 32].copy_from_slice(&t_sqrt.to_le_bytes());
                    }
                }
                _ => {
                    // Initialize 40 DLMM discrete liquidity bins around active bin 20
                    let per_bin_a = res_a / 22;
                    let per_bin_b = res_b / 22;
                    for b in 0..40usize {
                        let off = 256 + b * 32;
                        let diff = (b as i64) - 20;
                        let bp = if diff >= 0 {
                            price_x64 + (price_x64 * (diff as u128) * 25) / 10_000
                        } else {
                            price_x64 - (price_x64 * ((-diff) as u128) * 25) / 10_000
                        };
                        let ba = if b >= 20 { per_bin_a } else { per_bin_a / 8 };
                        let bb = if b <= 20 { per_bin_b } else { per_bin_b / 8 };
                        d[off..off + 8].copy_from_slice(&ba.to_le_bytes());
                        d[off + 8..off + 16].copy_from_slice(&bb.to_le_bytes());
                        d[off + 16..off + 32].copy_from_slice(&bp.to_le_bytes());
                    }
                }
            }

            let mut p_acc = AccountSharedData::new(
                rent.minimum_balance(POOL_LEN).max(20_000_000),
                POOL_LEN,
                &self.prog_venues,
            );
            p_acc.set_data_from_slice(&d);
            put(p.pubkey, p_acc, WHY_TX);

            put(
                p.vault_a,
                make_tok(self.mints[p.token_a], p.vault_auth, res_a),
                WHY_TX,
            );
            put(
                p.vault_b,
                make_tok(self.mints[p.token_b], p.vault_auth, res_b),
                WHY_TX,
            );
            put(
                p.vault_auth,
                AccountSharedData::new(2_000_000, 0, &system_program::id()),
                WHY_TX,
            );
        }

        // 4. Sixteen shared relayer / fee-collector write-lock accounts (`64` bytes)
        for &rel in &self.relayers {
            let mut d = [0u8; RELAYER_LEN];
            d[0..8].copy_from_slice(&RELAYER_MAGIC.to_le_bytes());
            let mut acc = AccountSharedData::new(
                rent.minimum_balance(RELAYER_LEN).max(50_000_000_000),
                RELAYER_LEN,
                &self.prog_venues,
            );
            acc.set_data_from_slice(&d);
            put(rel, acc, WHY_TX);
        }

        // 5. Sixteen Address Lookup Tables (`56 + 32 * N` bytes)
        for alt in &self.alts {
            let len = 56 + 32 * alt.addresses.len();
            let mut d = vec![0u8; len];
            d[0..4].copy_from_slice(&1u32.to_le_bytes()); // LookupTable discriminant
            d[4..12].copy_from_slice(&u64::MAX.to_le_bytes()); // deactivation_slot = u64::MAX (active)
            d[12..20].copy_from_slice(&deploy_slot.to_le_bytes()); // last_extended_slot < PARENT_SLOT
            d[20] = 0; // last_extended_slot_start_index
            d[21] = 1; // Option::Some(authority)
            d[22..54].copy_from_slice(self.relayers[0].as_ref());
            for (i, addr) in alt.addresses.iter().enumerate() {
                d[56 + i * 32..56 + (i + 1) * 32].copy_from_slice(addr.as_ref());
            }
            let mut acc = AccountSharedData::new(
                rent.minimum_balance(len).max(10_000_000),
                len,
                &address_lookup_table::id(),
            );
            acc.set_data_from_slice(&d);
            put(alt.pubkey, acc, WHY_TX | WHY_ALT);
        }

        // 6. 512 Durable Nonce accounts (`80` bytes, owned by System Program)
        let init_durable = DurableNonce::from_blockhash(&init_nonce_blockhash);
        for i in 0..NUM_NONCE_BOTS {
            let auth = self.traders[i].pubkey();
            let state = NonceVersions::new(NonceState::Initialized(NonceData::new(
                auth,
                init_durable,
                5000,
            )));
            let bytes = bincode::serialize(&state).expect("nonce serialize");
            assert_eq!(bytes.len(), 80);
            let mut acc = AccountSharedData::new(
                rent.minimum_balance(80).max(5_000_000),
                80,
                &system_program::id(),
            );
            acc.set_data_from_slice(&bytes);
            put(self.nonces[i], acc, WHY_TX);
        }

        // 7. 1,536 Trader & Arb-Bot wallets + 12,288 User Token Accounts
        for t in 0..NUM_TRADERS {
            let pk = self.traders[t].pubkey();
            // 500 SOL each, more than the fees of 64 blocks
            put(
                pk,
                AccountSharedData::new(500_000_000_000, 0, &system_program::id()),
                WHY_TX,
            );
            for m in 0..NUM_MINTS {
                put(
                    self.trader_tokens[t][m],
                    make_tok(self.mints[m], pk, 50_000_000_000_000),
                    WHY_TX,
                );
            }
        }
        let _ = ONE_X64;

        map.into_iter().map(|(k, (a, w))| (k, a, w)).collect()
    }
}

fn isqrt(x: u128) -> u128 {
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
