//! Every way to load a snapshot makes the same check of the published accounts: from an archive, with an incremental one, and from the folder of a
//! validator that has stopped; each of them also with the option that only loads so many slots. This option turns off the comparison of hash and
//! capitalization, so there this check is the only one that notices a missing account. The third round of the work: with the option it was left out.

use {
    agave_feature_set::{alpenglow, validator_admission_ticket},
    solana_account::{AccountSharedData, ReadableAccount, WritableAccount},
    solana_pubkey::Pubkey,
    stakes_tests::{model::address, *},
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    Archive,
    Incremental,
    Folder,
}
const WAYS: [Way; 3] = [Way::Archive, Way::Incremental, Way::Folder];

/// A chain in the epoch `last`, its snapshot with `change`, and a validator that starts from it. `limit` gets the number of slots in the snapshot.
fn load(start: &Start, last: u64, way: Way, limit: impl FnOnce(usize) -> Option<usize>, change: impl FnOnce(&Chain)) -> (Chain, Result<Chain, String>) {
    let mut chain = Chain::new(start);
    for epoch in 1..last {
        chain.stride_to(epoch);
    }
    chain.next();
    let base = (way == Way::Incremental).then(|| {
        let (config, full) = chain.full();
        (config, full, chain.slot())
    });
    chain.stride_to(last);
    chain.next();
    chain.checked = false;
    change(&chain);
    let loaded = match (way, base) {
        (Way::Folder, _) => {
            chain.close();
            chain.bank.squash();
            chain.bank.force_flush_accounts_cache();
            let limit = limit(chain.bank.get_snapshot_storages(None).len());
            chain.load_folder(limit)
        }
        (_, None) => {
            let (config, full) = chain.full();
            match limit(chain.bank.get_snapshot_storages(None).len()) {
                None => chain.load(&config, &full, None),
                Some(limit) => chain.load_limited(&config, &full, None, limit),
            }
        }
        (_, Some((config, full, base))) => {
            let incremental = chain.incremental_in(&config, base);
            match limit(0) {
                None => chain.load(&config, &full, Some(&incremental)),
                Some(limit) => chain.load_limited(&config, &full, Some(&incremental), limit),
            }
        }
    };
    (chain, loaded)
}
fn refused(loaded: Result<Chain, String>, why: &str, what: &str) {
    match loaded {
        Ok(_) => panic!("{what}: loaded, in spite of: {why}"),
        Err(e) => assert!(e.contains(why) && !e.starts_with("panic"), "{what}: {e}"),
    }
}
/// no limit, and one that is higher than the number of slots
const LIMITS: [Option<usize>; 2] = [None, Some(1_000)];

/// A snapshot in order loads in all ways, and the validator makes the same blocks as the one that has been running.
#[test]
fn intact() {
    for start in [Start::default(), Start::never()] {
        for way in WAYS {
            for limit in LIMITS {
                let (mut chain, loaded) = load(&start, 9, way, |_| limit, |_| ());
                let mut loaded = loaded.unwrap_or_else(|e| panic!("{way:?}, {limit:?}: {e}"));
                assert_eq!((chain.slot(), chain.close()), (loaded.slot(), loaded.close()));
                loaded.checked = true;
                loaded.stride_to(11);
                // the folder has the files of the first chain, which can't go on
                if way != Way::Folder {
                    chain.stride_to(11);
                    assert_eq!(chain.close(), loaded.close(), "{way:?}, {limit:?}");
                }
            }
        }
    }
}

/// One of the eight accounts is missing, each of them once.
#[test]
fn missing() {
    for way in WAYS {
        for limit in LIMITS {
            for epoch in 2..10 {
                let gone = |chain: &Chain| {
                    assert!(chain.account(&address(epoch)).lamports() > 0);
                    chain.store(&address(epoch), &AccountSharedData::default());
                };
                let (_, loaded) = load(&Start::default(), 9, way, |_| limit, gone);
                refused(loaded, &format!("the epoch stakes account of epoch {epoch}, {}, is missing", address(epoch)), &format!("{way:?}, {limit:?}"));
            }
        }
    }
}

/// The first validator of a published account has more stake, and the sum fits to it.
fn one_lamport_more(account: &mut AccountSharedData) {
    for at in [16, 32 + 64] {
        let field: &mut [u8; 8] = (&mut account.data_as_mut_slice()[at..at + 8]).try_into().unwrap();
        *field = (u64::from_le_bytes(*field) + 1).to_le_bytes();
    }
}

/// The other reasons to refuse a snapshot hold with the limit as well: another owner, damaged data, another stake than in the manifest, and the
/// feature without what it depends on.
#[test]
fn other_damage() {
    let with = |epoch: u64, change: fn(&mut AccountSharedData)| {
        move |chain: &Chain| {
            let mut account = chain.account(&address(epoch));
            change(&mut account);
            chain.store(&address(epoch), &account);
        }
    };
    let without = |feature: Pubkey| move |chain: &Chain| chain.store(&feature, &AccountSharedData::default());
    for way in WAYS {
        for limit in LIMITS {
            let what = format!("{way:?}, {limit:?}");
            let check = |change: &dyn Fn(&Chain), why: &str| refused(load(&Start::default(), 9, way, |_| limit, change).1, why, &what);
            check(&with(6, |a| a.set_owner(solana_sdk_ids::system_program::id())), "is missing");
            check(&with(3, |a| a.data_as_mut_slice()[0] = 2), "version 2");
            check(&with(9, |a| a.data_as_mut_slice()[16] ^= 1), "total stake");
            check(&with(8, one_lamport_more), "but in the manifest");
            check(&without(alpenglow::id()), "Alpenglow (SIMD-0326) is not");
            check(&without(validator_admission_ticket::id()), "SIMD-0357) is not");
        }
    }
}

/// A limit that leaves out even one slot never gives a bank, with or without the feature: the newest slot goes first, and it has the slot history.
/// So nobody who could load something before is refused now.
#[test]
fn limits_that_leave_something_out() {
    for start in [Start::default(), Start::never()] {
        let slots = std::cell::Cell::new(0);
        let all = |n: usize| {
            slots.set(n);
            Some(n)
        };
        load(&start, 9, Way::Archive, all, |_| ()).1.unwrap_or_else(|e| panic!("{e}"));
        assert!(slots.get() > 2);
        for limit in 1..slots.get() {
            assert!(load(&start, 9, Way::Archive, |_| Some(limit), |_| ()).1.is_err(), "{limit} of {} slots", slots.get());
        }
    }
}
