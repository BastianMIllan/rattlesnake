// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! The accounts of a window once more against the pieces that the pass over the snapshot left behind: of every account the newest state, and none left out.
//! The snapshot holds several states of many accounts; the one in the account file of the highest slot counts, and one without lamports means that the account is gone.
use crate::{
    accounts::{Accounts, ROW},
    bytes::{Key, b58, u32_at, u64_at},
};
use std::collections::{HashMap, HashSet};

/// An account as stored: write version, length of the data, address, lamports, rent epoch, owner, executable, padding, hash; the data follow.
const HEAD: usize = 136;

/// part-I.bin: slot of the account file, length, account as stored; again and again.
fn rows(b: &[u8]) -> Vec<(u64, &[u8])> {
    let (mut at, mut out) = (0, vec![]);
    while at < b.len() {
        let n = u32_at(b, at + 8) as usize;
        let row = &b[at + 12..at + 12 + n];
        assert_eq!(u64_at(row, 8) as usize, n - HEAD, "length of an account at {at}");
        out.push((u64_at(b, at), row));
        at += 12 + n;
    }
    out
}
/// `want`: the list that the pass looked for (address, reasons: 36 bytes). It is only needed if the pieces belong to a longer window, which has more accounts.
pub fn check(dir: &str, pieces: &str, parts: usize, want: Option<String>) -> Vec<String> {
    let want: Option<HashSet<Key>> = want.map(|f| std::fs::read(f).expect("list").chunks(36).map(|r| r[..32].try_into().unwrap()).collect());
    let a = Accounts::open(dir).expect("accounts of the window");
    let part = |p: usize| std::fs::read(format!("{pieces}/part-{p}.bin")).unwrap_or_else(|e| panic!("part {p}: {e}"));
    let mut bad = vec![];
    let mut newest: HashMap<Key, (u64, usize, usize)> = HashMap::new();
    let (mut kept, mut old, mut gone, mut equal) = (0u64, 0u64, 0u64, 0u64);
    for p in 0..parts {
        for (i, (slot, row)) in rows(&part(p)).into_iter().enumerate() {
            kept += 1;
            let k: Key = row[16..48].try_into().unwrap();
            match newest.get(&k) {
                Some(o) if o.0 == slot => bad.push(format!("{}: two states in slot {slot}", b58(&k))),
                Some(o) if o.0 > slot => old += 1,
                o => {
                    old += u64::from(o.is_some());
                    newest.insert(k, (slot, p, i));
                }
            }
        }
    }
    let mut found = vec![false; a.len()];
    for p in 0..parts {
        for (i, (slot, row)) in rows(&part(p)).into_iter().enumerate() {
            let k: Key = row[16..48].try_into().unwrap();
            if newest[&k] != (slot, p, i) {
                continue;
            }
            let lamports = u64_at(row, 48);
            let j = a.find(&k);
            if lamports == 0 {
                gone += 1;
                if j.is_some_and(|j| a.row(j)[93] != 0) {
                    bad.push(format!("{}: gone in the snapshot, present in the window", b58(&k)));
                }
                continue;
            }
            let Some(j) = j else {
                if want.as_ref().is_none_or(|w| w.contains(&k)) {
                    bad.push(format!("{}: in the snapshot, not on the list", b58(&k)));
                }
                continue;
            };
            found[j as usize] = true;
            let r: &[u8; ROW] = a.row(j).try_into().unwrap();
            let same = [
                ("present", r[93] == 1),
                ("owner", r[32..64] == row[64..96]),
                ("lamports", u64_at(r, 64) == lamports),
                ("rent epoch", u64_at(r, 72) == u64_at(row, 56)),
                ("executable", r[92] == row[96]),
                ("slot", u64_at(r, 96) == slot),
                ("data", u32_at(r, 88) as usize == row.len() - HEAD && r[93] == 1 && a.head(j, usize::MAX) == row[HEAD..]),
            ];
            let not: Vec<_> = same.iter().filter(|x| !x.1).map(|x| x.0).collect();
            if not.is_empty() { equal += 1 } else { bad.push(format!("{}: not as in the snapshot: {}", b58(&k), not.join(", "))) }
        }
    }
    let lost = (0..a.len()).filter(|j| a.row(*j as u32)[93] == 1 && !found[*j]);
    bad.extend(lost.map(|j| format!("{}: present in the window, not in the snapshot", b58(&a.row(j as u32)[..32]))));
    println!("states kept {kept}, of them older ones {old}, accounts gone {gone}, equal {equal}, different {}", bad.len());
    bad
}
