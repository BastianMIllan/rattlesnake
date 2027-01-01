//! Accounts that belong to the owner of the snapshots without being one that the runtime has published and still keeps, and the feature without
//! SIMD-0357. The second round of the work: each of these was a mistake of the first version.
//!
//! What goes is everything of this owner at the address of an epoch below `max(A, E.saturating_sub(7))`, at the next boundary, wherever it comes from.
//! [`stakes_tests::Chain`] compares this in every block: which accounts are there, their bytes and balance, and the capitalization.

use {
    agave_feature_set::validator_admission_ticket,
    solana_account::{AccountSharedData, ReadableAccount},
    solana_feature_gate_interface::{self as feature, Feature},
    solana_rent::Rent,
    solana_runtime::bank::Bank,
    solana_sdk_ids::system_program,
    stakes_tests::{model::address, *},
};

fn panics(f: impl FnOnce()) -> String {
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).expect_err("this has to be rejected");
    panic.downcast_ref::<String>().cloned().or(panic.downcast_ref::<&str>().map(|s| s.to_string())).unwrap()
}
fn stray(len: usize) -> AccountSharedData {
    AccountSharedData::new(3 * SOL, len, &model::owner())
}
/// Puts it into the state of a running chain, as a snapshot from somewhere else could have it.
fn put(chain: &mut Chain, epoch: u64, account: &AccountSharedData) {
    chain.store(&address(epoch), account);
    chain.there.insert(epoch, There::Stray { lamports: account.lamports(), data: account.data().to_vec() });
    chain.check();
}
/// A validator that starts from a snapshot of this block. Both make the same blocks until the first one of `epoch`.
fn reload_and_go_to(chain: &mut Chain, epoch: u64) -> Chain {
    let (config, full) = chain.full();
    let mut loaded = chain.load(&config, &full, None).unwrap_or_else(|e| panic!("slot {}: {e}", chain.slot()));
    for chain in [&mut *chain, &mut loaded] {
        chain.stride_to(epoch);
    }
    assert_eq!(chain.close(), loaded.close());
    loaded
}
fn is_there(chain: &Chain, epoch: u64) -> bool {
    chain.account(&address(epoch)).lamports() > 0
}

/// Point 1: Alpenglow is active and SIMD-0357 is not. In the genesis block, at a boundary, in a snapshot.
#[test]
fn without_the_ticket() {
    let without = vec![validator_admission_ticket::id()];
    let start = Start { without: without.clone(), ..Start::default() };
    assert!(panics(|| drop(Bank::new_for_tests(&start.genesis()))).contains("SIMD-0357"));

    let never = Start { without, ..Start::never() };
    let mut chain = Chain::new(&never);
    chain.stride_to(2);
    chain.order(&simd_0676());
    chain.go_to(95);
    assert!(panics(|| chain.go_to(96)).contains("SIMD-0357"));

    // the snapshot says that the feature is active, and the right accounts are there
    let mut chain = Chain::new(&never);
    let mut other = Chain::new(&Start::default());
    for chain in [&mut chain, &mut other] {
        chain.stride_to(2);
        chain.next();
    }
    chain.checked = false;
    for epoch in 0..3 {
        chain.store(&address(epoch), &other.account(&address(epoch)));
    }
    let lamports = Rent::default().minimum_balance(Feature::size_of());
    chain.store(&simd_0676(), &feature::create_account(&Feature { activated_at: Some(0) }, lamports));
    let (config, full) = chain.full();
    match chain.load(&config, &full, None) {
        Ok(_) => panic!("loaded"),
        Err(e) => assert!(e.contains("SIMD-0357") && !e.starts_with("panic"), "{e}"),
    }

    // without this feature it doesn't matter, and if both come at the same boundary it is fine
    let mut chain = Chain::new(&never);
    chain.stride_to(2);
    reload_and_go_to(&mut chain, 3);
    chain.next();
    chain.order(&validator_admission_ticket::id());
    chain.order(&simd_0676());
    chain.stride_to(4);
    assert!(chain.is_active());
    chain.next();
    reload_and_go_to(&mut chain, 6);
}

/// Point 2: something of this owner at an address from before the activation goes with the first boundary that publishes.
#[test]
fn from_before_the_activation() {
    for len in [32, 0, 1272] {
        for epoch in [0, 2, 5, 9] {
            let accounts = vec![(address(epoch), stray(len))];
            let mut chain = Chain::new(&Start { accounts, ..Start::never() });
            // and somebody has sent lamports to other old addresses
            chain.send(4, SOL).unwrap();
            chain.stride_to(9);
            chain.order(&simd_0676());
            chain.next();
            assert!(is_there(&chain, epoch));
            chain.stride_to(10);
            assert!(!is_there(&chain, epoch));
            assert_eq!(chain.there.keys().copied().collect::<Vec<_>>(), [4, 10], "what has no owner stays");
            chain.stride_to(19);
        }
    }
    // the feature comes after a gap
    let accounts = vec![(address(3), stray(32)), (address(6), stray(0))];
    let mut chain = Chain::new(&Start { accounts, ..Start::never() });
    chain.stride_to(2);
    chain.order(&simd_0676());
    chain.next();
    chain.go_to(chain.first_slot(7) + 3);
    assert_eq!(chain.there.keys().copied().collect::<Vec<_>>(), [7]);
}

/// Point 3: at the address of an epoch without blocks. It goes when the epoch expires, also if that happens inside of a gap.
#[test]
fn in_a_skipped_epoch() {
    for blocks in [&[2u64, 10, 11, 12][..], &[1, 2, 12, 13, 14], &[1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12], &[2, 40, 41]] {
        for len in [32, 0] {
            let accounts = vec![(address(3), stray(len))];
            let mut chain = Chain::new(&Start { accounts, ..Start::default() });
            for &epoch in blocks {
                chain.next();
                chain.go_to(chain.first_slot(epoch));
                assert_eq!(is_there(&chain, 3), epoch <= 10, "{blocks:?}, epoch {epoch}");
            }
        }
    }
}

/// Close to point 3: as long as such an account is inside of the eight epochs, it is no published snapshot, so it can't make a snapshot of the chain
/// invalid either.
#[test]
fn snapshot_with_one_in_a_skipped_epoch() {
    for len in [32, 0, 1272] {
        // no validator can start in 4, the epoch right after the gap, with or without the feature
        for epoch in 5..11 {
            let accounts = vec![(address(3), stray(len))];
            let mut chain = Chain::new(&Start { accounts, ..Start::default() });
            chain.stride_to(2);
            chain.go_to(chain.first_slot(4));
            chain.stride_to(epoch);
            assert!(is_there(&chain, 3));
            let loaded = reload_and_go_to(&mut chain, 11);
            assert!(!is_there(&loaded, 3));
        }
    }
}

/// Point 4: a snapshot has one from before the activation. It loads, and the next boundary closes it.
#[test]
fn snapshot_with_one_from_before_the_activation() {
    for activation in [4, 5] {
        for epoch in [5, 6, 9, 10, 11] {
            let mut chain = Chain::new(&Start::never());
            chain.stride_to(activation - 1);
            chain.order(&simd_0676());
            chain.stride_to(epoch);
            chain.next();
            put(&mut chain, 3, &stray(32));
            put(&mut chain, 0, &stray(0));
            let loaded = reload_and_go_to(&mut chain, epoch + 1);
            assert!(!is_there(&loaded, 3) && !is_there(&loaded, 0));
        }
    }
}

/// Point 5: a snapshot still has a published account that had expired. It loads, and the next boundary closes it, also if that is some epochs later.
#[test]
fn snapshot_with_an_expired_one() {
    for next in [11, 13, 30] {
        let mut chain = Chain::new(&Start::default());
        chain.stride_to(1);
        let first = chain.account(&address(1));
        chain.stride_to(10);
        chain.next();
        assert!(!is_there(&chain, 1));
        put(&mut chain, 1, &first);
        // this one was sent by somebody, and stays
        chain.send(2, SOL).unwrap();
        let (config, full) = chain.full();
        let mut loaded = chain.load(&config, &full, None).unwrap();
        for chain in [&mut chain, &mut loaded] {
            assert!(is_there(chain, 1));
            chain.go_to(chain.first_slot(next));
            assert!(!is_there(chain, 1) && is_there(chain, 2));
            assert_eq!(*chain.account(&address(2)).owner(), system_program::id());
        }
        assert_eq!(chain.close(), loaded.close());
    }
}

/// The boundary looks at the addresses of all past epochs: what that costs on a chain as old as mainnet, and that it finds what is there.
/// cargo test --test strays -- --nocapture old_chain
#[test]
fn old_chain() {
    let mut chain = Chain::new(&Start::default());
    chain.stride_to(2);
    chain.go_to(chain.first_slot(1_000));
    chain.next();
    for epoch in [0, 500, 992, 993, 995] {
        put(&mut chain, epoch, &stray(32));
    }
    let first = chain.first_slot(1_001);
    chain.close();
    let start = std::time::Instant::now();
    drop(Bank::new_from_parent(chain.bank.clone(), *chain.bank.leader(), first));
    println!("the whole boundary into epoch 1001: {:?}", start.elapsed());
    let start = std::time::Instant::now();
    (0..994).for_each(|epoch| drop(chain.account(&address(epoch))));
    println!("of it for the past addresses: {:?}", start.elapsed());
    chain.go_to(first);
    assert_eq!(chain.there.keys().copied().collect::<Vec<_>>(), [995, 1_000, 1_001]);
}
