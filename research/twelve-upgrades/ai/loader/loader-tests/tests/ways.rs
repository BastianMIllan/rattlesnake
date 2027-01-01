// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! All scenarios, with every set of the three features, in every way in which this engine runs transactions: always the same record, down to the hash
//! of each bank. Without the features it is the record of the engine before the change.
//!
//! The switches of a way count for a whole process, so the program `ways` of this crate does the work, with JOBS (8) threads at a time in all of them
//! together. Every process does only a small part: a finished chain with the scheduler leaves some megabytes behind.

use {
    loader_tests::{
        ALL, DEPLOY, EXTEND, WRITE,
        chain::Format,
        names, scenarios,
        ways::{THREADS, WAYS, Way},
    },
    std::{
        collections::BTreeMap,
        process::Command,
        sync::{
            Mutex, MutexGuard, OnceLock,
            atomic::{AtomicUsize, Ordering::Relaxed},
        },
    },
};

/// name of the scenario and set of features -> hash of the record
type Digests = BTreeMap<(String, u8), String>;

/// The tests of this file wait for each other.
fn one() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
fn run(way: Way) -> Digests {
    let _one = one();
    let jobs: usize = std::env::var("JOBS").map_or(8, |n| n.parse().unwrap());
    let threads = match way {
        Way::Stream | Way::StreamLater => THREADS,
        Way::FastLater => 2,
        _ => 1,
    };
    const PARTS: usize = 40;
    let next = AtomicUsize::new(0);
    let done = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..(jobs / threads).max(1) {
            s.spawn(|| {
                while let Some(i) = Some(next.fetch_add(1, Relaxed)).filter(|i| *i < PARTS) {
                    let out = Command::new(env!("CARGO_BIN_EXE_ways")).args([format!("{way:?}"), format!("{i}/{PARTS}")]).output().unwrap();
                    done.lock().unwrap().push(out);
                }
            });
        }
    });
    let done = done.into_inner().unwrap();
    assert_eq!(done.len(), PARTS);
    let mut all = Digests::new();
    for out in done {
        assert!(out.status.success(), "{way:?}: {}", String::from_utf8_lossy(&out.stderr));
        for line in String::from_utf8(out.stdout).unwrap().lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            if let ["engine", text] = fields[..] {
                // is it really the way that its name says?
                let numbers: Vec<u64> = text.split(' ').filter_map(|x| x.parse().ok()).collect();
                let [flat, flat_steps, cross, cross_steps, code, helper] = numbers[..] else { panic!("{text}") };
                let on = match way {
                    Way::Stock | Way::Batch | Way::Simulate => numbers == [0; 6],
                    Way::Flat => flat != 0 && flat_steps > 0 && cross == 0,
                    Way::Cross => cross != 0 && cross_steps > 0 && flat == 0,
                    Way::Fast | Way::FastSimulate | Way::FastBatch | Way::Stream => flat != 0 && cross != 0 && code > 0 && helper == 0,
                    Way::FastLater | Way::StreamLater => flat != 0 && cross != 0 && code > 0 && helper > 0,
                };
                assert!(on, "{way:?}: {text}");
                continue;
            }
            let [name, mask, digest] = fields[..] else { panic!("{line}") };
            assert!(all.insert((name.into(), mask.parse().unwrap()), digest.into()).is_none(), "{line}");
        }
    }
    all
}
fn stock() -> &'static Digests {
    static STOCK: OnceLock<Digests> = OnceLock::new();
    STOCK.get_or_init(|| run(Way::Stock))
}
fn like_stock(way: Way) {
    assert!(WAYS.contains(&way));
    let (want, have) = (stock(), run(way));
    let all = scenarios::all();
    // no format that goes over the wire has room for these, and the scheduler takes nothing else
    let left_out: Vec<&String> = all.iter().filter(|s| way.plain() == Way::Stream && s.blocks.iter().flatten().any(|tx| tx.format == Format::Raw)).map(|s| &s.name).collect();
    assert_eq!(have.len(), 8 * (all.len() - left_out.len()));
    let other: Vec<_> = have.iter().filter(|(k, v)| want[k] != **v).map(|(k, _)| format!("{} with {}", k.0, names(k.1))).collect();
    assert!(other.is_empty(), "{way:?}: {} of {} differ: {other:?}", other.len(), have.len());
    println!("{way:?}: {} records like those of the usual way; left out: {left_out:?}", have.len());
}
#[test]
fn batches_of_three() {
    like_stock(Way::Batch);
}
#[test]
fn simulated_first() {
    like_stock(Way::Simulate);
}
#[test]
fn table_of_accounts() {
    like_stock(Way::Flat);
}
#[test]
fn own_calls() {
    like_stock(Way::Cross);
}
#[test]
fn own_compiler_and_all_short_cuts() {
    like_stock(Way::Fast);
}
#[test]
fn own_compiler_simulated_first() {
    like_stock(Way::FastSimulate);
}
#[test]
fn own_compiler_batches_of_three() {
    like_stock(Way::FastBatch);
}
#[test]
fn several_threads() {
    like_stock(Way::Stream);
}#[test]
fn programs_prepared_beside() {
    like_stock(Way::FastLater);
}
#[test]
fn several_threads_and_programs_prepared_beside() {
    like_stock(Way::StreamLater);
}

/// The same when the chain turns the features on while the engine runs, one by one in every order; what comes out is checked in activation.rs.
#[test]
fn activation_in_every_way() {
    let _one = one();
    let lines = |way: Way| {
        let out = Command::new(env!("CARGO_BIN_EXE_ways")).args([format!("{way:?}"), "epochs".into()]).output().unwrap();
        assert!(out.status.success(), "{way:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let want = lines(Way::Stock);
    assert_eq!(want.lines().map(|l| l.split_once('\t').unwrap().1).collect::<std::collections::BTreeSet<_>>().len(), 9);
    WAYS.iter().for_each(|way| assert_eq!(lines(*way), want, "{way:?}"));
}

/// The file was made by the engine before the change, see recorded/make.sh.
#[test]
fn without_the_features_nothing_has_changed() {
    let before: BTreeMap<&str, &str> = include_str!("../recorded/before.txt").lines().filter(|l| !l.starts_with('#')).map(|l| l.split_once('\t').unwrap()).collect();
    let stock = stock();
    let now: BTreeMap<&str, &str> = stock.iter().filter(|(k, _)| k.1 == 0).map(|(k, v)| (k.0.as_str(), v.as_str())).collect();
    assert_eq!(before.len(), scenarios::all().len());
    let other: Vec<_> = now.iter().filter(|(k, v)| before.get(*k) != Some(v)).map(|(k, _)| k).collect();
    assert!(other.is_empty() && now.len() == before.len(), "{} of {} differ: {other:?}", other.len(), now.len());
    println!("{} scenarios as before", now.len());
}
/// Each feature changes what its text speaks of, whatever the other two are; nothing else changes anything.
#[test]
fn every_set_of_features() {
    let stock = stock();
    let mut really = BTreeMap::new();
    let mut wrong = vec![];
    for s in scenarios::all() {
        let of = |mask: u8| &stock[&(s.name.clone(), mask)];
        let other = (0..=ALL).filter(|mask| of(*mask) != of(mask & s.touches));
        wrong.extend(other.map(|mask| format!("{}: {} is not like {}", s.name, names(mask), names(mask & s.touches))));
        for bit in [WRITE, DEPLOY, EXTEND] {
            *really.entry(bit).or_insert(0) += usize::from(of(bit) != of(0));
        }
    }
    println!("scenarios with another record when only this feature is active: {really:?}");
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(really[&WRITE] > 40 && really[&DEPLOY] > 150 && really[&EXTEND] > 40, "{really:?}");
}
