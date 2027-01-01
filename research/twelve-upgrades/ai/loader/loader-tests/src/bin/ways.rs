// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Runs scenarios in one way of this engine, see `loader_tests::ways`: the switches of a way count for a whole process.
//!
//!     ways WAY PART/PARTS [MASK..]   one line for each scenario and each set of features: name, set, hash of everything that is recorded
//!     ways WAY epochs                the chain turns the features on, in every order: one line for each order
//!     ways WAY show NAME MASK        what is recorded

use loader_tests::{
    chain::{Format, Switch, run},
    scenarios,
    ways::{self, Way},
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let way = Way::of(&args[0]);
    way.begin();
    let all = scenarios::all();
    if args[1] == "show" {
        let s = all.iter().find(|s| s.name == args[2]).expect("no such scenario");
        println!("touches {}", s.touches);
        print!("{}", run(s, Switch::Mask(args[3].parse().unwrap()), way.plain()).text());
        return;
    }
    if args[1] == "epochs" {
        let s = scenarios::days();
        for epochs in [[2, 3, 4], [2, 4, 3], [3, 2, 4], [3, 4, 2], [4, 2, 3], [4, 3, 2], [3, 3, 3], [0, 0, 0], [9, 9, 9]] {
            println!("{epochs:?}\t{}", run(&s, Switch::Epochs(epochs.map(Some)), way.plain()).digest());
        }
        return;
    }
    let (part, parts) = args[1].split_once('/').expect("PART/PARTS");
    let (part, parts): (usize, usize) = (part.parse().unwrap(), parts.parse().unwrap());
    let masks: Vec<u8> = if args.len() > 2 { args[2..].iter().map(|m| m.parse().unwrap()).collect() } else { (0..8).collect() };
    for s in all.iter().skip(part).step_by(parts) {
        // the scheduler takes bytes, and no format has room for these
        if way.plain() == Way::Stream && s.blocks.iter().flatten().any(|tx| tx.format == Format::Raw) {
            continue;
        }
        for mask in &masks {
            println!("{}\t{mask}\t{}", s.name, run(s, Switch::Mask(*mask), way.plain()).digest());
        }
    }
    println!("engine\t{}", ways::report());
}
