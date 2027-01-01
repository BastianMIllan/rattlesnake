// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The chain turns the three features on: one by one in every order, all at once, some of them never.

use {
    loader_tests::{
        ALL, DEPLOY, EXTEND, WRITE,
        chain::{Record, Switch, run},
        new_features,
        scenarios::{DAYS, days},
        ways::Way,
    },
    solana_instruction_error::InstructionError::{self, *},
    solana_transaction_error::TransactionError,
};

fn check(r: &Record, epochs: [Option<u64>; 3]) {
    let failed = |e: InstructionError| Err(TransactionError::InstructionError(0, e));
    let mut deployed_before = false;
    for b in 0..DAYS {
        // the first block of the scenario is the first one of epoch 1
        let on = |i: usize| epochs[i].is_some_and(|e| e <= b as u64 + 1);
        let info = format!("block {b}, features from epochs {epochs:?}");
        let status = |t: usize| r.tx(b, t).status.clone();
        assert_eq!(status(0), if on(0) { Ok(()) } else { failed(InvalidInstructionData) }, "{info}");
        assert_eq!(status(1), if on(1) { Ok(()) } else { failed(Custom(0)) }, "{info}");
        assert_eq!(status(2), if on(1) { Ok(()) } else { failed(PrivilegeEscalation) }, "{info}");
        assert_eq!(status(3), if on(2) { failed(InvalidInstructionData) } else { Ok(()) }, "{info}");
        if b > 0 {
            for t in [4, 5] {
                assert_eq!(status(t).is_ok(), deployed_before, "{info}: {:?}", status(t));
            }
        }
        deployed_before = on(1);
    }
}
#[test]
fn one_by_one_in_every_order() {
    let s = days();
    let mut all = vec![];
    for a in 2..=5 {
        for b in 2..=5 {
            for c in 2..=5 {
                if a != b && b != c && a != c {
                    all.push([Some(a), Some(b), Some(c)]);
                }
            }
        }
    }
    assert_eq!(all.len(), 24);
    all.iter().for_each(|epochs| check(&run(&s, Switch::Epochs(*epochs), Way::Stock), *epochs));
}
#[test]
fn together_some_of_them_or_none() {
    let s = days();
    for mask in 0..=ALL {
        for epoch in [0, 3] {
            let epochs = [WRITE, DEPLOY, EXTEND].map(|bit| (mask & bit != 0).then_some(epoch));
            let r = run(&s, Switch::Epochs(epochs), Way::Stock);
            check(&r, epochs);
            // until the epoch comes: results and accounts of a chain where nobody has asked for anything
            if epoch == 3 {
                let never = run(&s, Switch::Epochs([None; 3]), Way::Stock);
                for b in 0..2 {
                    assert!(r.0[b].receipts == never.0[b].receipts && r.0[b].accounts == never.0[b].accounts, "block {b}, {epochs:?}");
                }
                // the account that asks is stored in the block before the epoch
                assert_eq!(r.0[0].hash, never.0[0].hash);
            }
        }
    }
}
/// The engine knows the three keys and their names, and no chain has them on by itself.
#[test]
fn known_and_not_active() {
    use agave_feature_set::{FEATURE_NAMES, FeatureSet};
    let set = FeatureSet::default();
    for (id, number) in new_features().iter().zip(["SIMD-0648", "SIMD-0684", "SIMD-0685"]) {
        assert!(FEATURE_NAMES[id].starts_with(number), "{}", FEATURE_NAMES[id]);
        assert!(set.inactive().contains(id) && !set.is_active(id));
        assert!(FeatureSet::all_enabled().is_active(id));
    }
    // each key switches its own thing, and only that
    let show = |set: &FeatureSet| {
        let f = set.runtime_features();
        [f.loader_v3_unbound_instruction_data, f.loader_v3_allow_prefunded_programdata, f.loader_v3_remove_extend_program]
    };
    for mask in 0..=ALL {
        let mut set = FeatureSet::default();
        new_features().iter().enumerate().filter(|(i, _)| mask >> i & 1 != 0).for_each(|(_, id)| set.activate(id, 0));
        assert_eq!(show(&set), [0, 1, 2].map(|i| mask >> i & 1 != 0));
    }
}
