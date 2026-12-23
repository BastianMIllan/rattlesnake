// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Turns a window of recorded blocks into a ledger folder like that of a validator, so that Agave's own program agave-ledger-tool can replay it.

mod prepare;
/// The reader of the replay program; only a part of it is needed here.
#[allow(dead_code)]
#[path = "../../replay/src/window.rs"]
mod window;

use std::{fs, path::PathBuf, process::exit};

const HELP: &str = "ledger WINDOW OUT --genesis=FILE [--slots=N] [--data-only] [--plant=WHAT:SLOT:N]
  OUT                  a new folder: snapshot-*.tar.zst, rocksdb/, genesis.bin, slots.idx. If a snapshot is there already, it stays
  --genesis=FILE       genesis.bin of mainnet
  --slots=N            only the first N slots of the window
  --data-only          leaves out the packets for error correction, which replay never reads: the block store is half as large
  --plant=WHAT:SLOT:N  an error, to see that it is found. In the block of SLOT: signature transaction entry order tick header certificate clock
                       bankhash (N: which byte of it). Or account: one lamport more on one account before the first block (SLOT and N unused)";

/// Bytes per slot in slots.idx, see ../../data/FORMAT.md. The first row is the slot in front of the window.
const ROW: usize = 384;

fn main() {
    let (mut folders, mut genesis, mut slots, mut data_only, mut plant) = (vec![], None, None, false, None);
    for word in std::env::args().skip(1) {
        match word.strip_prefix("--").map(|w| w.split_once('=').unwrap_or((w, ""))) {
            None => folders.push(PathBuf::from(&word)),
            Some(("genesis", file)) => genesis = Some(PathBuf::from(file)),
            Some(("slots", n)) => slots = Some(n.parse().expect("a number of slots")),
            Some(("data-only", _)) => data_only = true,
            Some(("plant", what)) => {
                let p: Vec<_> = what.split(':').collect();
                let number = |i: usize| p.get(i).map_or(0, |n| n.parse().expect("WHAT:SLOT:N"));
                plant = Some((p[0].to_string(), number(1), number(2) as usize));
            }
            Some((other, _)) => stop(&format!("--{other}?")),
        }
    }
    let [from, to] = &folders[..] else { stop("two folders") };
    let Some(genesis) = genesis else { stop("--genesis=FILE is missing") };

    let window = window::Window::open(from, slots);
    prepare::ledger(&window, to, Some(&genesis), data_only, plant.as_ref());
    // what the chain says about these slots, for verify.py
    let index = fs::read(from.join("slots.idx")).unwrap();
    fs::write(to.join("slots.idx"), &index[..(window.rows.len() + 1) * ROW]).unwrap();
    println!("set by hand:\n{}", prepare::BY_HAND);
}

fn stop(why: &str) -> ! {
    eprintln!("{why}\n{HELP}");
    exit(2);
}
