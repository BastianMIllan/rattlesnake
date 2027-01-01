//! The bytes of the accounts, with the code of the engine itself (the other tests use only what is on the chain).

use {
    solana_pubkey::Pubkey,
    solana_runtime::epoch_stakes_account::*,
    stakes_tests::{Validator, model},
};

/// Made with a program of its own from the definition of a PDA: sha256 over seeds, bump, owner and marker, for the highest bump that is not on the
/// curve. The bumps are 255, except 254 for a million and 251 for the last epoch of all.
#[test]
fn addresses() {
    for (epoch, address) in [
        (0, "HcNB8Rc7C5fyAhirVVkGWtxErRyD7trTcTt7Z3Z1XZKF"),
        (1, "3gmFF4JcQ5VuLdNmGWDtXFUaaUUiBgnqi4anLynXNx4s"),
        (2, "5Cqua74z1T6y6YLBzruh2u4vLXjGkChQYRqVyjpXw5qB"),
        (7, "FTBrCNfQ2cjSUmPQSwQSNqvdbyhkA9nYspm8YCwgo3Ug"),
        (800, "6hV5PVW5DGicpCEzfwV6xbgUYwAmiKrCMCyLHuVDWeae"),
        (1_000_000, "F7mbCNF9XKaPEkBGbuJFyRg181gjYqUdKAz7P2sEgJ9j"),
        (u64::MAX, "DL685qHheekhzZnVqMBbbxzMo8BM4ofuegJugPW1mTk6"),
    ] {
        let wanted: Pubkey = address.parse().unwrap();
        assert_eq!(solana_runtime::epoch_stakes_account::address(epoch), wanted);
        assert_eq!(model::address(epoch), wanted);
    }
}

fn example() -> EpochStakesSnapshot {
    let entry = |n: u8| EpochStakesEntry {
        vote_pubkey: Pubkey::new_from_array([n; 32]),
        node_pubkey: Pubkey::new_from_array([n + 1; 32]),
        delegated_stake: 0x0102_0304_0506_0708 + n as u64,
        accumulated_lamports: 0x1112_1314_1516_1718,
        inflation_rewards_commission_bps: 0x2122,
        block_revenue_commission_bps: 0x3132,
        bls_signer_index: 0x4142,
        bls_pubkey_compressed: [n + 2; 48],
        pending_delegator_rewards: 0x5152_5354_5556_5758,
        last_reward_epoch: 0x6162_6364_6566_6768,
        previous_accumulated_lamports: 0x7172_7374_7576_7778,
        inflation_rewards_collector: Pubkey::new_from_array([n + 3; 32]),
        block_revenue_collector: Pubkey::new_from_array([n + 4; 32]),
        location: [-1, 0x0a0b_0c0d, i32::MIN],
    };
    let entries = vec![entry(1), entry(100)];
    EpochStakesSnapshot { epoch: 0x8182_8384_8586_8788, total_stake: entries.iter().map(|e| e.delegated_stake).sum(), entries }
}

/// Every byte of two entries, at the place where the table of the text has it.
#[test]
fn layout() {
    let data = example().serialize();
    assert_eq!(data.len(), 32 + 2 * 248);
    let mut wanted = vec![1, 0, 0, 0, 2, 0, 0, 0, 0x88, 0x87, 0x86, 0x85, 0x84, 0x83, 0x82, 0x81];
    wanted.extend([0x10 + 101, 0x0e, 0x0c, 0x0a, 0x08, 0x06, 0x04, 0x02]);
    wanted.extend([0; 8]);
    for n in [1u8, 100] {
        let start = wanted.len();
        let at = |wanted: &Vec<u8>, offset: usize| assert_eq!(wanted.len() - start, offset);
        wanted.extend([n; 32]);
        at(&wanted, 32);
        wanted.extend([n + 1; 32]);
        at(&wanted, 64);
        wanted.extend([8 + n, 7, 6, 5, 4, 3, 2, 1]);
        at(&wanted, 72);
        wanted.extend([0x18, 0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11]);
        at(&wanted, 80);
        wanted.extend([0x22, 0x21, 0x32, 0x31, 0x42, 0x41]);
        at(&wanted, 86);
        wanted.extend([0; 10]);
        at(&wanted, 96);
        wanted.extend([n + 2; 48]);
        at(&wanted, 144);
        wanted.extend([0x58, 0x57, 0x56, 0x55, 0x54, 0x53, 0x52, 0x51]);
        at(&wanted, 152);
        wanted.extend([0x68, 0x67, 0x66, 0x65, 0x64, 0x63, 0x62, 0x61]);
        at(&wanted, 160);
        wanted.extend([0x78, 0x77, 0x76, 0x75, 0x74, 0x73, 0x72, 0x71]);
        at(&wanted, 168);
        wanted.extend([n + 3; 32]);
        at(&wanted, 200);
        wanted.extend([n + 4; 32]);
        at(&wanted, 232);
        wanted.extend([0xff, 0xff, 0xff, 0xff, 0x0d, 0x0c, 0x0b, 0x0a, 0, 0, 0, 0x80]);
        at(&wanted, 244);
        wanted.extend([0; 4]);
        at(&wanted, 248);
    }
    assert_eq!(data, wanted);
    assert_eq!(EpochStakesSnapshot::parse(example().epoch, &data).unwrap(), example());
}

/// Each bit of the header and of the entries has a meaning or has to be zero: whatever is changed is refused or read as something else, and what is
/// read has exactly the same bytes again.
#[test]
fn every_bit() {
    let good = example();
    let data = good.serialize();
    for i in 0..data.len() * 8 {
        let mut other = data.clone();
        other[i / 8] ^= 1 << (i % 8);
        if let Ok(read) = EpochStakesSnapshot::parse(good.epoch, &other) {
            assert_ne!(read, good, "bit {i}");
            assert_eq!(read.serialize(), other, "bit {i}");
        }
    }
    for len in 0..data.len() {
        EpochStakesSnapshot::parse(good.epoch, &data[..len]).unwrap_err();
    }
    EpochStakesSnapshot::parse(good.epoch + 1, &data).unwrap_err();
}

/// The largest account that the text knows, and one without entries
#[test]
fn sizes() {
    let entries: Vec<_> = (0..2_000u32)
        .map(|i| {
            let mut key = [0; 32];
            key[..4].copy_from_slice(&i.to_be_bytes());
            EpochStakesEntry { vote_pubkey: Pubkey::new_from_array(key), ..example().entries[0].clone() }
        })
        .collect();
    let total_stake = entries.iter().map(|e| e.delegated_stake).fold(0, u64::wrapping_add);
    let mut all = EpochStakesSnapshot { epoch: 5, total_stake, entries };
    assert_eq!(all.serialize().len(), 496_032);
    // 2000 times this stake is more than a u64 has
    assert!(EpochStakesSnapshot::parse(5, &all.serialize()).unwrap_err().contains("total stake"));
    all.entries.iter_mut().for_each(|e| e.delegated_stake = 3);
    all.total_stake = 6_000;
    assert_eq!(EpochStakesSnapshot::parse(5, &all.serialize()).unwrap(), all);
    all.entries.push(EpochStakesEntry { vote_pubkey: Pubkey::new_from_array([9; 32]), delegated_stake: 0, ..example().entries[0].clone() });
    assert!(EpochStakesSnapshot::parse(5, &all.serialize()).unwrap_err().contains("more than 2000"));
    let none = EpochStakesSnapshot { epoch: 5, total_stake: 0, entries: vec![] };
    assert_eq!(none.serialize().len(), 32);
    assert_eq!(EpochStakesSnapshot::parse(5, &none.serialize()).unwrap(), none);
}

/// The model of the tests and the engine are two programs. They have to agree on the indices also where the chains don't go: stakes that only differ
/// by one, keys and identities that are shared in every combination. 400 random sets of up to ten validators.
#[test]
fn signer_sets() {
    use {solana_account::ReadableAccount, stakes_tests::*};
    let names: Vec<[u8; 48]> = (0..6).map(|i| bls_key(&format!("set {i}"))).collect();
    let mut seed = 0x1234_5678_9abc_def0u64;
    let mut random = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    // whole chains are slow, so each genesis block has one set
    for _ in 0..400 {
        let validators = (0..1 + random(10) as usize)
            .map(|i| {
                Validator::new(i, 1_000 * SOL + random(3)).with(|s| {
                    s.node_pubkey = key(&format!("identity {}", random(8)));
                    s.bls_pubkey_compressed = match random(8) {
                        0 => Some([0; 48]),
                        1 => None,
                        x => Some(names[x as usize - 2]),
                    };
                })
            })
            .collect();
        let chain = Chain::new(&Start { validators, ..Start::default() });
        let data = chain.account(&model::address(0)).data().to_vec();
        assert_eq!(EpochStakesSnapshot::parse(0, &data).unwrap().serialize(), data);
    }
}

/// An entry of a vote account in each of the formats. On a chain only the newest one can be in a snapshot, since the others have no BLS key and
/// SIMD-0357 asks for one. What the text says about them is done all the same.
#[test]
fn old_formats() {
    use {solana_vote::vote_account::VoteAccount, stakes_tests::key};
    let of = |v: &Validator| {
        let account = VoteAccount::try_from(v.account()).unwrap();
        EpochStakesEntry::new(v.vote, 5, account.vote_state_view(), 9)
    };
    let history = vec![(3, 10, 0), (4, 30, 10), (11, 70, 30)];
    for credits in [vec![], history.clone()] {
        let v = Validator::new(0, 0).with(|s| {
            s.inflation_rewards_commission_bps = 700;
            s.block_revenue_commission_bps = 12_345;
            s.inflation_rewards_collector = key("one");
            s.block_revenue_collector = key("two");
            s.pending_delegator_rewards = 77;
            s.epoch_credits = credits.clone();
        });
        let (last_reward_epoch, accumulated_lamports, previous_accumulated_lamports) = if credits.is_empty() { (u64::MAX, 0, 0) } else { (11, 70, 30) };
        let new = EpochStakesEntry {
            vote_pubkey: v.vote,
            node_pubkey: v.state.node_pubkey,
            delegated_stake: 5,
            accumulated_lamports,
            inflation_rewards_commission_bps: 700,
            block_revenue_commission_bps: 12_345,
            bls_signer_index: 9,
            bls_pubkey_compressed: v.state.bls_pubkey_compressed.unwrap(),
            pending_delegator_rewards: 77,
            last_reward_epoch,
            previous_accumulated_lamports,
            inflation_rewards_collector: key("one"),
            block_revenue_collector: key("two"),
            location: [0; 3],
        };
        assert_eq!(of(&v), new);
        // 7 percent, all of the block revenue for the validator, itself and its identity as collectors, no key
        let old = EpochStakesEntry {
            block_revenue_commission_bps: 10_000,
            bls_pubkey_compressed: [0; 48],
            pending_delegator_rewards: 0,
            inflation_rewards_collector: v.vote,
            block_revenue_collector: v.state.node_pubkey,
            ..new
        };
        for format in [1, 3] {
            assert_eq!(of(&Validator { format, ..v.clone() }), old, "format {format}");
        }
    }
}

#[test]
fn constants() {
    assert_eq!(OWNER, model::owner());
    assert_eq!((HEADER_SIZE, ENTRY_SIZE, MAX_ENTRIES), (model::HEADER, model::ENTRY, model::LIMIT));
    assert_eq!([0, 6, 7, 8, 100].map(oldest_retained), [0, 0, 0, 1, 93]);
    assert_eq!(agave_feature_set::on_chain_epoch_stakes::id(), stakes_tests::simd_0676());
    assert!(agave_feature_set::FEATURE_NAMES.contains_key(&stakes_tests::simd_0676()));
    let _ = Validator::new(0, 0);
}
