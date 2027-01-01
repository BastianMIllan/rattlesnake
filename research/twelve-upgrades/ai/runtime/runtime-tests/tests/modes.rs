// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Runs ../src/main.rs in every way in which this engine runs a program. Each has to agree with the texts of the upgrades, with the engine as it was
//! before (before.txt, features off) and with the plain mode, down to the hash of every bank.

use std::{process::Command, sync::OnceLock};

type Env = &'static [(&'static str, &'static str)];

/// what the modes with short calls between programs have in common: all bits, but not the comparison
const LEAN: Env = &[("RSX_CROSS", "2113519"), ("RS_SETUP", "764"), ("RSX_SYSC", "63")];
const FLAT: Env = &[("RSX_FLAT", "63")];
/// The compilers of this engine without the proof of their code: the checker is not in this repository.
const OWN: Env = &[("RS_OPT", "14335"), ("RS_CHECKED", "0")];
const G2: Env = &[("RS_SHAPE", "65535")];
const LATER: Env = &[("RS_LATER", "2")];
// each test with threads gets processors of its own (this needs 19 of them); the counters of LEAN are only for one thread
const SHORT: Env = &[("RSX_CROSS", "16367")];
const LEFT: Env = &[("SCENES_THREADS", "4"), ("RSX_STREAM_CPUS", "0,2,4,6/8")];
const RIGHT: Env = &[("SCENES_THREADS", "4"), ("RSX_STREAM_CPUS", "10,12,14,16/18")];

/// `ways`: numbers in the last line of the program that must not be 0, so that a mode is not only a name
fn run(envs: &[Env], ways: &[&str]) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_scenes"));
    // switches of whoever started the tests
    for (name, _) in std::env::vars().filter(|(name, _)| name.starts_with("RS") || name.starts_with("SCENES_")) {
        if !name.starts_with("RUST") {
            command.env_remove(name);
        }
    }
    envs.iter().for_each(|env| {
        command.envs(env.iter().copied());
    });
    let done = command.output().unwrap();
    let errors = String::from_utf8_lossy(&done.stderr);
    println!("{errors}");
    assert!(done.status.success(), "{}", done.status);
    let taken = errors.lines().find_map(|l| l.strip_prefix("ways: ")).unwrap();
    for way in ways {
        let n = taken.split_whitespace().find_map(|w| w.strip_prefix(&format!("{way}="))).unwrap();
        assert!(n.parse::<u64>().unwrap() > 0, "{way} in {taken}");
    }
    String::from_utf8(done.stdout).unwrap()
}

fn plain() -> &'static str {
    static PLAIN: OnceLock<String> = OnceLock::new();
    PLAIN.get_or_init(|| run(&[], &[]))
}

/// the first line that is different, instead of a megabyte of text
fn same(got: &str, should: &str) {
    for (i, (a, b)) in got.lines().zip(should.lines()).enumerate() {
        assert_eq!(a, b, "line {}", i + 1);
    }
    assert_eq!(got.lines().count(), should.lines().count());
}

/// with the features off: what the engine did before anything was changed
#[test]
fn before() {
    let off = run(&[&[("SCENES_SETS", "0")]], &[]);
    same(&off, include_str!("before.txt"));
    // and these lines are in the full run
    let mut rest = plain().lines();
    for line in off.lines() {
        assert!(rest.any(|l| l == line), "{line}");
    }
}

macro_rules! modes {
    ($($(#[$doc:meta])* $name:ident: [$($env:expr),*] $($way:literal)*;)*) => {
        $($(#[$doc])* #[test] fn $name() { same(&run(&[$($env),*], &[$($way),*]), plain()); })*
    };
}
modes! {
    again: [];
    simulated: [&[("SCENES_SIMULATE", "1")]];
    small_stack: [&[("SCENES_STACK", "2048")]];
    /// calls between programs without the loader, frames from a pool
    lean: [LEAN] "entered" "called";
    lean_small_stack: [LEAN, &[("SCENES_STACK", "2048")]] "entered" "called";
    lean_simulated: [LEAN, &[("SCENES_SIMULATE", "1")]] "entered" "called";
    /// everything that a call gives back to the pool has to be empty
    lean_empty: [LEAN, &[("RS_CHECK", "1")]] "entered";
    /// every short call is compared with a stock one
    lean_compared: [LEAN, &[("RSX_CROSS", "3162095")]] "entered" "called" "compared";
    /// accounts of a block in one table
    flat: [FLAT] "flat";
    /// the table is compared with the accounts of the bank
    flat_compared: [LEAN, &[("RSX_FLAT", "2097215")]] "flat" "entered";
    flat_lean: [FLAT, LEAN] "flat" "entered";
    /// the compilers of this engine
    own: [OWN];
    own_lean: [OWN, LEAN] "entered";
    g2: [OWN, G2] "code";
    g2_lean: [OWN, G2, LEAN] "code" "entered";
    g2_flat: [OWN, G2, LEAN, FLAT] "code" "entered" "flat";
    /// machine code comes from helpers in the background
    later: [OWN, G2, LEAN, FLAT, LATER] "code" "entered" "flat";
    /// ... and the interpreter, the quick compiler and the good one take turns
    later_mixed: [OWN, G2, LEAN, FLAT, LATER, &[("RS_LATER_MIX", "7")]] "code" "entered" "flat";
    /// several threads
    threads: [FLAT, LEFT] "stream";
    threads_lean: [LEAN, SHORT, FLAT, RIGHT] "stream";
    threads_all: [OWN, G2, LEAN, SHORT, FLAT, LATER, RIGHT] "stream" "code";
}

/// An older compiler of this engine. It has never been able to run these programs with the old copies of the accounts, so only the other chains.
#[test]
fn shape() {
    let got = run(&[OWN, &[("RS_SHAPE", "3"), ("RS_SETUP", "760"), ("SCENES_MAPPED", "1")]], &[]);
    let should: String = plain().lines().filter(|l| !l.starts_with("Copied")).map(|l| format!("{l}\n")).collect();
    same(&got, &should);
}

/// Random delays for the threads and more checks. This is slow, so only without the features and with all of them.
#[test]
fn threads_late() {
    let got = run(&[LEAN, SHORT, FLAT, LEFT, &[("RSX_STREAM", "6"), ("SCENES_SETS", "0,15")]], &["stream"]);
    let plain: std::collections::HashSet<&str> = plain().lines().collect();
    assert!(got.lines().count() > 1000);
    got.lines().for_each(|l| assert!(plain.contains(l), "{l}"));
}
