// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! What only shows when the blocks are read one after the other: no transaction twice, no blockhash too old, addresses behind lookups, balances of payers.
use crate::{
    accounts::Accounts,
    block::{Facts, REC, digest, walk},
    bytes::{Key, R, b58, u32_at, u64_at},
    tx::{Programs, Tx},
};
use serde_json::json;
use std::collections::{HashMap, HashSet};

const LOADERS: [&str; 4] = [
    "BPFLoaderUpgradeab1e11111111111111111111111",
    "BPFLoader2111111111111111111111111111111111",
    "BPFLoader1111111111111111111111111111111111",
    "LoaderV411111111111111111111111111111111111",
];

const UNKNOWN: u64 = u64::MAX;
/// A blockhash may be this many blocks old.
const MAX_AGE: u64 = 150;

#[derive(Default, Debug)]
pub struct Stats {
    pub lookups_that_fit: u64,
    pub lookups_not_resolved: u64,
    pub balances_that_fit: u64,
    pub nonces: u64,
    pub tables_made: u64,
    pub tables_extended: u64,
    pub certificates_that_fit: u64,
    pub votes_for_a_block_left_out: u64,
}
pub struct Ledger<'a> {
    p: &'a Programs,
    accounts: Option<&'a Accounts>,
    /// lamports of an account as far as receipts tell
    known: Vec<u64>,
    tables: HashMap<Key, Option<Vec<Key>>>,
    hashes: HashMap<Key, u64>,
    newest: u64,
    seen: HashSet<u128>,
    incinerator: Option<u32>,
    pub stats: Stats,
    pub not_resolved: Vec<String>,
    /// every transaction that names a loader of programs, as lines of JSON
    pub loaders: Vec<String>,
    loader_ids: Vec<(Key, &'static str)>,
    /// addresses to look for, and every transaction that names one
    pub find: Vec<Key>,
    pub found: Vec<String>,
}
impl<'a> Ledger<'a> {
    /// `queue`: blockhashes that are valid when the hour begins, oldest first.
    pub fn new(p: &'a Programs, accounts: Option<&'a Accounts>, queue: &[Key]) -> Self {
        let known = accounts.map_or(vec![], |a| (0..a.len() as u32).map(|i| if a.why(i) & 64 != 0 { UNKNOWN } else { a.lamports(i) }).collect());
        Self {
            p,
            accounts,
            known,
            tables: HashMap::new(),
            hashes: queue.iter().enumerate().map(|(i, h)| (*h, i as u64)).collect(),
            newest: queue.len() as u64 - 1,
            seen: HashSet::new(),
            incinerator: accounts.and_then(|a| a.find(&crate::bytes::unb58("1nc1nerator11111111111111111111111111111111"))),
            stats: Stats::default(),
            not_resolved: vec![],
            loaders: vec![],
            find: vec![],
            found: vec![],
            loader_ids: LOADERS.iter().map(|k| (crate::bytes::unb58(k), *k)).collect(),
        }
    }
    pub fn block(&mut self, slot: u64, blockhash: &Key, f: &Facts, recs: &[u8], bad: &mut Vec<String>) {
        let mut i = 0;
        for (a, b) in &f.batches {
            let r = walk(
                &f.body[*a..*b],
                |t| {
                    if let Some(r) = recs.get(REC * i..REC * i + REC) {
                        if let Err(e) = self.transaction(&t, r, slot, i) {
                            bad.push(format!("slot {slot}: transaction {i}: {e}"));
                        }
                    }
                    i += 1;
                    Ok(())
                },
                |_, _, _| Ok(()),
            );
            if r.is_err() {
                break; // reported when the block was read alone
            }
        }
        self.newest += 1;
        self.hashes.insert(*blockhash, self.newest);
        // the bank empties this account behind the last transaction
        if let Some(i) = self.incinerator {
            self.known[i as usize] = UNKNOWN;
        }
    }
    fn table(&mut self, k: &Key) -> Option<&mut Vec<Key>> {
        if !self.tables.contains_key(k) {
            let a = self.accounts?;
            let t = a.find(k).filter(|i| a.row(*i)[93] == 1 && a.row(*i)[32..64] == self.p.tables).map(|i| a.head(i, usize::MAX));
            let t = t.filter(|d| d.len() >= 56 && u32_at(d, 0) == 1).map(|d| d[56..].chunks_exact(32).map(|x| x.try_into().unwrap()).collect());
            self.tables.insert(*k, t);
        }
        self.tables.get_mut(k).unwrap().as_mut()
    }
    fn transaction(&mut self, t: &Tx, r: &[u8], slot: u64, at: usize) -> R<()> {
        if !self.seen.insert(u128::from_le_bytes(t.signatures[..16].try_into().unwrap())) {
            return Err("this transaction was there before".into());
        }
        match self.hashes.get(t.blockhash) {
            Some(h) if self.newest - h <= MAX_AGE => {}
            _ if t.nonce(self.p) => self.stats.nonces += 1,
            Some(h) => return Err(format!("its blockhash is {} blocks old", self.newest - h)),
            None => return Err("its blockhash is not known".into()),
        }
        let Some(a) = self.accounts else { return Ok(()) };
        let failed = r[0] != 0;
        // addresses behind the lookups, in the order of the receipt: all writable ones first
        let mut loaded: [Vec<Key>; 2] = [vec![], vec![]];
        let mut resolved = true;
        for l in &t.look {
            match a.find(l.table) {
                Some(i) if a.why(i) & 2 != 0 => {}
                _ => return Err(format!("lookup table {} is not on the list", b58(l.table))),
            }
            let table = self.table(l.table);
            for (side, list) in [l.writable, l.readonly].into_iter().enumerate() {
                for i in list {
                    match table.as_ref().and_then(|t| t.get(*i as usize)) {
                        Some(k) => loaded[side].push(*k),
                        None => resolved = false,
                    }
                }
            }
        }
        if !t.look.is_empty() {
            if resolved {
                let mut b = vec![];
                for side in &loaded {
                    b.extend((side.len() as u32).to_le_bytes());
                    side.iter().for_each(|k| b.extend(k));
                }
                if digest(&b) != r[64..72] {
                    return Err("loaded addresses are not those of its tables".into());
                }
                self.stats.lookups_that_fit += 1;
            } else {
                self.stats.lookups_not_resolved += 1;
                self.not_resolved.push(format!("{slot}/{at}"));
            }
        }
        self.note_loaders(t, &loaded, resolved, r, slot, at);
        for k in &self.find {
            let side = |l: &[Key], w: &str| l.iter().any(|x| x == k).then(|| w.to_string());
            let place = t.keys.iter().position(|x| *x == k).map(|i| format!("key {i}{}", if t.writable(i) { " writable" } else { "" }));
            let called = t.ix.iter().any(|x| t.keys[x.program] == k);
            let table = t.look.iter().any(|l| l.table == k).then(|| "table".to_string());
            if let Some(how) = place.or_else(|| side(&loaded[0], "loaded writable")).or_else(|| side(&loaded[1], "loaded")).or(table) {
                let inner = if r[48..56] == digest(&[]) { "" } else { ", has inner instructions" };
                self.found.push(format!("{} {slot}/{at} {how}{}{}{inner}", b58(k), if called { " called" } else { "" }, if failed { " failed" } else { "" }));
            }
        }
        let place = |k: &Key| a.find(k).filter(|i| a.why(*i) & 1 != 0).ok_or_else(|| format!("{} is not on the list", b58(k)));
        let fixed = t.keys.iter().map(|k| place(k)).collect::<R<Vec<u32>>>()?;
        let writable = loaded[0].iter().map(place).collect::<R<Vec<u32>>>()?;
        loaded[1].iter().try_for_each(|k| place(k).map(|_| ()))?;
        // the payer: known balance, less the fee, plus what a simple transaction moves
        let payer = fixed[0] as usize;
        let tracked = a.why(fixed[0]) & 64 == 0;
        let (fee, after) = (u64_at(r, 16) as i128, u64_at(r, 24));
        let moved = if failed {
            Some(0)
        } else if t.simple(self.p) {
            t.payer_delta(self.p)
        } else {
            None
        };
        let mut wrong = None;
        if let (true, Some(m)) = (tracked && self.known[payer] != UNKNOWN, moved) {
            let want = self.known[payer] as i128 - fee + m;
            if want == after as i128 {
                self.stats.balances_that_fit += 1;
            } else {
                wrong = Some(format!("the payer {} has {after} lamports, should have {want}", b58(t.keys[0])));
            }
        }
        if tracked {
            self.known[payer] = after;
        }
        if !failed {
            if !resolved {
                self.known.fill(UNKNOWN);
            }
            for (i, k) in fixed.iter().enumerate().skip(1) {
                if t.writable(i) {
                    self.known[*k as usize] = UNKNOWN;
                }
            }
            for k in writable {
                self.known[k as usize] = UNKNOWN;
            }
            for x in &t.ix {
                if *t.keys[x.program] == self.p.tables && x.data.len() >= 4 {
                    self.change_table(t, x.accounts, x.data);
                }
            }
        }
        wrong.map_or(Ok(()), Err)
    }
    fn note_loaders(&mut self, t: &Tx, loaded: &[Vec<Key>; 2], resolved: bool, r: &[u8], slot: u64, at: usize) {
        let all = || t.keys.iter().copied().chain(loaded.iter().flatten());
        if resolved && !all().any(|k| self.loader_ids.iter().any(|l| l.0 == *k)) {
            return;
        }
        let name = |i: u8| all().nth(i as usize).map(|k| b58(k));
        let outer: Vec<_> =
            t.ix.iter()
                .filter_map(|x| {
                    let l = self.loader_ids.iter().find(|l| l.0 == *t.keys[x.program])?;
                    Some(json!({"loader": l.1, "tag": x.data.get(..4).map(|_| u32_at(x.data, 0)), "accounts": x.accounts.iter().take(8).map(|i| name(*i)).collect::<Vec<_>>()}))
                })
                .collect();
        let cpi = r[48..56] != digest(&[]);
        self.loaders.push(json!({"slot": slot, "index": at, "failed": r[0] != 0, "resolved": resolved, "has_inner": cpi, "outer": outer}).to_string());
    }
    /// Lookup tables that are made or extended by an instruction of the transaction itself. Those changed from inside a program are not seen here.
    fn change_table(&mut self, t: &Tx, accounts: &[u8], data: &[u8]) {
        let Some(k) = accounts.first().and_then(|i| t.keys.get(*i as usize)) else { return };
        match u32_at(data, 0) {
            0 => {
                self.stats.tables_made += 1;
                self.tables.insert(**k, Some(vec![]));
            }
            2 if data.len() >= 12 => {
                let n = u64_at(data, 4) as usize;
                self.stats.tables_extended += 1;
                if let Some(v) = self.table(k) {
                    v.extend(data[12..].chunks_exact(32).take(n).map(|x| -> Key { x.try_into().unwrap() }));
                }
            }
            _ => {}
        }
    }
}
