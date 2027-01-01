//! Publication, funding, retention and closure over many epochs. `Chain` compares every start of an epoch with the proposal (`src/text.rs`); what
//! is here makes the situations and says in plain numbers what has to come out.

use {
    solana_account::{AccountSharedData, ReadableAccount, WritableAccount},
    solana_epoch_schedule::EpochSchedule,
    solana_pubkey::Pubkey,
    solana_system_interface::program as system_program,
    stakes_tests::{
        chain::{Chain, EPOCH, Robot, SOL, Setup, Validator, bls, identity, is_plain, key, reload, same_stakes, stake_account},
        text::{self, NO_INDEX, address},
    },
    std::collections::BTreeMap,
};

fn kept(first: u64, epoch: u64) -> Vec<u64> {
    (first.max(epoch.saturating_sub(7))..=epoch).collect()
}
fn in_system(lamports: u64) -> AccountSharedData {
    AccountSharedData::new(lamports, 0, &system_program::id())
}
/// (version, number of entries, epoch, stake) of a published account
fn header(chain: &Chain, epoch: u64) -> (u32, u32, u64, u64) {
    let account = chain.account(&address(epoch)).unwrap();
    let data = account.data();
    (
        u32::from_le_bytes(data[0..4].try_into().unwrap()),
        u32::from_le_bytes(data[4..8].try_into().unwrap()),
        u64::from_le_bytes(data[8..16].try_into().unwrap()),
        u64::from_le_bytes(data[16..24].try_into().unwrap()),
    )
}
/// The signer index of every vote account
fn indices(chain: &Chain, epoch: u64) -> BTreeMap<Pubkey, u16> {
    let account = chain.account(&address(epoch)).unwrap();
    account.data()[32..]
        .chunks(248)
        .map(|entry| (Pubkey::try_from(&entry[..32]).unwrap(), u16::from_le_bytes(entry[84..86].try_into().unwrap())))
        .collect()
}

#[test]
fn from_the_genesis_on() {
    let setup = Setup::usual(true);
    let mut chain = Chain::new(&setup);
    assert_eq!(chain.published(), [0]);
    assert_eq!(header(&chain, 0), (1, 5, 0, 60_000 * SOL));
    let mut robot = Robot::new(1);
    robot.validators = setup.validators.clone();
    for epoch in 1..=20 {
        robot.earn(&chain);
        chain.go_to(chain.slot() + 7);
        chain.start(epoch, 0);
        assert_eq!(chain.published(), kept(0, epoch));
        let (version, entries, named, stake) = header(&chain, epoch);
        assert_eq!((version, entries, named), (1, 5, epoch));
        assert!(stake >= 60_000 * SOL);
        // 32 + 5 * 248 bytes, and 128 for the account
        assert_eq!(chain.balance(&address(epoch)), (128 + 32 + 5 * 248) * 6_960);
    }
    // eight are there, thirteen are closed
    assert_eq!(chain.made, 21 * 1_400 * 6_960);
    assert_eq!(chain.burned, 13 * 1_400 * 6_960);
}

/// The feature is turned on at the start of this epoch.
fn later(first: u64) {
    let mut chain = Chain::new(&Setup::usual(false));
    chain.walk_to(first - 1);
    assert!(chain.published().is_empty());
    chain.order(&text::feature());
    chain.go_to(chain.slot() + 3);
    assert!(chain.published().is_empty());
    chain.start(first, 0);
    assert_eq!(chain.first, Some(first));
    // nothing is published for the epochs before
    for epoch in first..first + 12 {
        chain.walk_to(epoch);
        assert_eq!(chain.published(), kept(first, epoch));
    }
}
#[test]
fn turned_on_in_epoch_1() {
    later(1);
}
#[test]
fn turned_on_in_epoch_5() {
    later(5);
}
#[test]
fn turned_on_in_epoch_30() {
    later(30);
}

/// The chain turns everything on at the same start of an epoch: alpenglow, the admission and this.
#[test]
fn turned_on_together_with_what_it_needs() {
    let mut setup = Setup::usual(false);
    let needs = [agave_feature_set::alpenglow::id(), agave_feature_set::validator_admission_ticket::id()];
    setup.without = needs.to_vec();
    let mut chain = Chain::new(&setup);
    chain.walk_to(2);
    for id in needs.iter().chain([&text::feature()]) {
        chain.order(id);
    }
    chain.walk_to(12);
    assert_eq!((chain.first, chain.published()), (Some(3), kept(3, 12)));
}

/// Epochs without any block
#[test]
fn jumps() {
    let mut chain = Chain::new(&Setup::usual(true));
    chain.walk_to(3);
    chain.start(5, 0);
    assert_eq!(chain.published(), [0, 1, 2, 3, 5]);
    chain.start(8, 31);
    assert_eq!(chain.published(), [1, 2, 3, 5, 8]);
    chain.start(9, 0);
    assert_eq!(chain.published(), [2, 3, 5, 8, 9]);
    // as far as possible without losing all
    chain.start(16, 2);
    assert_eq!(chain.published(), [9, 16]);
    chain.start(24, 0);
    assert_eq!(chain.published(), [24]);
    chain.start(100, 0);
    assert_eq!(chain.published(), [100]);
    chain.walk_to(109);
    assert_eq!(chain.published(), kept(100, 109));
}
/// The feature is ordered, and then there is no block for a while.
#[test]
fn turned_on_by_a_jump() {
    for (from, to) in [(0, 2), (3, 20)] {
        let mut chain = Chain::new(&Setup::usual(false));
        chain.walk_to(from);
        chain.order(&text::feature());
        chain.start(to, 5);
        assert_eq!((chain.first, chain.published()), (Some(to), vec![to]));
        chain.walk_to(to + 9);
        assert_eq!(chain.published(), kept(to, to + 9));
    }
}
/// The placeholder of an epoch without blocks belongs to nobody: it stays, before and after its time.
#[test]
fn placeholders_of_epochs_without_blocks() {
    let mut chain = Chain::new(&Setup::usual(true));
    chain.walk_to(1);
    for epoch in [1, 2, 3, 4, 5, 6, 7, 20, 21] {
        chain.transfer(&address(epoch), SOL + epoch).unwrap();
    }
    chain.start(4, 0);
    chain.start(6, 0);
    chain.walk_to(19);
    chain.start(21, 0);
    chain.walk_to(32);
    for epoch in [2, 3, 5, 20] {
        assert!(is_plain(chain.account(&address(epoch)), SOL + epoch), "{epoch}");
    }
    for epoch in [1, 4, 6, 7, 21] {
        assert_eq!(chain.account(&address(epoch)), None, "{epoch}");
    }
}

/// Money that was there before: it stays, and only what is missing is new.
#[test]
fn prefunded() {
    let rent = (128 + 32 + 5 * 248) * 6_960;
    let cases = [1, 500, 890_880, rent - 1, rent, rent + 1, 3 * SOL, 1_000_000 * SOL];
    for from_genesis in [false, true] {
        let mut setup = Setup::usual(true);
        if from_genesis {
            setup.accounts = cases.iter().enumerate().map(|(i, lamports)| (address(i as u64), in_system(*lamports))).collect();
        }
        let mut chain = Chain::new(&setup);
        for (i, lamports) in cases.iter().enumerate().skip(!from_genesis as usize) {
            let (epoch, made) = (i as u64, chain.made);
            if !from_genesis {
                chain.store_and_count(&address(epoch), &in_system(*lamports));
                chain.walk_to(epoch);
                assert_eq!(chain.made - made, rent.saturating_sub(*lamports), "{lamports}");
            }
            chain.walk_to(epoch);
            assert_eq!(chain.balance(&address(epoch)), rent.max(*lamports));
        }
        // and all of it is burned in the end
        chain.walk_to(8);
        let before = chain.burned;
        chain.walk_to(15);
        let all: u64 = cases.iter().skip(1).map(|lamports| rent.max(*lamports)).sum();
        assert_eq!(chain.burned - before, all);
    }
}

/// Transfers to all kinds of addresses, with ordinary transactions
#[test]
fn transfers() {
    let mut chain = Chain::new(&Setup::usual(true));
    chain.walk_to(9);
    let rent = (128 + 32 + 5 * 248) * 6_960;
    // published: 2 to 9. One lamport more is fine, they stay rent-exempt.
    for epoch in 2..=9 {
        let data = chain.account(&address(epoch)).unwrap().data().to_vec();
        chain.transfer(&address(epoch), 1 + epoch).unwrap();
        let account = chain.account(&address(epoch)).unwrap();
        assert_eq!((account.lamports(), account.owner()), (rent + 1 + epoch, &text::owner()));
        assert_eq!(account.data(), data);
    }
    // expired: an ordinary account from now on, forever
    chain.transfer(&address(0), SOL).unwrap();
    // future: too little for an account at all, then enough for an empty one, which is too little for the data
    chain.transfer(&address(10), 1_000).unwrap_err();
    chain.transfer(&address(10), 890_880).unwrap();
    chain.transfer(&address(11), 50 * SOL).unwrap();
    let burned = chain.burned;
    chain.start(10, 0);
    assert_eq!((chain.balance(&address(10)), chain.burned - burned), (rent, rent + 3));
    chain.start(11, 0);
    assert_eq!((chain.balance(&address(11)), chain.burned - burned), (50 * SOL, 2 * rent + 3 + 4));
    chain.walk_to(18);
    assert_eq!(chain.account(&address(10)), None);
    chain.walk_to(19);
    assert_eq!(chain.account(&address(11)), None);
    assert!(is_plain(chain.account(&address(0)), SOL));
    // the owner's own address is an ordinary one
    chain.transfer(&text::owner(), SOL).unwrap();
    chain.walk_to(21);
    assert!(is_plain(chain.account(&text::owner()), SOL));
}

/// What a genesis has put at the address of epoch 0, or anybody at any: the publication replaces everything but the lamports.
#[test]
fn something_else_is_at_the_address() {
    let mut setup = Setup::usual(true);
    let foreign = |lamports: u64, space: usize, owner: &Pubkey| {
        let mut account = AccountSharedData::new(lamports, space, owner);
        account.data_as_mut_slice().fill(9);
        account.set_executable(true);
        account
    };
    setup.accounts = vec![
        (address(0), foreign(SOL, 100, &key("program", 0))),
        (address(1), foreign(7, 5_000, &text::owner())),
        (address(2), foreign(2 * SOL, 0, &text::owner())),
        // no epoch will ever have them in this test
        (key("foreign", 0), { AccountSharedData::new(SOL, 64, &text::owner()) }),
    ];
    let mut chain = Chain::new(&setup);
    assert_eq!(chain.balance(&address(0)), SOL);
    chain.walk_to(12);
    assert!(chain.account(&key("foreign", 0)) == Some(AccountSharedData::new(SOL, 64, &text::owner())));
}

/// An account of the owner that only the genesis can have made
fn from_the_genesis(lamports: u64, space: usize) -> AccountSharedData {
    AccountSharedData::new(lamports, space, &text::owner())
}
/// Accounts of the owner at the addresses of epochs without blocks. "Every expired epoch stakes account" is closed, and whose account it is says
/// the owner: it doesn't matter between which two blocks its epoch was skipped.
#[test]
fn owner_accounts_of_skipped_epochs() {
    // the epochs with blocks, and the one at whose start the account of epoch 3 has to go: the first one from 11 on
    for (epochs, end) in [
        (vec![2, 10, 11], 11),
        (vec![1, 2, 12, 13, 14], 12),
        (vec![2, 4, 5, 20], 20),
        (vec![1, 2, 10, 30], 30),
        (vec![11, 12], 11),
        (vec![100, 101], 100),
    ] {
        for (lamports, space) in [(3 * SOL, 32), (1, 0), (SOL, 5_000)] {
            let mut setup = Setup::usual(true);
            setup.accounts = vec![(address(3), from_the_genesis(lamports, space))];
            let mut chain = Chain::new(&setup);
            for epoch in &epochs {
                let burned = chain.burned;
                chain.start(*epoch, 0);
                let there = chain.account(&address(3));
                if *epoch < end {
                    assert!(there == Some(from_the_genesis(lamports, space)), "{epochs:?}: epoch {epoch}");
                } else {
                    assert!(there.is_none(), "{epochs:?}: still there in epoch {epoch}");
                }
                assert!(*epoch != end || chain.burned >= burned + lamports);
            }
        }
    }
}
/// The same for epochs before the activation: nothing below the range is left after the first start of an epoch with the feature.
#[test]
fn owner_accounts_from_before_the_activation() {
    for (before, first) in [(4, 5), (4, 30), (29, 30)] {
        let mut setup = Setup::usual(false);
        setup.accounts = [0, 1, 3, 4, 5, 6, 29, 30, 31].map(|epoch| (address(epoch), from_the_genesis(SOL + epoch, 32))).to_vec();
        let mut chain = Chain::new(&setup);
        chain.walk_to(before);
        assert_eq!(chain.published(), [0, 1, 3, 4, 5, 6, 29, 30, 31].into_iter().filter(|epoch| *epoch < before + 20).collect::<Vec<_>>());
        chain.order(&text::feature());
        chain.start(first, 0);
        assert_eq!(chain.first, Some(first));
        let later = [5, 6, 29, 30, 31].into_iter().filter(|epoch| *epoch > first && *epoch < first + 20);
        assert_eq!(chain.published(), [first].into_iter().chain(later).collect::<Vec<_>>());
        chain.walk_to(first + 9);
    }
}

/// The genesis has `account` at the address of this epoch, and its data are the very bytes that the chain publishes there. `walk` brings a chain to
/// the start of the epoch.
fn with_the_right_data(setup: &Setup, epoch: u64, account: &AccountSharedData, walk: impl Fn(&mut Chain)) -> (Setup, AccountSharedData) {
    let with = |account: &AccountSharedData| Setup { accounts: vec![(address(epoch), account.clone())], ..setup.clone() };
    // The data don't change what a chain does, the lamports might: so they are there already when the bytes are made.
    let mut chain = Chain::new(&with(account));
    walk(&mut chain);
    let mut account = account.clone();
    account.set_data_from_slice(chain.account(&address(epoch)).unwrap().data());
    (with(&account), account)
}
/// Nobody has published it, whatever it looks like. So it gets what every account gets at its publication: what is missing for the rent, and the owner.
#[test]
fn the_right_data_from_the_genesis() {
    let rent = (128 + 32 + 5 * 248) * 6_960;
    for epoch in [0, 1, 3] {
        for (owner, executable) in [(text::owner(), false), (text::owner(), true), (key("program", 0), false)] {
            for lamports in [1, 5, 890_880, rent - 1, rent, rent + 1, 3 * SOL] {
                let mut account = AccountSharedData::new(lamports, 0, &owner);
                account.set_executable(executable);
                let (setup, account) = with_the_right_data(&Setup::usual(true), epoch, &account, |chain| chain.walk_to(epoch));
                let mut chain = Chain::new(&setup);
                if epoch > 0 {
                    chain.walk_to(epoch - 1);
                    assert!(chain.account(&address(epoch)) == Some(account.clone()));
                    chain.walk_to(epoch);
                }
                let published = chain.account(&address(epoch)).unwrap();
                assert!(published.data() == account.data(), "the test has made the wrong bytes");
                let name = format!("epoch {epoch}, {lamports} lamports, owner {owner}, executable {executable}");
                assert_eq!((published.lamports(), published.owner(), published.executable()), (rent.max(lamports), &text::owner(), false), "{name}");
                chain.walk_to(epoch + 7);
                assert!(chain.account(&address(epoch)) == Some(published), "{name}");
                let burned = chain.burned;
                chain.walk_to(epoch + 8);
                assert_eq!((chain.account(&address(epoch)), chain.burned - burned), (None, rent.max(lamports)), "{name}");
            }
        }
    }
}
/// The same, and the rent changes at the same start of an epoch: the minimum is the new one. An account of an epoch before keeps its balance.
#[test]
fn the_right_data_and_another_rent() {
    use agave_feature_set::{set_lamports_per_byte_to_696 as low, set_lamports_per_byte_to_6960 as high};
    let bytes = 128 + 32 + 5 * 248;
    let setup = Setup { without: vec![low::id(), high::id()], ..Setup::usual(true) };
    // epochs 0 and 1 with 6,960 lamports for a byte, 2 and 3 with 696, and from 4 on with 6,960 again
    let walk = |chain: &mut Chain, epoch: u64| {
        while chain.epoch() < epoch {
            match chain.epoch() {
                1 => chain.order(&low::id()),
                3 => chain.order(&high::id()),
                _ => {}
            }
            chain.start(chain.epoch() + 1, 0);
        }
    };
    for (epoch, rent) in [(1, 6_960), (2, 696), (3, 696), (4, 6_960), (5, 6_960)] {
        for lamports in [5, bytes * 696 - 1, bytes * 696, bytes * 6_960 - 1, bytes * 6_960, SOL] {
            let account = AccountSharedData::new(lamports, 0, &text::owner());
            let (setup, account) = with_the_right_data(&setup, epoch, &account, |chain| walk(chain, epoch));
            let mut chain = Chain::new(&setup);
            walk(&mut chain, epoch);
            assert_eq!(chain.bank.rent_collector().rent.lamports_per_byte, rent);
            let published = chain.account(&address(epoch)).unwrap();
            assert!(published.data() == account.data(), "the test has made the wrong bytes");
            assert_eq!(published.lamports(), lamports.max(bytes * rent), "epoch {epoch}, {lamports} lamports");
            walk(&mut chain, 7);
            assert!(chain.account(&address(epoch)) == Some(published));
        }
    }
}
/// "Repeating publication for an already-published epoch leaves both its data and balance unchanged."
#[test]
fn repetition() {
    // two chains that do the same, but only the first one repeats
    let [mut chain, mut other] = [(); 2].map(|_| Chain::new(&Setup::usual(true)));
    for chain in [&chain, &other] {
        chain.store_and_count(&address(3), &in_system(7 * SOL));
    }
    let repeat = |chain: &Chain| {
        let (accounts, capitalization) = (chain.accounts(), chain.bank.capitalization());
        (0..3).for_each(|_| chain.bank.repeat_on_chain_epoch_stakes_for_tests());
        assert!(chain.accounts() == accounts && chain.bank.capitalization() == capitalization, "slot {}", chain.slot());
    };
    repeat(&chain);
    for epoch in 1..=12 {
        chain.start(epoch, epoch % 3);
        other.start(epoch, epoch % 3);
        repeat(&chain);
        // somebody pays into it, and a validator gets other numbers: the snapshot stays what it was
        for chain in [&mut chain, &mut other] {
            chain.go_to(chain.slot() + 3);
            chain.transfer(&address(epoch), SOL + epoch).unwrap();
            chain.change_vote(&Validator::new(1, 0).vote, |state| state.inflation_rewards_commission_bps = epoch as u16);
        }
        repeat(&chain);
        chain.go_to(chain.slot() + 2);
        other.go_to(other.slot() + 2);
        repeat(&chain);
        chain.end();
        other.end();
        assert_eq!(chain.bank.hash(), other.bank.hash());
        let mut loaded = chain.resume(reload(&mut chain.fork()).unwrap());
        loaded.go_to(loaded.slot() + 1);
        repeat(&loaded);
    }
}

/// Who is in the signer set, by hand
#[test]
fn signer_indices() {
    let stake = 1_000 * SOL;
    let mut keys: Vec<[u8; 48]> = (100..103).map(bls).collect();
    keys.sort();
    let validators = vec![
        // 0: the most stake
        Validator::new(0, 50 * stake),
        // 1, 2: the same identity, so both are out
        Validator::new(1, 40 * stake),
        Validator::new(2, 30 * stake).with(|v| v.state.node_pubkey = key("node", 1)),
        // 3, 4, 5: the same key, all three are out, also the one with more stake
        Validator::new(3, 45 * stake),
        Validator::new(4, 20 * stake).with(|v| v.state.bls_pubkey_compressed = Some(bls(3))),
        Validator::new(5, 20 * stake).with(|v| v.state.bls_pubkey_compressed = Some(bls(3))),
        // 6, 7, 8: no key that is one: zeros, no point, and the point that doesn't count
        Validator::new(6, 60 * stake).with(|v| v.state.bls_pubkey_compressed = Some([0; 48])),
        Validator::new(7, 61 * stake).with(|v| v.state.bls_pubkey_compressed = Some([7; 48])),
        Validator::new(8, 62 * stake).with(|v| v.state.bls_pubkey_compressed = Some(identity())),
        // 9: the identity of 6, who is out already, so this one stays
        Validator::new(9, 10 * stake).with(|v| v.state.node_pubkey = key("node", 6)),
        // 10, 11, 12: equal stakes, in the order of their keys
        Validator::new(10, 15 * stake).with(|v| v.state.bls_pubkey_compressed = Some(keys[2])),
        Validator::new(11, 15 * stake).with(|v| v.state.bls_pubkey_compressed = Some(keys[0])),
        Validator::new(12, 15 * stake).with(|v| v.state.bls_pubkey_compressed = Some(keys[1])),
        // 13: an identity with 14, and a key with 15. All three are out.
        Validator::new(13, 5 * stake),
        Validator::new(14, 6 * stake).with(|v| v.state.node_pubkey = key("node", 13)),
        Validator::new(15, 7 * stake).with(|v| v.state.bls_pubkey_compressed = Some(bls(13))),
        // 16: no key at all, 17: no stake, 18: less than the ticket. None of them is admitted.
        Validator::new(16, 9 * stake).with(|v| v.state.bls_pubkey_compressed = None),
        Validator::new(17, 0),
        Validator::new(18, 9 * stake).with(|v| v.lamports = text::minimum_balance(3_762) + 800_000_000 - 1),
        // 19: exactly enough for the genesis, which has slots of 400 ms. At the start of epoch 1 and of epoch 2 it pays 0.8 SOL.
        Validator::new(19, stake).with(|v| v.lamports = text::minimum_balance(3_762) + 1_600_000_000),
    ];
    let expected: BTreeMap<Pubkey, u16> = (0..16)
        .map(|i| (i, NO_INDEX))
        .chain([(0, 0), (11, 1), (12, 2), (10, 3), (9, 4)])
        .map(|(i, index)| (key("vote", i), index))
        .collect();
    let with_19 = || expected.iter().map(|(k, v)| (*k, *v)).chain([(key("vote", 19), 5)]).collect::<BTreeMap<_, _>>();

    let mut setup = Setup::new(true, validators);
    setup.inflation = false;
    let mut chain = Chain::new(&setup);
    assert_eq!(indices(&chain, 0), with_19());
    chain.walk_to(1);
    assert_eq!(indices(&chain, 1), with_19());
    chain.walk_to(2);
    assert_eq!(indices(&chain, 2), with_19());
    // that was its last ticket
    chain.walk_to(3);
    assert_eq!(indices(&chain, 3), expected);
    // the signers of the next epoch in the engine are the same ones
    let map = chain.bank.epoch_stakes(4).unwrap().bls_pubkey_to_rank_map().clone();
    assert_eq!(map.len(), 5);
    for (vote, index) in &expected {
        assert_eq!(map.get_rank_for_vote_pubkey(vote).copied(), (*index != NO_INDEX).then_some(*index));
    }
}

/// Nobody can sign: all of them have an index that isn't one.
#[test]
fn no_signers() {
    let validators = (0..4).map(|i| Validator::new(i, 1_000 * SOL).with(|v| v.state.bls_pubkey_compressed = Some([7; 48]))).collect();
    let mut chain = Chain::new(&Setup::new(true, validators));
    chain.walk_to(3);
    assert!(indices(&chain, 3).values().all(|index| *index == NO_INDEX));
    assert_eq!(header(&chain, 3).1, 4);
}

/// More than 2,000 validators. Those with as much stake as the first one that has to go go as well.
#[test]
fn too_many_validators() {
    // 1,990 above the edge, 30 on it, 5 below
    let stake = |i: u64| match i {
        0..1_990 => 5_000 * SOL + i % 700,
        1_990..2_020 => 4_000 * SOL,
        _ => 3_000 * SOL,
    };
    let mut setup = Setup::new(true, (0..2_025).map(|i| Validator::new(i, stake(i))).collect());
    setup.inflation = false;
    let mut chain = Chain::new(&setup);
    assert_eq!(header(&chain, 0).1, 1_990);
    // without 20 of those on the edge, exactly 2,000 are better than the next one
    for i in 2_000..2_020 {
        chain.change_vote(&key("vote", i), |v| v.bls_pubkey_compressed = None);
    }
    chain.walk_to(1);
    assert_eq!(header(&chain, 1).1, 2_000);
    assert_eq!(chain.account(&address(1)).unwrap().data().len(), 496_032);
    // without the last ones all of them have a place, and nobody has to go
    for i in 2_020..2_025 {
        chain.change_vote(&key("vote", i), |v| v.bls_pubkey_compressed = None);
    }
    chain.walk_to(2);
    assert_eq!(header(&chain, 2).1, 2_000);
}

/// Everything in an entry, by hand
#[test]
fn fields() {
    let mut setup = Setup::usual(true);
    setup.inflation = false;
    let chain = &mut Chain::new(&setup);
    let vote = key("vote", 3);
    chain.change_vote(&vote, |v| {
        v.inflation_rewards_commission_bps = 65_535;
        v.block_revenue_commission_bps = 1_234;
        v.inflation_rewards_collector = key("inflation", 1);
        v.block_revenue_collector = key("revenue", 1);
        v.pending_delegator_rewards = 777;
        // the last one is the separator between the two kinds of credits
        v.epoch_credits = vec![(0, 5_000, 4_000), (1, 0, 0)];
    });
    chain.change_vote(&key("vote", 2), |v| v.epoch_credits = vec![(0, 1 << 40, 3)]);
    chain.start(1, 0);
    let account = chain.account(&address(1)).unwrap();
    let entry = |vote: &Pubkey| {
        let found: Vec<_> = account.data()[32..].chunks(248).filter(|entry| &entry[..32] == vote.as_ref()).collect();
        assert_eq!(found.len(), 1);
        found[0].to_vec()
    };
    let mut expected = vec![];
    expected.extend(vote.to_bytes());
    expected.extend(key("node", 3).to_bytes());
    expected.extend((13_000 * SOL).to_le_bytes());
    expected.extend(0u64.to_le_bytes());
    expected.extend([255, 255]);
    expected.extend(1_234u16.to_le_bytes());
    expected.extend(1u16.to_le_bytes());
    expected.extend([0; 10]);
    expected.extend(bls(3));
    expected.extend(777u64.to_le_bytes());
    expected.extend(1u64.to_le_bytes());
    expected.extend(0u64.to_le_bytes());
    expected.extend(key("inflation", 1).to_bytes());
    expected.extend(key("revenue", 1).to_bytes());
    expected.extend([0; 16]);
    assert_eq!(entry(&vote), expected);
    let other = entry(&key("vote", 2));
    assert_eq!((&other[72..80], &other[152..160], &other[160..168]), (&(1u64 << 40).to_le_bytes()[..], &[0; 8][..], &3u64.to_le_bytes()[..]));
    // never any reward: no epoch
    assert_eq!(entry(&key("vote", 1))[152..168], [[255; 8], [0; 8]].concat());
}

/// The same start of an epoch on several forks, also with different things before it
#[test]
fn forks() {
    let mut chain = Chain::new(&Setup::usual(true));
    chain.walk_to(8);
    let mut other = chain.fork();
    // this fork sends money to two of them, the other one doesn't
    chain.go_to(chain.slot() + 1);
    chain.transfer(&address(9), 9 * SOL).unwrap();
    chain.transfer(&address(1), SOL).unwrap();
    other.go_to(other.slot() + 2);

    let mut again = chain.fork();
    let mut late = chain.fork();
    chain.start(9, 0);
    other.start(9, 1);
    late.start(9, 2);
    again.start(9, 0);
    for fork in [&mut chain, &mut other, &mut late, &mut again] {
        assert_eq!(fork.published(), kept(0, 9));
        fork.end();
    }
    let accounts = [&chain, &other, &late, &again].map(|fork| fork.account(&address(9)).unwrap());
    assert!(accounts[0] == accounts[2] && accounts[0] == accounts[3]);
    assert_eq!(accounts[0].data(), accounts[1].data());
    assert_eq!(accounts[0].lamports(), 9 * SOL);
    assert_eq!(accounts[1].lamports(), (128 + 32 + 5 * 248) * 6_960);
    assert_eq!(chain.bank.hash(), again.bank.hash());
    assert_eq!(chain.burned, other.burned + SOL);
    // one skips an epoch that the other one has
    chain.walk_to(12);
    other.start(12, 0);
    assert_eq!(chain.published(), kept(0, 12));
    assert_eq!(other.published(), [5, 6, 7, 8, 9, 12]);
}

/// Somebody gets his commission at an address of the epoch stakes.
#[test]
fn collectors() {
    for revenue in [false, true] {
        let mut setup = Setup::usual(true);
        for epoch in 1..=4 {
            setup.accounts.push((address(epoch), in_system(SOL)));
        }
        for (i, validator) in setup.validators.iter_mut().enumerate().take(4) {
            let collector = address(1 + i as u64);
            if revenue {
                validator.state.block_revenue_collector = collector;
            } else {
                validator.state.inflation_rewards_collector = collector;
            }
        }
        let mut chain = Chain::new(&setup);
        let mut robot = Robot::new(2);
        robot.validators = setup.validators.clone();
        for epoch in 1..=14 {
            robot.earn(&chain);
            chain.transfer(&key("somebody", epoch), SOL).unwrap();
            chain.start(epoch, 0);
            chain.go_to(chain.slot() + 1);
            chain.transfer(&key("somebody", epoch), SOL).unwrap();
            chain.go_to(chain.slot() + 1);
        }
        chain.end();
        assert_eq!(chain.bank.calculate_capitalization_for_tests(), chain.bank.capitalization());
        // the published ones never got anything after they were published, the system accounts before did
        println!("revenue {revenue}: {:?}", (1..=4).map(|epoch| chain.balance(&address(epoch))).collect::<Vec<_>>());
    }
}

/// Short epochs at the beginning, as most test networks have them: the offset is right, so this is allowed.
#[test]
fn short_epochs_first() {
    let mut setup = Setup::usual(true);
    setup.schedule = EpochSchedule::custom(256, 256, true);
    let mut chain = Chain::new(&setup);
    for epoch in 1..=12 {
        chain.start(epoch, 1);
        assert_eq!(chain.published(), kept(0, epoch));
    }
    assert_eq!(chain.bank.epoch_schedule().get_slots_in_epoch(12), 256);
}

/// Two chains with the same steps, one with the feature. Everything else is equal: every account, and the capitalization but for what the
/// publications made and the closures burned.
fn twins(seed: u64) {
    let mut robots = [Robot::new(seed), Robot::new(seed)];
    let mut setup = Setup::new(false, robots[0].validators.clone());
    setup.inflation = false;
    // one genesis, so that the two have the same blockhashes
    let [mut with, mut without] = [Chain::new(&setup), Chain::new(&setup)];
    with.order(&text::feature());
    for _ in 0..14 {
        for (chain, robot) in [&mut with, &mut without].into_iter().zip(&mut robots) {
            for _ in 0..robot.chance.below(5) {
                // not the money for the addresses: this is what differs
                robot.step_without_money(chain);
            }
            robot.earn(chain);
            let (epochs, late) = (1 + robot.chance.below(8) / 7 * 3, robot.chance.below(3));
            chain.start(chain.epoch() + epochs, late);
        }
        let (mut a, mut b) = (with.accounts(), without.accounts());
        assert!(a.remove(&text::feature()).is_some());
        for epoch in 0..with.epoch() + 1 {
            assert_eq!(a.remove(&address(epoch)).is_some(), with.is_published(epoch));
            assert_eq!(b.remove(&address(epoch)), None);
        }
        // this one has the hashes of the blocks, and the feature is in them
        for accounts in [&mut a, &mut b] {
            accounts.remove(&solana_sdk_ids::sysvar::slot_hashes::id()).unwrap();
            // This one is how much the votes of an epoch can earn, computed from the capitalization, and the other one repeats it (total_rewards).
            // So the lamports of the publications of earlier epochs are in there.
            accounts.remove(&Pubkey::from_str_const("3vJzniWALu2qGFJ1ZY6JD3Y2ZmA5zWqmVdDX7yBXHgu7")).unwrap();
            accounts.get_mut(&solana_sdk_ids::sysvar::epoch_rewards::id()).unwrap().data_as_mut_slice()[64..72].fill(0);
        }
        for (key, account) in &a {
            assert!(b.get(key) == Some(account), "{key} in epoch {}: {account:?} and {:?}", with.epoch(), b.get(key));
        }
        assert_eq!(a.len(), b.len());
        let feature = with.balance(&text::feature());
        assert_eq!(with.bank.capitalization() - with.made + with.burned, without.bank.capitalization() + feature);
        // what the engine uses for the next epochs is the same as well
        for (epoch, stakes) in with.bank.epoch_stakes_map() {
            same_stakes(*epoch, stakes, without.bank.epoch_stakes(*epoch).unwrap());
        }
    }
}
#[test]
fn twins_1() {
    (0..8).for_each(twins);
}
#[test]
fn twins_2() {
    (8..16).for_each(twins);
}

/// Everything by chance, with and without jumps
fn by_chance(seed: u64) {
    let mut robot = Robot::new(seed);
    let active = seed % 2 == 0;
    let mut chain = Chain::new(&Setup::new(active, robot.validators.clone()));
    let order = robot.chance.below(5);
    for round in 0..16 {
        for _ in 0..robot.chance.below(5) {
            robot.step(&chain);
        }
        if !active && round == order {
            chain.order(&text::feature());
        }
        robot.earn(&chain);
        if robot.chance.below(2) == 0 {
            chain.go_to((chain.slot() + 1).max(chain.bank.epoch_schedule().get_last_slot_in_epoch(chain.epoch())));
            robot.step(&chain);
        }
        let epochs = if robot.chance.below(6) == 0 { 1 + robot.chance.below(11) } else { 1 };
        chain.start(chain.epoch() + epochs, robot.chance.below(EPOCH));
        for _ in 0..robot.chance.below(3) {
            robot.step(&chain);
        }
        chain.check_all();
    }
    chain.end();
    assert!(chain.first.is_some());
    assert!(chain.made > 0);
}
#[test]
fn by_chance_1() {
    (0..15).for_each(by_chance);
}
#[test]
fn by_chance_2() {
    (15..30).for_each(by_chance);
}
#[test]
fn by_chance_3() {
    (30..45).for_each(by_chance);
}
#[test]
fn by_chance_4() {
    (45..60).for_each(by_chance);
}

/// A new delegation counts in the account of the first epoch in which a part of it is active, and a stake that ends counts less and less.
#[test]
fn stake_comes_and_goes() {
    let mut setup = Setup::usual(true);
    setup.inflation = false;
    let mut chain = Chain::new(&setup);
    let vote = key("vote", 1);
    chain.walk_to(2);
    chain.store_and_count(&key("more", 0), &stake_account(&vote, 100 * SOL, 2, u64::MAX));
    chain.walk_to(3);
    chain.store_and_count(&key("stake", 1), &stake_account(&vote, 11_000 * SOL, u64::MAX, 4));
    chain.walk_to(7);
    let of = |epoch: u64| {
        let account = chain.account(&address(epoch)).unwrap();
        let entry = account.data()[32..].chunks(248).find(|entry| &entry[..32] == vote.as_ref()).unwrap().to_vec();
        u64::from_le_bytes(entry[64..72].try_into().unwrap())
    };
    assert_eq!((of(1), of(2), of(3), of(4)), (11_000 * SOL, 11_000 * SOL, 11_100 * SOL, 11_100 * SOL));
    // at most 9 percent of all stake can end in an epoch: 5,409 SOL of 60,100
    assert_eq!(of(5), 11_100 * SOL - 5_409 * SOL);
    assert!(of(6) < of(5));
}
