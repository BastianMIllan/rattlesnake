//! What SIMD-0676 wants to see on the chain, written from the text and without the code of the engine: every number and every offset is
//! written out here again. The accounts of the block before the boundary go in, the bytes of `epoch_stakes(E)` come out.

use {
    solana_account::{AccountSharedData, ReadableAccount},
    solana_bls_signatures::pubkey::{PubkeyAffine, PubkeyCompressed},
    solana_clock::Epoch,
    solana_pubkey::Pubkey,
    solana_stake_interface::{stake_history::StakeHistory, state::StakeStateV2},
    solana_vote_interface::state::{VoteStateV4, VoteStateVersions},
    std::collections::{BTreeMap, HashMap},
};

pub const ENTRY: usize = 248;
pub const HEADER: usize = 32;
/// how many vote accounts SIMD-0357 admits
pub const LIMIT: usize = 2_000;

pub fn owner() -> Pubkey {
    "EpochStakes11111111111111111111111111111111".parse().unwrap()
}
/// `epoch_stakes(E) = PDA(owner_id, [b"epoch_stakes", E.to_le_bytes()])`
pub fn address(epoch: Epoch) -> Pubkey {
    let e = epoch;
    let bytes = [e as u8, (e >> 8) as u8, (e >> 16) as u8, (e >> 24) as u8, (e >> 32) as u8, (e >> 40) as u8, (e >> 48) as u8, (e >> 56) as u8];
    Pubkey::find_program_address(&[b"epoch_stakes", &bytes], &owner()).0
}
/// The rent-exempt minimum with the rate that `Rent::default()` and mainnet have, or the one given
pub fn rent(per_byte: u64, len: usize) -> u64 {
    (128 + len as u64) * per_byte
}

/// A vote account as SIMD-0676 wants it in an entry
#[derive(Clone, Debug)]
pub struct Entry {
    pub vote: Pubkey,
    pub node: Pubkey,
    pub stake: u64,
    /// (epoch, cumulative, previous) of the last recorded reward
    pub last: Option<(u64, u64, u64)>,
    pub bps: [u16; 2],
    pub bls: Option<[u8; 48]>,
    pub pending: u64,
    pub collectors: [Pubkey; 2],
}

/// The state of a vote account in any format, or None if it is not a vote account
fn vote_state(data: &[u8]) -> Option<VoteStateVersions> {
    bincode::deserialize(data).ok().filter(|state: &VoteStateVersions| !state.is_uninitialized())
}
fn entry(vote: Pubkey, stake: u64, account: &AccountSharedData) -> Option<Entry> {
    Some(match vote_state(account.data())? {
        VoteStateVersions::V4(v) => Entry {
            vote,
            node: v.node_pubkey,
            stake,
            last: v.epoch_credits.last().copied(),
            bps: [v.inflation_rewards_commission_bps, v.block_revenue_commission_bps],
            bls: v.bls_pubkey_compressed,
            pending: v.pending_delegator_rewards,
            collectors: [v.inflation_rewards_collector, v.block_revenue_collector],
        },
        // no BLS key, so SIMD-0357 never admits them
        _ => return None,
    })
}

/// The vote accounts that SIMD-0357 admits at the boundary into `epoch`, from the accounts as the last block of the epoch before left them.
/// `ticket` is what each of them has to pay, and has to have on top of `least`, the rent-exempt minimum of a vote account.
pub fn admitted(accounts: &BTreeMap<Pubkey, AccountSharedData>, epoch: Epoch, history: &StakeHistory, least: u64, ticket: u64) -> Vec<Entry> {
    let mut stakes: HashMap<Pubkey, u64> = HashMap::new();
    for account in accounts.values().filter(|a| *a.owner() == solana_sdk_ids::stake::id()) {
        if let Ok(StakeStateV2::Stake(_, stake, _)) = bincode::deserialize::<StakeStateV2>(account.data()) {
            *stakes.entry(stake.delegation.voter_pubkey).or_default() += stake.delegation.stake_v2(epoch, history, Some(0));
        }
    }
    let mut all: Vec<Entry> = accounts
        .iter()
        .filter(|(_, a)| *a.owner() == solana_sdk_ids::vote::id())
        .filter_map(|(key, a)| entry(*key, stakes.get(key).copied().unwrap_or(0), a).map(|e| (e, a.lamports())))
        .filter(|(e, lamports)| e.stake > 0 && e.bls.is_some() && lamports.saturating_sub(e.pending) >= least + ticket)
        .map(|(e, _)| e)
        .collect();
    all.sort_by_key(|e| std::cmp::Reverse(e.stake));
    if all.len() > LIMIT {
        // whoever has as little as the first one that is too much is out as well
        let floor = all[LIMIT].stake;
        all.truncate(LIMIT);
        all.retain(|e| e.stake > floor);
    }
    all
}

/// BLS Signer Indices, the amendment of SIMD-0326: the index of each vote account that has one
pub fn signers(all: &[Entry]) -> HashMap<Pubkey, u16> {
    let good = |e: &&Entry| e.stake > 0 && e.bls.is_some_and(|key| PubkeyAffine::try_from(PubkeyCompressed(key)).is_ok());
    let candidates: Vec<&Entry> = all.iter().filter(good).collect();
    let once = |e: &&&Entry| {
        candidates.iter().filter(|o| o.bls == e.bls).count() == 1 && candidates.iter().filter(|o| o.node == e.node).count() == 1
    };
    // with as many validators as there can be, this is a few million comparisons
    let mut rest: Vec<&Entry> = candidates.iter().filter(once).copied().collect();
    rest.sort_by(|a, b| b.stake.cmp(&a.stake).then(a.bls.cmp(&b.bls)));
    rest.iter().enumerate().map(|(i, e)| (e.vote, i as u16)).collect()
}

/// The data of `epoch_stakes(epoch)`
pub fn data(epoch: Epoch, mut all: Vec<Entry>) -> Vec<u8> {
    let signers = signers(&all);
    all.sort_by_key(|e| e.vote.to_bytes());
    let mut data = vec![0; HEADER + ENTRY * all.len()];
    let mut put = |at: usize, bytes: &[u8]| data[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, &1u32.to_le_bytes());
    put(4, &(all.len() as u32).to_le_bytes());
    put(8, &epoch.to_le_bytes());
    put(16, &all.iter().map(|e| e.stake).sum::<u64>().to_le_bytes());
    for (i, e) in all.iter().enumerate() {
        let at = HEADER + ENTRY * i;
        let (last, cumulative, previous) = e.last.unwrap_or((u64::MAX, 0, 0));
        put(at, e.vote.as_ref());
        put(at + 32, e.node.as_ref());
        put(at + 64, &e.stake.to_le_bytes());
        put(at + 72, &cumulative.to_le_bytes());
        put(at + 80, &e.bps[0].to_le_bytes());
        put(at + 82, &e.bps[1].to_le_bytes());
        put(at + 84, &signers.get(&e.vote).copied().unwrap_or(u16::MAX).to_le_bytes());
        put(at + 96, &e.bls.unwrap_or([0; 48]));
        put(at + 144, &e.pending.to_le_bytes());
        put(at + 152, &last.to_le_bytes());
        put(at + 160, &previous.to_le_bytes());
        put(at + 168, e.collectors[0].as_ref());
        put(at + 200, e.collectors[1].as_ref());
        // no location in any vote state of this engine
    }
    data
}

/// For changes in tests: a vote account in the newest format
pub fn read_vote(account: &AccountSharedData) -> VoteStateV4 {
    match vote_state(account.data()) {
        Some(VoteStateVersions::V4(v)) => *v,
        other => panic!("not a vote account of format 4: {other:?}"),
    }
}
pub fn write_vote(account: &mut AccountSharedData, state: VoteStateV4) {
    use solana_account::WritableAccount;
    let bytes = bincode::serialize(&VoteStateVersions::new_v4(state)).unwrap();
    let data = account.data_as_mut_slice();
    data.fill(0);
    data[..bytes.len()].copy_from_slice(&bytes);
}
