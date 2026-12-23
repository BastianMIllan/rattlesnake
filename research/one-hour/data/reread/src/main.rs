// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Second reader of an hour of blocks. It takes the files as FORMAT.md describes them and checks everything that can be checked without replaying.
//! It shares no code with the program that wrote the files and none with a validator.
//!
//!   reread check DIR [threads=6] [signatures=1] [sums=1] [loaders=FILE]
//!                                       signatures=N: of every N-th block; sums=0: do not compare with window.json; FILE: every transaction that names a loader
//!   reread find DIR ADDRESS...                           every transaction that names one of the addresses, directly or by a lookup
//!   reread cut DIR TO N                                     a small window: the first N blocks and the accounts that they need
//!   reread selftest SMALL TMP                               plants errors into copies of a small window; each must be found
//!   reread pieces DIR SNAP [parts=128] [want=FILE]          the accounts against the pieces of the pass over the snapshot
mod accounts;
mod block;
mod bytes;
mod check;
mod ledger;
mod pieces;
mod plant;
mod tx;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let number = |k: &str, d: usize| a.iter().find_map(|x| x.strip_prefix(&format!("{k}="))).map_or(d, |v| v.parse().unwrap());
    let ok = match a.first().map(String::as_str) {
        Some("check") => {
            let o = check::Options {
                threads: number("threads", 6),
                signatures: number("signatures", 1),
                sums: number("sums", 1) != 0,
                quiet: false,
                loaders: a.iter().find_map(|x| x.strip_prefix("loaders=")).map(String::from),
                find: vec![],
            };
            let (bad, report) = check::check(&a[1], &o);
            bad.iter().take(60).for_each(|b| println!("PROBLEM {b}"));
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
            println!("{}", if bad.is_empty() { "everything fits" } else { "NOT IN ORDER" });
            bad.is_empty()
        }
        Some("find") => {
            let o = check::Options {
                threads: number("threads", 6),
                signatures: 0,
                sums: false,
                quiet: true,
                loaders: None,
                find: a[2..].iter().filter(|x| !x.contains('=')).cloned().collect(),
            };
            check::check(&a[1], &o);
            true
        }
        Some("cut") => {
            plant::cut(&a[1], &a[2], a[3].parse().unwrap());
            true
        }
        Some("selftest") => plant::selftest(&a[1], &a[2]),
        Some("pieces") => {
            let bad = pieces::check(&a[1], &a[2], number("parts", 128), a.iter().find_map(|x| x.strip_prefix("want=")).map(String::from));
            bad.iter().for_each(|b| println!("PROBLEM {b}"));
            bad.is_empty()
        }
        _ => panic!("check, find, cut, selftest or pieces"),
    };
    std::process::exit(i32::from(!ok));
}
