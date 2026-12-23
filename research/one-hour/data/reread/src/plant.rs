// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Small copies of a window with one error in each, to see that the reader notices. Everything that follows from the changed bytes (lengths, places, sums of
//! the row) is made consistent again, so that only the check that is meant can find it.
use crate::{
    accounts::{self, Accounts},
    block::{REC, ROW, components, unpack},
    bytes::{Cur, Key, u32_at, u64_at, unb58},
    check::{Options, check},
    tx::{self, Programs},
};
use std::{collections::BTreeSet, fs, os::unix::fs::FileExt, path::Path};

#[derive(Clone)]
struct Block {
    row: Vec<u8>,
    parts: Vec<Vec<u8>>,
    recs: Vec<u8>,
}
#[derive(Clone)]
struct Window {
    parent: Vec<u8>,
    blocks: Vec<Block>,
    idx: Vec<u8>,
}
/// A transaction inside a block: part, first and last byte there, place of the number of transactions of its entry, number in the entry.
struct Place {
    part: usize,
    from: usize,
    to: usize,
    count_at: usize,
    in_entry: usize,
}
fn put(b: &mut [u8], at: usize, v: &[u8]) {
    b[at..at + v.len()].copy_from_slice(v);
}
fn places(b: &Block) -> Vec<Place> {
    let mut out = vec![];
    for (part, bytes) in b.parts.iter().enumerate() {
        let mut c = Cur::new(bytes);
        for _ in 0..c.u64().unwrap() {
            c.take(40).unwrap();
            let count_at = c.i;
            for in_entry in 0..c.u64().unwrap() as usize {
                let from = c.i;
                tx::read(&mut c).unwrap();
                out.push(Place { part, from, to: c.i, count_at, in_entry });
            }
        }
    }
    out
}
fn read(dir: &str, n: usize) -> Window {
    let slots = fs::read(format!("{dir}/slots.idx")).unwrap();
    let (blocks, recs) = (fs::File::open(format!("{dir}/blocks.bin")).unwrap(), fs::File::open(format!("{dir}/receipts.bin")).unwrap());
    let at = |f: &fs::File, from: u64, len: usize| {
        let mut b = vec![0; len];
        f.read_exact_at(&mut b, from).unwrap();
        b
    };
    let blocks = slots[ROW..]
        .chunks_exact(ROW)
        .take(n)
        .map(|r| {
            let body = unpack(r, &at(&blocks, u64_at(r, 24), u64_at(r, 32) as usize)).unwrap();
            let parts = components(&body).unwrap().into_iter().map(|(a, b)| body[a..b].to_vec()).collect();
            Block { row: r.to_vec(), parts, recs: at(&recs, REC as u64 * u64_at(r, 40), REC * u32_at(r, 48) as usize) }
        })
        .collect();
    Window { parent: slots[..ROW].to_vec(), blocks, idx: fs::read(format!("{dir}/accounts.idx")).unwrap() }
}
/// Lengths, places and sums of the rows follow from what is there.
fn settle(w: &mut Window) -> (Vec<u8>, Vec<u8>) {
    let (mut blocks, mut recs) = (vec![], vec![]);
    for b in &mut w.blocks {
        let mut body = (b.parts.len() as u32).to_le_bytes().to_vec();
        b.parts.iter().for_each(|p| body.extend((p.len() as u32).to_le_bytes()));
        body.resize(body.len().next_multiple_of(8), 0);
        b.parts.iter().for_each(|p| body.extend(p));
        let packed = zstd::bulk::compress(&body, 3).unwrap();
        let n = b.recs.len() / REC;
        let r = &mut b.row;
        put(r, 20, &(b.parts.len() as u32).to_le_bytes());
        put(r, 24, &(blocks.len() as u64).to_le_bytes());
        put(r, 32, &(packed.len() as u64).to_le_bytes());
        put(r, 40, &((recs.len() / REC) as u64).to_le_bytes());
        put(r, 48, &(n as u32).to_le_bytes());
        put(r, 56, &(b.recs.chunks_exact(REC).filter(|x| x[0] != 0).count() as u32).to_le_bytes());
        put(r, 64, &b.recs.chunks_exact(REC).map(|x| u32_at(x, 32) as u64).sum::<u64>().to_le_bytes());
        put(r, 296, &(body.len() as u64).to_le_bytes());
        blocks.extend(packed);
        blocks.resize(blocks.len().next_multiple_of(8), 0);
        recs.extend(&b.recs);
    }
    (blocks, recs)
}
fn write(w: &Window, blocks: &[u8], recs: &[u8], from: &str, to: &str, data: Option<&[u8]>) {
    let _ = fs::create_dir_all(to);
    let slots: Vec<u8> = w.parent.iter().chain(w.blocks.iter().flat_map(|b| b.row.iter())).copied().collect();
    for (name, b) in [("slots.idx", &slots[..]), ("blocks.bin", blocks), ("receipts.bin", recs), ("accounts.idx", &w.idx)] {
        fs::write(format!("{to}/{name}"), b).unwrap();
    }
    let _ = fs::remove_file(format!("{to}/accounts.bin"));
    match data {
        Some(b) => fs::write(format!("{to}/accounts.bin"), b).unwrap(),
        None => fs::hard_link(format!("{from}/accounts.bin"), format!("{to}/accounts.bin")).unwrap(),
    }
    let parent = Path::new(to).join("parent");
    let _ = fs::remove_file(&parent);
    std::os::unix::fs::symlink(fs::canonicalize(format!("{from}/parent")).unwrap(), parent).unwrap();
}
/// A window of the first `n` blocks with the accounts that they need.
pub fn cut(from: &str, to: &str, n: usize) {
    let mut w = read(from, n);
    let a = Accounts::open(from).expect("accounts");
    let tables = unb58("AddressLookupTab1e1111111111111111111111111");
    let mut keep: BTreeSet<u32> = (0..a.len() as u32).filter(|i| a.why(*i) & (8 | 16 | 32 | 64) != 0).collect();
    for b in &w.blocks {
        for p in places(b) {
            let t = tx::read(&mut Cur::new(&b.parts[p.part][p.from..p.to])).unwrap();
            keep.extend(t.keys.iter().map(|k| a.find(k).unwrap()));
            for l in &t.look {
                let i = a.find(l.table).unwrap();
                keep.insert(i);
                if a.row(i)[93] == 1 && a.row(i)[32..64] == tables {
                    let d = a.head(i, usize::MAX);
                    for x in l.writable.iter().chain(l.readonly) {
                        if let Some(k) = d.get(56 + 32 * *x as usize..88 + 32 * *x as usize) {
                            keep.insert(a.find(k.try_into().unwrap()).unwrap());
                        }
                    }
                }
            }
        }
    }
    let loader = unb58(accounts::LOADER);
    for i in keep.clone() {
        if a.row(i)[93] == 1 && a.row(i)[32..64] == loader && u32_at(a.row(i), 88) == 36 {
            let k: Key = a.head(i, 36)[4..36].try_into().unwrap();
            keep.extend(a.find(&k));
        }
    }
    let (mut idx, mut data) = (vec![], vec![]);
    for i in &keep {
        let mut r = a.row(*i).to_vec();
        if r[93] == 1 {
            put(&mut r, 80, &(data.len() as u64).to_le_bytes());
            data.extend(a.head(*i, usize::MAX));
            data.resize(data.len().next_multiple_of(8), 0);
        }
        idx.extend(r);
    }
    w.idx = idx;
    let (blocks, recs) = settle(&mut w);
    write(&w, &blocks, &recs, from, to, Some(&data));
    println!("{n} blocks, {} accounts, {} MB of account data", keep.len(), data.len() >> 20);
}
/// Name of the error, and words that the report must contain.
const KINDS: &[(&str, &str)] = &[
    ("a bit in the data of an instruction", "signature"),
    ("a bit in a signature", "hash chain breaks"),
    ("two transactions of an entry in the other order", "hash chain breaks"),
    ("a transaction and its receipt left out", "hash chain breaks"),
    ("one hash more in an entry", "hash chain breaks"),
    ("the tick left out", "ticks"),
    ("two blocks in the other order", "parent slot"),
    ("a block left out, the others numbered anew", "block height"),
    ("two receipts in the other order", "transaction"),
    ("a receipt left out", "without a receipt"),
    ("one lamport more fee", "its bytes demand"),
    ("one unit more in a simple receipt", "receipt of a simple transaction"),
    ("more units than the limit", "limit"),
    ("digest of a log", "receipt of a simple transaction"),
    ("digest of the loaded addresses", "loaded addresses are not"),
    ("balance of a payer", "should have"),
    ("an error in an instruction that does not exist", "error in instruction"),
    ("bank hash in the row", "bank hash in the footer"),
    ("bank hash in the footer", "bank hash in the footer"),
    ("block id in the row", "block id of the parent"),
    ("the border between two components moved by a byte", "left over"),
    ("time in the row", "time in the footer"),
    ("leader in the row", "leader in the row"),
    ("blockhash in the row of the parent", "blockhash is not the newest"),
    ("sum of the units in the row", "sum of the units"),
    ("number of the first transaction", "first transaction"),
    ("unpacked length", "unpacked length"),
    ("a byte between two blocks", "bytes behind the block"),
    ("an account left out", "is not on the list"),
    ("two accounts in the other order", "is not behind"),
    ("one lamport more in the state of a payer", "should have"),
    ("an address in a lookup table", "loaded addresses are not"),
    ("the clock of another slot", "clock of slot"),
    ("a byte between two accounts", "should be zero"),
    ("number of components in the row", "components"),
    ("a receipt that says it did not run", "did not run"),
];
pub fn selftest(small: &str, tmp: &str) -> bool {
    let o = Options { threads: 6, signatures: 1, sums: false, quiet: true, loaders: None, find: vec![] };
    let (bad, report) = check(small, &o);
    println!("the window itself: {} problems, {}", bad.len(), report["totals"]);
    if !bad.is_empty() {
        bad.iter().take(10).for_each(|b| println!("   {b}"));
        return false;
    }
    let whole = read(small, usize::MAX);
    let a = Accounts::open(small).unwrap();
    let p = Programs::new(report["vote_program_is_ordinary"] == true);
    let data = fs::read(format!("{small}/accounts.bin")).unwrap();
    // a block that has every kind of transaction that is changed below
    let mid = (1..whole.blocks.len().saturating_sub(1))
        .find(|m| {
            let b = &whole.blocks[*m];
            let list = places(b);
            let any = |f: &dyn Fn(usize, &tx::Tx, &[u8]) -> bool| {
                list.iter().enumerate().any(|(i, q)| f(i, &tx::read(&mut Cur::new(&b.parts[q.part][q.from..q.to])).unwrap(), &b.recs[REC * i..REC * i + REC]))
            };
            list.len() > 5
                && any(&|i, _, _| i > 0 && list[i].in_entry > 0)
                && any(&|_, t, r| r[0] == 0 && t.simple(&p))
                && any(&|_, t, _| !t.look.is_empty())
                && any(&|_, _, r| r[0] >= 9 && r[1] == 8)
                && any(&|_, t, _| t.fee_and_limit(&p).unwrap().1 < 1_400_000)
        })
        .expect("no block of this window has all kinds of transactions; take a larger piece");
    let mut all = true;
    for (k, (name, words)) in KINDS.iter().enumerate() {
        let mut w = whole.clone();
        let mut d = None;
        let list = places(&w.blocks[mid]);
        let view = |i: usize| tx::read(&mut Cur::new(&whole.blocks[mid].parts[list[i].part][list[i].from..list[i].to])).unwrap();
        let rec = |i: usize| &whole.blocks[mid].recs[REC * i..REC * i + REC];
        let find = |f: &dyn Fn(usize) -> bool| (0..list.len()).find(|i| f(*i)).expect("a transaction of this kind");
        let simple = |i: usize| rec(i)[0] == 0 && view(i).simple(&p);
        let tables = |i: usize| !view(i).look.is_empty();
        // a payer whose balance the reader can follow: failed, and nobody touched the account before in the window
        let quiet_payer = || {
            let mut touched: BTreeSet<Key> = BTreeSet::new();
            for (j, b) in whole.blocks.iter().enumerate() {
                for (i, q) in places(b).iter().enumerate() {
                    let t = tx::read(&mut Cur::new(&b.parts[q.part][q.from..q.to])).unwrap();
                    let place = a.find(t.keys[0]).unwrap();
                    if b.recs[REC * i] != 0 && !touched.contains(t.keys[0]) && a.why(place) & 64 == 0 && a.row(place)[93] == 1 {
                        return (j, i, place);
                    }
                    touched.extend(t.keys.iter().map(|k| **k));
                }
            }
            panic!("no such payer")
        };
        let mut after: Vec<(usize, Vec<u8>)> = vec![]; // changes of the finished rows, by place in slots.idx
        let mut gap = false;
        let b = &mut w.blocks[mid];
        let swap = |v: &mut Vec<u8>, a: (usize, usize), b: (usize, usize)| {
            let (x, y, z) = (v[a.0..a.1].to_vec(), v[a.1..b.0].to_vec(), v[b.0..b.1].to_vec());
            let end = v.split_off(b.1);
            v.truncate(a.0);
            for s in [z, y, x, end] {
                v.extend(s);
            }
        };
        match k {
            0 => {
                let i = find(&|i| view(i).ix.last().unwrap().data.len() > 8);
                let t = view(i);
                let at = t.ix.last().unwrap().data.as_ptr() as usize - whole.blocks[mid].parts[list[i].part].as_ptr() as usize;
                b.parts[list[i].part][at + t.ix.last().unwrap().data.len() - 1] ^= 1;
            }
            1 => {
                let t = view(3);
                let at = t.signatures.as_ptr() as usize - whole.blocks[mid].parts[list[3].part].as_ptr() as usize;
                b.parts[list[3].part][at + 40] ^= 1;
            }
            2 => {
                let i = find(&|i| i > 0 && list[i].in_entry > 0);
                swap(&mut b.parts[list[i].part], (list[i - 1].from, list[i - 1].to), (list[i].from, list[i].to));
                swap(&mut b.recs, (REC * (i - 1), REC * i), (REC * i, REC * (i + 1)));
            }
            3 => {
                let i = find(&|i| i > 0 && list[i].in_entry > 0);
                let part = &mut b.parts[list[i].part];
                let n = u64_at(part, list[i].count_at) - 1;
                put(part, list[i].count_at, &n.to_le_bytes());
                let signers = view(i).signers as u32;
                part.drain(list[i].from..list[i].to);
                b.recs.drain(REC * i..REC * (i + 1));
                let n = u32_at(&b.row, 60) - signers;
                put(&mut b.row, 60, &n.to_le_bytes());
            }
            4 => {
                let at = list[5].count_at - 40;
                let n = u64_at(&b.parts[list[5].part], at) + 1;
                put(&mut b.parts[list[5].part], at, &n.to_le_bytes());
            }
            5 => {
                b.parts.pop();
                let n = u32_at(&b.row, 52) - 1;
                put(&mut b.row, 52, &n.to_le_bytes());
                let last = b.parts.len();
                // header, batches, footer, last batch: the last batch with transactions takes the place of the tick
                b.parts.swap(last - 1, last - 2);
            }
            6 => w.blocks.swap(mid, mid + 1),
            7 => {
                w.blocks.remove(mid);
                for (i, b) in w.blocks.iter_mut().enumerate().skip(mid) {
                    let s = u64_at(&whole.parent, 0) + 1 + i as u64;
                    put(&mut b.row, 0, &s.to_le_bytes());
                    put(&mut b.row, 8, &(s - 1).to_le_bytes());
                }
            }
            8 => {
                let i = find(&|i| i > 0 && u64_at(rec(i), 16) != u64_at(rec(i - 1), 16));
                swap(&mut b.recs, (REC * (i - 1), REC * i), (REC * i, REC * (i + 1)));
            }
            9 => b.recs.truncate(b.recs.len() - REC),
            10 => {
                let n = u64_at(&b.recs, 16) + 1;
                put(&mut b.recs, 16, &n.to_le_bytes());
            }
            11 => {
                let i = find(&simple);
                let n = u32_at(rec(i), 32) + 1;
                put(&mut b.recs, REC * i + 32, &n.to_le_bytes());
            }
            12 => {
                let i = find(&|i| view(i).fee_and_limit(&p).unwrap().1 < 1_400_000);
                let n = view(i).fee_and_limit(&p).unwrap().1 as u32 + 1;
                put(&mut b.recs, REC * i + 32, &n.to_le_bytes());
            }
            13 => b.recs[REC * find(&simple) + 40] ^= 1,
            14 => b.recs[REC * find(&tables) + 64] ^= 1,
            15 => {
                let (j, i, _) = quiet_payer();
                let r = &mut w.blocks[j].recs;
                let n = u64_at(r, REC * i + 24) + 1;
                put(r, REC * i + 24, &n.to_le_bytes());
            }
            16 => {
                let i = find(&|i| rec(i)[0] >= 9 && rec(i)[1] == 8);
                b.recs[REC * i + 5] = view(i).ix.len() as u8;
            }
            17 => b.row[230] ^= 1,
            18 => {
                let n = b.parts.len() - 2;
                b.parts[n][20] ^= 1;
            }
            19 => b.row[170] ^= 1,
            20 => {
                let x = b.parts[2].remove(0);
                b.parts[1].push(x);
            }
            21 => {
                let n = u64_at(&b.row, 80) + 1;
                put(&mut b.row, 80, &n.to_le_bytes());
            }
            22 => b.row[88] ^= 1,
            23 => w.parent[260] ^= 1,
            24 => after.push((ROW * (mid + 1) + 64, 1u64.to_le_bytes().to_vec())),
            25 => after.push((ROW * (mid + 1) + 40, 7u64.to_le_bytes().to_vec())),
            26 => after.push((ROW * (mid + 1) + 296, 4096u64.to_le_bytes().to_vec())),
            27 => gap = true,
            28 => {
                // its data stays in the file, only the row goes: the address is looked for before anything else
                let t = view(2);
                let i = a.find(t.keys[0]).unwrap() as usize;
                w.idx.drain(accounts::ROW * i..accounts::ROW * (i + 1));
            }
            29 => {
                let (x, y) = (accounts::ROW * 10, accounts::ROW * 11);
                swap(&mut w.idx, (x, y), (y, y + accounts::ROW));
            }
            30 => {
                let (_, _, place) = quiet_payer();
                let at = accounts::ROW * place as usize + 64;
                let n = u64_at(&w.idx, at) + 1;
                put(&mut w.idx, at, &n.to_le_bytes());
            }
            31 => {
                let i = find(&tables);
                let t = view(i);
                let l = &t.look[0];
                let x = *l.writable.first().or(l.readonly.first()).unwrap() as usize;
                let mut n = data.clone();
                n[u64_at(a.row(a.find(l.table).unwrap()), 80) as usize + 56 + 32 * x] ^= 1;
                d = Some(n);
            }
            32 => {
                let mut n = data.clone();
                n[u64_at(a.row(a.find(&unb58("SysvarC1ock11111111111111111111111111111111")).unwrap()), 80) as usize] ^= 1;
                d = Some(n);
            }
            33 => {
                let i = (0..a.len() as u32).find(|i| a.row(*i)[93] == 1 && u32_at(a.row(*i), 88) % 8 != 0).unwrap();
                let mut n = data.clone();
                n[u64_at(a.row(i), 80) as usize + u32_at(a.row(i), 88) as usize] = 1;
                d = Some(n);
            }
            34 => after.push((ROW * (mid + 1) + 20, (b.parts.len() as u32 + 1).to_le_bytes().to_vec())),
            35 => b.recs[REC * find(&|i| rec(i)[0] == 0) + 36] |= 6,
            _ => unreachable!(),
        }
        let (mut blocks, recs) = settle(&mut w);
        if gap {
            let b = w.blocks.iter().find(|b| u64_at(&b.row, 32) % 8 != 0).unwrap();
            blocks[(u64_at(&b.row, 24) + u64_at(&b.row, 32)) as usize] = 1;
        }
        write(&w, &blocks, &recs, small, tmp, d.as_deref());
        if !after.is_empty() {
            let f = fs::OpenOptions::new().write(true).open(format!("{tmp}/slots.idx")).unwrap();
            after.iter().for_each(|(at, v)| f.write_all_at(v, *at as u64).unwrap());
        }
        let (bad, _) = check(tmp, &o);
        let hit = bad.iter().find(|b| b.contains(words));
        all &= hit.is_some();
        println!(
            "{:>2} {:<52} {}",
            k + 1,
            name,
            hit.map_or_else(|| format!("NOT FOUND ({} other problems, first: {:?})", bad.len(), bad.first()), |h| format!("found: {}", &h[..h.len().min(110)]))
        );
    }
    all
}
