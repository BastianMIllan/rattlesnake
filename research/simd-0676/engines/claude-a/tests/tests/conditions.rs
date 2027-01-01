//! What has to be true when the feature becomes active, and that a chain without it may have any schedule.

use {
    agave_feature_set::{alpenglow, validator_admission_ticket},
    solana_epoch_schedule::EpochSchedule,
    solana_genesis_config::GenesisConfig,
    solana_runtime::{
        bank::Bank,
        genesis_utils::{
            ValidatorVoteKeypairs, activate_all_features, activate_all_features_tower, create_genesis_config, create_genesis_config_with_tower_leader,
            create_genesis_config_with_tower_vote_accounts,
        },
    },
    stakes_tests::{
        chain::{Chain, EPOCH, Setup, key},
        text,
    },
    std::panic::{AssertUnwindSafe, catch_unwind},
};

/// The engine refuses to go on, and says why.
fn refused(what: impl FnOnce()) -> String {
    let error = catch_unwind(AssertUnwindSafe(what)).expect_err("this has to be refused");
    error.downcast_ref::<String>().cloned().unwrap_or_else(|| error.downcast_ref::<&str>().unwrap().to_string())
}
fn with_offset(active: bool, slots: u64, offset: u64, warmup: bool) -> Setup {
    Setup { schedule: EpochSchedule::custom(slots, offset, warmup), ..Setup::usual(active) }
}

#[test]
fn another_offset_in_the_genesis() {
    for (slots, offset, warmup) in [(EPOCH, 2 * EPOCH, false), (EPOCH, 3 * EPOCH, false), (64, 32, false), (64, 65, false), (64, 63, false), (128, 256, true)] {
        let error = refused(|| _ = Chain::new(&with_offset(true, slots, offset, warmup)));
        let why = format!("leader_schedule_slot_offset is {offset}, but it must be equal to slots_per_epoch, which is {slots}");
        assert!(error.contains(&why), "{error}");
    }
}

/// The chain runs until the start of the epoch in which the feature would become active.
#[test]
fn another_offset_at_an_activation() {
    let mut chain = Chain::new(&with_offset(false, EPOCH, 2 * EPOCH, false));
    chain.walk_to(4);
    chain.order(&text::feature());
    chain.go_to(chain.bank.epoch_schedule().get_last_slot_in_epoch(4));
    let error = refused(|| chain.start(5, 0));
    assert!(error.contains("leader_schedule_slot_offset is 64, but it must be equal to slots_per_epoch, which is 32"), "{error}");
}

#[test]
fn another_offset_without_the_feature() {
    for (slots, offset) in [(EPOCH, 2 * EPOCH), (EPOCH, 4 * EPOCH)] {
        let mut chain = Chain::new(&with_offset(false, slots, offset, false));
        chain.walk_to(10);
        assert_eq!(chain.published(), [] as [u64; 0]);
    }
}

#[test]
fn without_what_it_needs_in_the_genesis() {
    for (id, name) in [(alpenglow::id(), "SIMD-0326"), (validator_admission_ticket::id(), "SIMD-0357")] {
        let error = refused(|| _ = Chain::new(&Setup { without: vec![id], ..Setup::usual(true) }));
        assert!(error.contains("a feature that they depend on isn't") && error.contains(name), "{error}");
    }
}

#[test]
fn without_what_it_needs_at_an_activation() {
    let without = || Setup { without: vec![validator_admission_ticket::id()], ..Setup::usual(false) };
    let mut chain = Chain::new(&without());
    chain.walk_to(2);
    chain.order(&text::feature());
    let error = refused(|| chain.start(3, 0));
    assert!(error.contains("SIMD-0357"), "{error}");

    // one epoch later than what it needs, and in the same
    for together in [false, true] {
        let mut chain = Chain::new(&without());
        chain.order(&validator_admission_ticket::id());
        if !together {
            chain.start(1, 0);
        }
        chain.order(&text::feature());
        chain.walk_to(12);
        assert_eq!(chain.published(), (5..=12).collect::<Vec<_>>());
        assert_eq!(chain.first, Some(if together { 1 } else { 2 }));
    }
}

/// The helpers that make a genesis for development with all features: a chain of Tower can't have this one, and has to start nevertheless.
#[test]
fn a_genesis_with_all_features() {
    let check = |genesis: &GenesisConfig, tower: bool| {
        let bank = Bank::new_for_tests(genesis);
        assert_eq!(bank.feature_set.is_active(&alpenglow::id()), !tower);
        assert_eq!(bank.feature_set.is_active(&text::feature()), !tower);
        assert_eq!(bank.get_account(&text::address(0)).is_some(), !tower);
    };
    let usual = create_genesis_config(1_000_000_000).genesis_config;
    check(&usual, false);
    for tower in [false, true] {
        let mut genesis = usual.clone();
        genesis.accounts.retain(|_, account| account.owner != solana_sdk_ids::feature::id());
        if tower { activate_all_features_tower(&mut genesis) } else { activate_all_features(&mut genesis) }
        check(&genesis, tower);
    }
    check(&create_genesis_config_with_tower_leader(1_000_000_000, &key("node", 1), 1_000_000).genesis_config, true);
    let validators = [ValidatorVoteKeypairs::new_rand()];
    check(&create_genesis_config_with_tower_vote_accounts(1_000_000_000, &validators, vec![1_000_000]).genesis_config, true);
}
