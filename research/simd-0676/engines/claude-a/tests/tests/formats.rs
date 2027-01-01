//! All formats of vote accounts that the engine has. The older ones have no BLS key, so SIMD-0357 never selects them and no chain publishes them. The
//! proposal says nevertheless what an entry makes of them, and so does the code.

use {
    solana_account::ReadableAccount,
    solana_clock::Clock,
    solana_pubkey::Pubkey,
    solana_runtime::bank::on_chain_epoch_stakes::{EpochStakesData, MalformedEpochStakes},
    solana_vote::vote_account::{VoteAccount, VoteAccounts},
    solana_vote_interface::state::{VoteInit, VoteState1_14_11, VoteStateV3, VoteStateV4, VoteStateVersions},
    stakes_tests::{
        Chance,
        chain::{key, vote_account},
        text::{self, Admitted},
    },
};

fn credits(chance: &mut Chance) -> Vec<(u64, u64, u64)> {
    let entries = [0, 1, 2, 64][chance.below(4) as usize];
    // any numbers, also smaller than the ones before, as after a migration or a wrap
    (0..entries).map(|_| (chance.below(1_000), chance.below(u64::MAX), chance.below(u64::MAX))).collect()
}
fn old(chance: &mut Chance, number: u64) -> VoteStateV3 {
    let init = VoteInit {
        node_pubkey: key("node", number),
        authorized_voter: key("voter", number),
        authorized_withdrawer: key("withdrawer", number),
        // more than 100 percent is possible in the old formats, too
        commission: chance.below(256) as u8,
    };
    VoteStateV3 { epoch_credits: credits(chance), ..VoteStateV3::new(&init, &Clock::default()) }
}
fn new(chance: &mut Chance, number: u64) -> VoteStateV4 {
    VoteStateV4 {
        node_pubkey: key("node", number),
        inflation_rewards_collector: key("inflation", number),
        block_revenue_collector: key("revenue", number),
        inflation_rewards_commission_bps: chance.below(1 << 16) as u16,
        block_revenue_commission_bps: chance.below(1 << 16) as u16,
        pending_delegator_rewards: chance.below(u64::MAX),
        epoch_credits: credits(chance),
        ..VoteStateV4::default()
    }
}

#[test]
fn every_format() {
    for seed in 0..50 {
        let mut chance = Chance::new(seed);
        let rows: Vec<Admitted> = (0..30)
            .map(|number| {
                let state = match number % 3 {
                    0 => VoteStateVersions::V1_14_11(Box::new(VoteState1_14_11::from(old(&mut chance, number)))),
                    1 => VoteStateVersions::V3(Box::new(old(&mut chance, number))),
                    _ => VoteStateVersions::new_v4(new(&mut chance, number)),
                };
                Admitted { vote: key("vote", number), stake: chance.below(1 << 50), account: vote_account(1, state) }
            })
            .collect();
        let accounts: VoteAccounts = rows
            .iter()
            .map(|row| (row.vote, (row.stake, VoteAccount::try_from(row.account.clone()).unwrap())))
            .collect();
        let made = EpochStakesData::from_vote_accounts(seed, &accounts, None);
        let data = made.serialize();
        assert!(data == text::data(seed, &rows), "seed {seed}");
        // and read again
        let (read, signers) = EpochStakesData::deserialize(&data, seed).unwrap();
        assert!(read == made && signers.is_none());
    }
}

/// An entry of an old account, number by number
#[test]
fn an_old_account() {
    let init = VoteInit { node_pubkey: key("node", 1), authorized_voter: Pubkey::default(), authorized_withdrawer: Pubkey::default(), commission: 7 };
    let state = VoteStateV3 { epoch_credits: vec![(8, 50, 40), (9, 75, 50)], ..VoteStateV3::new(&init, &Clock::default()) };
    let account = vote_account(1, VoteStateVersions::V3(Box::new(state)));
    assert_eq!(account.data()[0], 2);
    let accounts: VoteAccounts = [(key("vote", 1), (1_000, VoteAccount::try_from(account).unwrap()))].into_iter().collect();
    let data = EpochStakesData::from_vote_accounts(10, &accounts, None).serialize();
    assert_eq!(data.len(), 280);
    let entry = &data[32..];
    assert_eq!(&entry[..32], key("vote", 1).as_ref());
    assert_eq!(&entry[32..64], key("node", 1).as_ref());
    let number = |at: usize| u64::from_le_bytes(entry[at..at + 8].try_into().unwrap());
    assert_eq!((number(64), number(72), number(144), number(152), number(160)), (1_000, 75, 0, 9, 50));
    assert_eq!(&entry[80..86], [700u16.to_le_bytes(), 10_000u16.to_le_bytes(), [255; 2]].as_flattened());
    assert_eq!(&entry[86..144], [0; 58]);
    assert_eq!(&entry[168..200], key("vote", 1).as_ref());
    assert_eq!(&entry[200..232], key("node", 1).as_ref());
    assert_eq!(&entry[232..], [0; 16]);
}

/// Nobody can make the reader panic.
#[test]
fn any_bytes() {
    let mut chance = Chance::new(7);
    assert_eq!(EpochStakesData::deserialize(&[], 0).unwrap_err(), MalformedEpochStakes::Length { entries: 0, length: 0 });
    for _ in 0..20_000 {
        let length = match chance.below(3) {
            0 => chance.below(400),
            1 => 32 + 248 * chance.below(4),
            _ => 32,
        };
        let mut data: Vec<u8> = (0..length).map(|_| chance.below(256) as u8).collect();
        // often a header that is good up to some point
        let fields: [&[u8]; 4] = [&1u32.to_le_bytes(), &(length.saturating_sub(32) as u32 / 248).to_le_bytes(), &5u64.to_le_bytes(), &[0; 16]];
        let good: Vec<u8> = fields.concat();
        let first = (chance.below(33) as usize).min(data.len());
        data[..first].copy_from_slice(&good[..first]);
        if let Ok((read, _)) = EpochStakesData::deserialize(&data, 5) {
            assert_eq!(read.serialize(), data);
        }
    }
}
