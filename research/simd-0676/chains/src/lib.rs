// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What both test programs need: the validators of a chain, its first block, and what SIMD-0676 asks for in a published account.
use {
    solana_account::{Account, AccountSharedData, ReadableAccount, WritableAccount},
    solana_keypair::Keypair,
    solana_pubkey::Pubkey,
    solana_runtime::{
        bank::Bank,
        genesis_utils::{self, ValidatorVoteKeypairs},
    },
    solana_sha256_hasher::hashv,
    solana_signer::Signer,
    solana_stake_interface::state::StakeStateV2,
    solana_vote_interface::state::{VoteState1_14_11, VoteStateV3, VoteStateV4, VoteStateVersions},
    std::{collections::HashMap, str::FromStr},
};

pub const SOL: u64 = 1_000_000_000;

/// The feature that turns SIMD-0676 on. There was no official one yet, so the three AIs got this made-up address with their task.
pub const KEY: &str = include_str!("../feature-id.txt");

/// The program that owns the published accounts
pub const OWNER: &str = "EpochStakes11111111111111111111111111111111";

pub fn id(s: &str) -> Pubkey {
    Pubkey::from_str(s.trim()).unwrap()
}

/// The same keys in every run: made from a name
pub fn pair(name: &str) -> Keypair {
    Keypair::new_from_array(hashv(&[b"stakes", name.as_bytes()]).to_bytes())
}

pub fn key(name: &str) -> Pubkey {
    pair(name).pubkey()
}

/// The address of a validator's vote account
pub fn vote(name: &str) -> Pubkey {
    key(&format!("vote {name}"))
}

/// Where the stakes of an epoch are published
pub fn pda(epoch: u64) -> Pubkey {
    Pubkey::find_program_address(&[b"epoch_stakes", &epoch.to_le_bytes()], &id(OWNER)).0
}

pub fn short(b: &[u8]) -> String {
    b.iter().take(6).map(|x| format!("{x:02x}")).collect()
}

/// The message of a panic
pub fn text(e: &Box<dyn std::any::Any + Send>) -> Option<String> {
    e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string()))
}

/// A validator of a test chain
#[derive(Clone)]
pub struct Val {
    pub name: String,
    /// whose identity it uses, and whose BLS key: its own ones, unless a chain says otherwise
    pub node: String,
    pub bls: String,
    /// in lamports
    pub stake: u64,
    /// what its vote account says
    pub state: fn(&mut VoteStateV4),
    /// its vote account has too little money for the admission ticket (SIMD-0357)
    pub poor: bool,
    /// of the vote account: 4, 3, or 1 for 1.14.11
    pub format: u8,
    /// the epoch in which its stake was activated, if it wasn't there from the beginning
    pub since: Option<u64>,
}

pub fn val(name: &str, stake: u64) -> Val {
    Val {
        name: name.into(),
        node: name.into(),
        bls: name.into(),
        stake,
        state: |_| (),
        poor: false,
        format: 4,
        since: None,
    }
}

/// How a chain begins
#[derive(Clone)]
pub struct Setup {
    pub vals: Vec<Val>,
    /// slots of an epoch, offset of the leader schedule, and whether the first epochs are shorter
    pub epoch: u64,
    pub offset: u64,
    pub warmup: bool,
    /// SIMD-0676 is active from the first block on
    pub on: bool,
    /// so is Alpenglow (SIMD-0326), which it needs
    pub alpenglow: bool,
    pub free_rent: bool,
    pub fees: bool,
    /// lamports for a byte, if it isn't the usual rent
    pub rate: Option<u64>,
    /// features that are not active, although all others are
    pub without: Vec<Pubkey>,
    /// accounts that are there before the first block
    pub start: Vec<(Pubkey, Account)>,
}

/// The ordinary case: epochs of 32 slots, and everything that SIMD-0676 needs is active
pub fn setup(vals: Vec<Val>) -> Setup {
    Setup {
        vals,
        epoch: 32,
        offset: 32,
        warmup: false,
        on: true,
        alpenglow: true,
        free_rent: false,
        fees: false,
        rate: None,
        without: vec![],
        start: vec![],
    }
}

pub fn money(lamports: u64) -> Account {
    Account::new(lamports, 0, &solana_sdk_ids::system_program::id())
}

pub fn vote_of(a: &impl ReadableAccount, k: &Pubkey) -> Option<VoteStateV4> {
    VoteStateV4::deserialize(a.data(), k).ok()
}

pub fn genesis(s: &Setup) -> solana_genesis_config::GenesisConfig {
    let pairs: Vec<ValidatorVoteKeypairs> = s
        .vals
        .iter()
        .map(|v| {
            let mut p = ValidatorVoteKeypairs::new(
                pair(&format!("node {}", v.node)),
                pair(&format!("vote {}", v.name)),
                pair(&format!("stake {}", v.name)),
            );
            if v.bls != v.name {
                p.bls_keypair = ValidatorVoteKeypairs::new(pair("x"), pair(&format!("vote {}", v.bls)), pair("y")).bls_keypair
            }
            p
        })
        .collect();
    let mut g = genesis_utils::create_genesis_config_with_vote_accounts_and_cluster_type(
        1_000_000 * SOL,
        &pairs,
        s.vals.iter().map(|v| v.stake).collect(),
        solana_cluster_type::ClusterType::Development,
        Default::default(),
    )
    .genesis_config;
    g.creation_time = 1_790_000_000;
    g.ticks_per_slot = 2;
    g.poh_config.hashes_per_tick = None;
    g.epoch_schedule = solana_epoch_schedule::EpochSchedule::custom(s.epoch, s.offset, s.warmup);
    if s.fees {
        g.fee_rate_governor = solana_fee_calculator::FeeRateGovernor::new(5_000, 0)
    }
    if !s.free_rent {
        g.rent = Default::default()
    }
    if let Some(rate) = s.rate {
        g.rent.lamports_per_byte = rate
    }
    if s.alpenglow {
        genesis_utils::activate_all_features(&mut g)
    } else {
        genesis_utils::activate_all_features_tower(&mut g)
    }
    for f in &s.without {
        g.accounts.remove(f);
    }
    if s.on {
        genesis_utils::activate_feature(&mut g, id(KEY))
    } else {
        g.accounts.remove(&id(KEY));
    }
    for v in &s.vals {
        let k = vote(&v.name);
        let a = g.accounts.get_mut(&k).unwrap();
        let mut state = vote_of(a, &k).unwrap();
        (v.state)(&mut state);
        a.data.fill(0);
        match v.format {
            4 => VoteStateV4::serialize(&VoteStateVersions::new_v4(state), &mut a.data).unwrap(),
            f => {
                let (commission, s) = ((state.inflation_rewards_commission_bps / 100) as u8, state);
                let (versions, size) = if f == 3 {
                    (
                        VoteStateVersions::V3(Box::new(VoteStateV3 {
                            node_pubkey: s.node_pubkey,
                            authorized_withdrawer: s.authorized_withdrawer,
                            commission,
                            authorized_voters: s.authorized_voters,
                            epoch_credits: s.epoch_credits,
                            ..Default::default()
                        })),
                        3762,
                    )
                } else {
                    (
                        VoteStateVersions::V1_14_11(Box::new(VoteState1_14_11 {
                            node_pubkey: s.node_pubkey,
                            authorized_withdrawer: s.authorized_withdrawer,
                            commission,
                            authorized_voters: s.authorized_voters,
                            epoch_credits: s.epoch_credits,
                            ..Default::default()
                        })),
                        3731,
                    )
                };
                a.data = bincode::serialize(&versions).unwrap();
                assert!(a.data.len() <= size);
                a.data.resize(size, 0)
            }
        }
        a.lamports = if v.poor { 30_000_000 } else { a.lamports.max(1000 * SOL) };
        if let Some(epoch) = v.since {
            let a = g.accounts.get_mut(&key(&format!("stake {}", v.name))).unwrap();
            let mut state: StakeStateV2 = bincode::deserialize(&a.data).unwrap();
            let StakeStateV2::Stake(_, stake, _) = &mut state else { panic!("no stake") };
            stake.delegation.activation_epoch = epoch;
            let d = bincode::serialize(&state).unwrap();
            a.data[..d.len()].copy_from_slice(&d)
        }
    }
    for (k, a) in [(key("payer"), money(1_000_000 * SOL)), (key("reserve"), money(1_000_000 * SOL))].iter().chain(&s.start) {
        g.accounts.insert(*k, a.clone());
    }
    g
}

/// What the text asks for in the account of `epoch`, byte for byte, worked out here from the stakes that the engine will use for consensus in the epoch after it.
/// Both programs print whether the engine has published exactly this.
pub fn want(bank: &Bank, epoch: u64) -> Option<Vec<u8>> {
    let set = bank.epoch_stakes(epoch + 1)?;
    let mut all: Vec<(Pubkey, u64, VoteStateV4)> = set
        .stakes()
        .vote_accounts()
        .as_ref()
        .iter()
        .map(|(k, (stake, a))| (*k, *stake, vote_of(a.account(), k).unwrap()))
        .collect();
    all.sort_by_key(|x| x.0);
    let good = |s: &VoteStateV4| {
        s.bls_pubkey_compressed
            .filter(|k| solana_bls_signatures::pubkey::PubkeyAffine::try_from(solana_bls_signatures::PubkeyCompressed(*k)).is_ok())
    };
    let (mut keys, mut nodes) = (HashMap::new(), HashMap::new());
    for (_, stake, s) in &all {
        if let (true, Some(k)) = (*stake > 0, good(s)) {
            *keys.entry(k).or_insert(0) += 1;
            *nodes.entry(s.node_pubkey).or_insert(0) += 1
        }
    }
    // the signer index of Alpenglow: nobody who shares a BLS key or an identity with another one, the biggest stake first, equal stakes by BLS key
    let mut signers: Vec<(u64, [u8; 48], Pubkey)> = all
        .iter()
        .filter_map(|(k, stake, s)| {
            let b = good(s)?;
            (*stake > 0 && keys[&b] == 1 && nodes[&s.node_pubkey] == 1).then_some((*stake, b, *k))
        })
        .collect();
    signers.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let index: HashMap<Pubkey, u16> = signers.iter().enumerate().map(|(i, x)| (x.2, i as u16)).collect();
    let mut d = Vec::new();
    // the header, 32 bytes
    d.extend(1u32.to_le_bytes());
    d.extend((all.len() as u32).to_le_bytes());
    d.extend(epoch.to_le_bytes());
    d.extend(all.iter().map(|x| x.1).sum::<u64>().to_le_bytes());
    d.extend([0; 8]);
    // an entry for each vote account, 248 bytes
    for (k, stake, s) in &all {
        let (e, now, before) = s.epoch_credits.last().copied().unwrap_or((u64::MAX, 0, 0));
        d.extend(k.as_ref());
        d.extend(s.node_pubkey.as_ref());
        d.extend(stake.to_le_bytes());
        d.extend(now.to_le_bytes());
        d.extend(s.inflation_rewards_commission_bps.to_le_bytes());
        d.extend(s.block_revenue_commission_bps.to_le_bytes());
        d.extend(index.get(k).copied().unwrap_or(u16::MAX).to_le_bytes());
        d.extend([0; 10]);
        d.extend(s.bls_pubkey_compressed.unwrap_or([0; 48]));
        d.extend(s.pending_delegator_rewards.to_le_bytes());
        d.extend(e.to_le_bytes());
        d.extend(before.to_le_bytes());
        d.extend(s.inflation_rewards_collector.as_ref());
        d.extend(s.block_revenue_collector.as_ref());
        d.extend([0; 16]);
    }
    Some(d)
}

/// One entry of a published account in words
pub fn entry(x: &[u8], names: &HashMap<Pubkey, String>) -> String {
    let n = |r: std::ops::Range<usize>| x[r].iter().rev().fold(0u64, |a, b| a << 8 | *b as u64);
    let k = Pubkey::try_from(&x[..32]).unwrap();
    format!(
        "{:16} node {} stake {} lamports {} bps {} {} index {} bls {} pending {} last {} {} to {} {} tail {}",
        names.get(&k).cloned().unwrap_or_default(),
        short(&x[32..64]),
        n(64..72),
        n(72..80),
        n(80..82),
        n(82..84),
        n(84..86),
        short(&x[96..144]),
        n(144..152),
        n(152..160),
        n(160..168),
        short(&x[168..200]),
        short(&x[200..232]),
        short(&x[232..248])
    )
}

/// Changes an account in the middle of a block. What it costs comes from a reserve, so that the sum of all money stays right.
pub fn store(bank: &Bank, k: &Pubkey, a: &AccountSharedData) {
    let mut r = bank.get_account(&key("reserve")).unwrap();
    let before = bank.get_account(k).map_or(0, |a| a.lamports());
    r.set_lamports(r.lamports() + before - a.lamports());
    bank.store_account(&key("reserve"), &r);
    bank.store_account(k, a);
}
