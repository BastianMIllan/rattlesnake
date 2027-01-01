//! The engine has several ways to do the same work, chosen by environment variables: which accounts it keeps decoded in memory, and whether the vote
//! accounts that footers change are read from the account store again or remembered (`known_votes.rs`). All of them have to come to the same state of
//! every slot, with the feature and without it, and without it to the state that the engine had before the feature existed (`tests/before.txt`).
//!
//! A way is fixed for a whole process, so every chain runs in a process of its own (`bin/record.rs`).

use std::{collections::HashMap, process::Command, thread};

/// What was recorded, and how often the engine used what it remembered
fn record(chains: &str, way: &[(&str, &str)]) -> (String, HashMap<String, u64>) {
    let names = ["STAKES_WAY", "RSX_VOTES", "RSX_FOOTER"];
    let mut command = Command::new(env!("CARGO_BIN_EXE_record"));
    names.iter().for_each(|name| _ = command.env_remove(name));
    let out = command.arg(chains).envs(way.iter().copied()).output().unwrap();
    let errors = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{way:?}: {}", errors.lines().filter(|line| !line.starts_with('[')).collect::<Vec<_>>().join("\n"));
    let counts = errors.lines().last().unwrap().trim_matches(['[', ']', '(', ')']);
    let counts = counts.split("), (").map(|count| count.split_once(", ").unwrap());
    (String::from_utf8(out.stdout).unwrap(), counts.map(|(name, n)| (name.trim_matches('"').into(), n.parse().unwrap())).collect())
}

const WAYS: [&[(&str, &str)]; 5] = [
    &[("STAKES_WAY", "stock")],
    &[("STAKES_WAY", "flat")],
    // everything remembered, and compared with the usual way after every footer
    &[("STAKES_WAY", "stock"), ("RSX_FOOTER", "1"), ("RSX_VOTES", "63")],
    // without the comparison, which could hide something by reading
    &[("STAKES_WAY", "stock"), ("RSX_FOOTER", "1"), ("RSX_VOTES", "59")],
    &[("STAKES_WAY", "flat"), ("RSX_FOOTER", "1"), ("RSX_VOTES", "59")],
];

fn all_ways(chains: &str) -> Vec<String> {
    let runs: Vec<_> = thread::scope(|scope| {
        let threads: Vec<_> = WAYS.iter().map(|way| scope.spawn(move || record(chains, way))).collect();
        threads.into_iter().map(|thread| thread.join().unwrap()).collect()
    });
    for (way, (_, counts)) in WAYS.iter().zip(&runs) {
        let is_remembered = way.len() == 3;
        for name in ["changed", "hashed", "leader"] {
            assert_eq!(counts[name] > 100, is_remembered, "{way:?}: {name} {}", counts[name]);
        }
        assert_eq!(counts["compared"] > 100, way.contains(&("RSX_VOTES", "63")));
    }
    runs.into_iter().map(|(out, _)| out).collect()
}

fn same(way: &[(&str, &str)], a: &str, b: &str) {
    for (i, (a, b)) in a.lines().zip(b.lines()).enumerate() {
        assert_eq!(a, b, "line {}, {way:?}", i + 1);
    }
    assert_eq!(a.len(), b.len());
}

#[test]
fn without_the_feature_nothing_has_changed() {
    for (way, out) in WAYS.iter().zip(all_ways("before")) {
        same(way, &out, include_str!("before.txt"));
    }
}

#[test]
fn with_the_feature_all_ways_are_the_same() {
    let all = all_ways("after");
    for (way, out) in WAYS.iter().zip(&all) {
        same(way, out, &all[0]);
    }
    // and it is not the same as without
    assert_ne!(all[0], include_str!("before.txt"));
}
