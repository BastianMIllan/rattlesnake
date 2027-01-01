//! The proposal once more, written from its tables and sentences and not from the engine: what has to be in the accounts, which of them have to
//! be there, and what they have to be worth. The tests compare the engine with this.

use {
    solana_account::{AccountSharedData, ReadableAccount, state_traits::StateMutWincode as _},
    solana_bls_signatures::pubkey::{PubkeyAffine, PubkeyCompressed},
    solana_clock::Epoch,
    solana_pubkey::Pubkey,
    solana_rent::Rent,
    solana_runtime::bank::Bank,
    solana_sdk_ids::{stake, sysvar, vote},
    solana_stake_interface::{stake_history::StakeHistory, state::StakeStateV2},
    solana_vote_interface::state::VoteStateVersions,
    std::{collections::HashMap, str::FromStr as _},
};

/// The key is made up for the test.
pub fn feature() -> Pubkey {
    Pubkey::from_str("2cuCgLgm8oGdMYMJquJQrCqPNCvsipCPibgAXWHuFLuR").unwrap()
}
pub fn owner() -> Pubkey {
    Pubkey::from_str("EpochStakes11111111111111111111111111111111").unwrap()
}
/// epoch_stakes(E) = PDA(owner_id, [b"epoch_stakes", E.to_le_bytes()])
pub fn address(epoch: Epoch) -> Pubkey {
    Pubkey::find_program_address(&[b"epoch_stakes", &epoch.to_le_bytes()], &owner()).0
}
/// max(A, E.saturating_sub(7)) <= snapshot_epoch <= E
pub fn is_retained(a: Epoch, e: Epoch, snapshot_epoch: Epoch) -> bool {
    a.max(e.saturating_sub(7)) <= snapshot_epoch && snapshot_epoch <= e
}

pub const HEADER: usize = 32;
pub const ENTRY: usize = 248;
pub const MOST: usize = 2_000;
pub const NO_INDEX: u16 = u16::MAX;

/// The fields of an entry: name, offset, length. The tests damage one after the other.
pub const FIELDS: [(&str, usize, usize); 16] = [
    ("vote_pubkey", 0, 32),
    ("node_pubkey", 32, 32),
    ("delegated_stake", 64, 8),
    ("accumulated_lamports", 72, 8),
    ("inflation_rewards_commission_bps", 80, 2),
    ("block_revenue_commission_bps", 82, 2),
    ("bls_signer_index", 84, 2),
    ("_padding", 86, 10),
    ("bls_pubkey_compressed", 96, 48),
    ("pending_delegator_rewards", 144, 8),
    ("last_reward_epoch", 152, 8),
    ("previous_accumulated_lamports", 160, 8),
    ("inflation_rewards_collector", 168, 32),
    ("block_revenue_collector", 200, 32),
    ("location", 232, 12),
    ("_padding_tail", 244, 4),
];

/// A vote account that was selected, with the stake that it has for it.
#[derive(Clone)]
pub struct Admitted {
    pub vote: Pubkey,
    pub stake: u64,
    pub account: AccountSharedData,
}

/// What the entry says about a vote account, whatever its format is.
pub struct State {
    pub node: Pubkey,
    pub inflation_bps: u16,
    pub revenue_bps: u16,
    pub inflation_collector: Pubkey,
    pub revenue_collector: Pubkey,
    pub pending: u64,
    pub bls: Option<[u8; 48]>,
    pub last: Option<(u64, u64, u64)>,
}
pub fn state(vote: &Pubkey, account: &AccountSharedData) -> Option<State> {
    Some(match account.state().ok()? {
        VoteStateVersions::V4(v) => State {
            node: v.node_pubkey,
            inflation_bps: v.inflation_rewards_commission_bps,
            revenue_bps: v.block_revenue_commission_bps,
            inflation_collector: v.inflation_rewards_collector,
            revenue_collector: v.block_revenue_collector,
            pending: v.pending_delegator_rewards,
            bls: v.bls_pubkey_compressed,
            last: v.epoch_credits.last().copied(),
        },
        // "publish that percentage multiplied by 100 and a block-revenue commission of 10,000", "use vote_pubkey and node_pubkey"
        VoteStateVersions::V3(v) => State {
            node: v.node_pubkey,
            inflation_bps: u16::from(v.commission) * 100,
            revenue_bps: 10_000,
            inflation_collector: *vote,
            revenue_collector: v.node_pubkey,
            pending: 0,
            bls: None,
            last: v.epoch_credits.last().copied(),
        },
        VoteStateVersions::V1_14_11(v) => State {
            node: v.node_pubkey,
            inflation_bps: u16::from(v.commission) * 100,
            revenue_bps: 10_000,
            inflation_collector: *vote,
            revenue_collector: v.node_pubkey,
            pending: 0,
            bls: None,
            last: v.epoch_credits.last().copied(),
        },
        _ => return None,
    })
}

/// BLS Signer Indices, the amendment of SIMD-0326.
pub fn signer_indices(admitted: &[(u64, State)]) -> Vec<u16> {
    let is_key = |key: &[u8; 48]| PubkeyAffine::try_from(&PubkeyCompressed(*key)).is_ok();
    // "Exclude accounts with zero stake or without a valid key"
    let mut left: Vec<(usize, u64, [u8; 48], Pubkey)> = admitted
        .iter()
        .enumerate()
        .filter_map(|(i, (stake, state))| {
            let key = state.bls.filter(is_key)?;
            (*stake > 0).then_some((i, *stake, key, state.node))
        })
        .collect();
    // both counted among those that are left, and all of a group go, not all but one
    let all = left.clone();
    left.retain(|(i, _, key, node)| all.iter().all(|(j, _, k, n)| i == j || (key != k && node != n)));
    left.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    let mut indices = vec![NO_INDEX; admitted.len()];
    for (index, (i, ..)) in left.iter().enumerate() {
        indices[*i] = index as u16;
    }
    indices
}

fn put(data: &mut [u8], at: usize, bytes: &[u8]) {
    data[at..at + bytes.len()].copy_from_slice(bytes);
}
/// The data of epoch_stakes(epoch) for these accounts.
pub fn data(epoch: Epoch, admitted: &[Admitted]) -> Vec<u8> {
    let mut rows = admitted.to_vec();
    rows.sort_by_key(|row| row.vote.to_bytes());
    let states: Vec<(u64, State)> = rows.iter().map(|row| (row.stake, state(&row.vote, &row.account).unwrap())).collect();
    let indices = signer_indices(&states);

    let mut data = vec![0; HEADER + rows.len() * ENTRY];
    put(&mut data, 0, &1u32.to_le_bytes());
    put(&mut data, 4, &(rows.len() as u32).to_le_bytes());
    put(&mut data, 8, &epoch.to_le_bytes());
    put(&mut data, 16, &rows.iter().map(|row| row.stake).sum::<u64>().to_le_bytes());
    for (i, ((row, (stake, state)), index)) in rows.iter().zip(&states).zip(&indices).enumerate() {
        let entry = &mut data[HEADER + i * ENTRY..][..ENTRY];
        let (last_epoch, cumulative, previous) = state.last.unwrap_or((u64::MAX, 0, 0));
        put(entry, 0, row.vote.as_ref());
        put(entry, 32, state.node.as_ref());
        put(entry, 64, &stake.to_le_bytes());
        put(entry, 72, &cumulative.to_le_bytes());
        put(entry, 80, &state.inflation_bps.to_le_bytes());
        put(entry, 82, &state.revenue_bps.to_le_bytes());
        put(entry, 84, &index.to_le_bytes());
        put(entry, 96, &state.bls.unwrap_or([0; 48]));
        put(entry, 144, &state.pending.to_le_bytes());
        put(entry, 152, &last_epoch.to_le_bytes());
        put(entry, 160, &previous.to_le_bytes());
        put(entry, 168, state.inflation_collector.as_ref());
        put(entry, 200, state.revenue_collector.as_ref());
    }
    data
}

/// SIMD-0357 at the start of the epoch of `bank`, whose parent is `parent`: which vote accounts are selected. Computed from the accounts of the
/// parent, because the start of the epoch takes the ticket and pays everybody.
pub fn admitted(parent: &Bank, bank: &Bank, ticket: u64) -> Vec<Admitted> {
    let epoch = bank.epoch();
    let history: StakeHistory = wincode::deserialize(bank.get_account(&sysvar::stake_history::id()).unwrap().data()).unwrap();
    let mut stakes: HashMap<Pubkey, u64> = HashMap::new();
    for (_, account) in parent.get_program_accounts(&stake::id()).unwrap() {
        if let Ok(StakeStateV2::Stake(_, stake, _)) = account.state() {
            let effective = stake.delegation.stake_v2(epoch, &history, bank.new_warmup_cooldown_rate_epoch());
            *stakes.entry(stake.delegation.voter_pubkey).or_default() += effective;
        }
    }
    // If an epoch has no blocks, the stake history has no entry for it. The crate that reads it doesn't expect that, and stake that has ended long
    // ago can count again, except in the engine, which has forgotten it (SIMD-0599). Nothing of that is about this proposal, so here the engine
    // itself says how much stake there is.
    if history.windows(2).any(|pair| pair[0].epoch != pair[1].epoch + 1) {
        stakes = bank.vote_accounts().iter().map(|(vote, (stake, _))| (*vote, *stake)).collect();
    }
    let least = minimum_balance(3_762) + ticket;
    let mut rows: Vec<Admitted> = parent
        .get_program_accounts(&vote::id())
        .unwrap()
        .into_iter()
        .filter_map(|(vote, account)| {
            let state = state(&vote, &account)?;
            let stake = stakes.get(&vote).copied().unwrap_or(0);
            // the engine leaves out those without stake, too: see the report
            let fits = state.bls.is_some() && stake > 0 && account.lamports().saturating_sub(state.pending) >= least;
            fits.then_some(Admitted { vote, stake, account })
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.stake));
    if let Some(first_out) = rows.get(MOST).map(|row| row.stake) {
        // and nobody stays who has as much stake as somebody who has to go
        rows.retain(|row| row.stake > first_out);
    }
    rows
}

pub fn minimum_balance(len: usize) -> u64 {
    Rent::default().minimum_balance(len)
}
