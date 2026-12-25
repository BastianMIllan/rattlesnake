// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Lists every transaction of a window whose first instruction advances a nonce account, one line each.
//!   nonces WINDOW OUT.tsv [THREADS]
//! A line: slot, place in the block, record, block time, signature, version, signers, payer, nonce account, nonce authority, age of the blockhash
//! (blocks, or - when it is no blockhash of the last 151 blocks), error variant, index of the failed instruction, fee, units, SOL moved by top-level
//! transfers (lamports), number of them, targets of them, the programs of the other instructions in order, blocks since the nonce was written
//! (or - when that was more than 300 blocks before the window), height of the block.
#[allow(dead_code)]
#[path = "../../../one-hour/data/reread/src/block.rs"]
mod block;
#[allow(dead_code)]
#[path = "../../../one-hour/data/reread/src/bytes.rs"]
mod bytes;
#[allow(dead_code)]
#[path = "../../../one-hour/data/reread/src/tx.rs"]
mod tx;
use block::{REC, ROW};
use bytes::{Key, b58, u32_at, u64_at, unb58};
use std::{collections::HashMap, fmt::Write, os::unix::fs::FileExt, sync::atomic::{AtomicUsize, Ordering::Relaxed}};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, out, threads) = (&a[1], &a[2], a.get(3).map_or(12, |x| x.parse().unwrap()));
    let idx = std::fs::read(format!("{dir}/slots.idx")).unwrap();
    let receipts = std::fs::File::open(format!("{dir}/receipts.bin")).unwrap();
    let blocks = std::fs::File::open(format!("{dir}/blocks.bin")).unwrap();
    let rows: Vec<&[u8]> = idx.chunks_exact(ROW).collect();
    // the hashes that a transaction may name: height of the block that ended with it
    let mut heights: HashMap<Key, u64> = HashMap::new();
    let queue: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{dir}/parent/hashes.json")).unwrap()).unwrap();
    let base = u64_at(rows[0], 72);
    let mut older = 0;
    fn walk(v: &serde_json::Value, f: &mut impl FnMut(&str)) {
        match v {
            serde_json::Value::String(s) => f(s),
            serde_json::Value::Array(x) => x.iter().for_each(|y| walk(y, f)),
            serde_json::Value::Object(x) => x.values().for_each(|y| walk(y, f)),
            _ => {}
        }
    }
    walk(&queue, &mut |s| {
        if (32..=44).contains(&s.len()) {
            heights.insert(unb58(s), base);
            older += 1;
        }
    });
    for r in &rows {
        if u32_at(r, 16) & 1 == 0 {
            heights.insert(r[256..288].try_into().unwrap(), u64_at(r, 72));
        }
    }
    // a nonce that is advanced in a block gets the value SHA-256("DURABLE_NONCE", blockhash of the block before): value -> height of the block that wrote it
    let mut written: HashMap<Key, u64> = HashMap::new();
    let value = |h: &[u8]| bytes::sha(&[b"DURABLE_NONCE", h]);
    let list: Vec<Key> = queue.as_array().unwrap().iter().map(|x| unb58(x["hash"].as_str().unwrap())).collect();
    let newest_first = list[0][..] == rows[0][256..288];
    assert!(newest_first || list[list.len() - 1][..] == rows[0][256..288], "order of hashes.json");
    for (i, h) in list.iter().enumerate() {
        let back = if newest_first { i } else { list.len() - 1 - i } as u64;
        written.insert(value(h), base - back + 1);
    }
    let mut before: Option<&[u8]> = None;
    for r in &rows {
        if u32_at(r, 16) & 1 == 0 {
            if let Some(h) = before {
                written.insert(value(h), u64_at(r, 72));
            }
            before = Some(&r[256..288]);
        }
    }
    let system: Key = [0; 32];
    let next = AtomicUsize::new(1);
    let programs = tx::Programs::new(true);
    let mut parts: Vec<(usize, String, [u64; 16])> = std::thread::scope(|s| {
        let work: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut done = vec![];
                    loop {
                        let i = next.fetch_add(1, Relaxed);
                        if i >= rows.len() {
                            return done;
                        }
                        let r = rows[i];
                        if u32_at(r, 16) & 1 != 0 {
                            continue;
                        }
                        let (at, len, first, count) = (u64_at(r, 24), u64_at(r, 32) as usize, u64_at(r, 40), u32_at(r, 48) as usize);
                        let mut packed = vec![0; len];
                        blocks.read_exact_at(&mut packed, at).unwrap();
                        let raw = block::unpack(r, &packed).unwrap();
                        let mut rec = vec![0; REC * count];
                        receipts.read_exact_at(&mut rec, first * REC as u64).unwrap();
                        let (mut text, mut sums, mut n) = (String::new(), [0u64; 16], 0usize);
                        let parts = u32_at(&raw, 0) as usize;
                        let mut from = (4 + 4 * parts).next_multiple_of(8);
                        for p in 0..parts {
                            let size = u32_at(&raw, 4 + 4 * p) as usize;
                            let b = &raw[from..from + size];
                            from += size;
                            if u64_at(b, 0) == 0 {
                                continue;
                            }
                            block::walk(b, |t| {
                                let k = n;
                                n += 1;
                                sums[0] += 1;
                                let q = &rec[REC * k..REC * k + REC];
                                let checks: u64 = t.ix.iter().filter(|x| programs.signature_checks.contains(t.keys[x.program])).map(|x| x.data.first().copied().unwrap_or(0) as u64).sum();
                                let priority = u64_at(q, 16) - 5_000 * (t.signers as u64 + checks);
                                let needs = t.nonce(&programs) && !heights.contains_key(t.blockhash);
                                for (at, x) in [(3, (t.version == Some(1)) as u64), (4, t.ix.iter().any(|x| *t.keys[x.program] == programs.vote) as u64), (5, priority), (6, (q[0] != 0) as u64 * u32_at(q, 32) as u64)] {
                                    sums[at] += x;
                                    if needs {
                                        sums[at + 5] += x;
                                    }
                                }
                                if t.ix.iter().skip(1).any(|x| *t.keys[x.program] == system && x.data.len() >= 4 && u32_at(x.data, 0) == 4) {
                                    sums[1] += 1;
                                }
                                if !t.nonce(&programs) {
                                    return Ok(());
                                }
                                sums[2] += 1;
                                let x = &t.ix[0];
                                let key = |n: usize| x.accounts.get(n).and_then(|i| t.keys.get(*i as usize)).map_or("-".into(), |k| b58(&k[..]));
                                let since = written.get(t.blockhash).map_or("-".into(), |h| (u64_at(r, 72) as i64 - *h as i64).to_string());
                                let age = heights.get(t.blockhash).map_or("-".into(), |h| (u64_at(r, 72) as i64 - *h as i64).to_string());
                                let (e, at) = if q[0] == 0 { ("-".into(), "-".into()) } else { let (e, at) = tx::error(q)?; (e.to_string(), at.map_or("-".into(), |x| x.to_string())) };
                                let (mut moved, mut many, mut to) = (0u128, 0, vec![]);
                                let mut names = vec![];
                                for y in &t.ix[1..] {
                                    let p = t.keys[y.program];
                                    if *p == system && y.data.len() >= 12 && u32_at(y.data, 0) == 2 {
                                        moved += u64_at(y.data, 4) as u128;
                                        many += 1;
                                        to.push(y.accounts.get(1).and_then(|i| t.keys.get(*i as usize)).map_or("lookup".into(), |k| b58(&k[..])));
                                        names.push("transfer".into());
                                    } else if *p == system {
                                        names.push(format!("system:{}", if y.data.len() >= 4 { u32_at(y.data, 0) } else { 999 }));
                                    } else {
                                        names.push(format!("{}:{}", b58(p), y.data.first().map_or("-".into(), |d| d.to_string())));
                                    }
                                }
                                writeln!(text, "{}\t{k}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{age}\t{e}\t{at}\t{}\t{}\t{moved}\t{many}\t{}\t{}\t{since}\t{}", u64_at(r, 0), first + k as u64, u64_at(r, 80), b58(&t.signatures[..64]), t.version.map_or("legacy".into(), |v| v.to_string()), t.signers, b58(t.keys[0]), key(0), key(2), u64_at(q, 16), u32_at(q, 32), to.join(","), names.join(","), u64_at(r, 72)).unwrap();
                                Ok(())
                            }, |_, _, _| Ok(())).unwrap();
                        }
                        assert_eq!(n, count, "slot {}", u64_at(r, 0));
                        done.push((i, text, sums));
                    }
                })
            })
            .collect();
        work.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    parts.sort_by_key(|p| p.0);
    let mut sums = [0u64; 16];
    let mut file = String::new();
    for (_, t, s) in &parts {
        file.push_str(t);
        (0..16).for_each(|i| sums[i] += s[i]);
    }
    std::fs::write(out, &file).unwrap();
    println!("{dir}: {} blocks, {} transactions, {} advance a nonce first, {} advance one later; {older} older hashes known; {} bytes", parts.len(), sums[0], sums[2], sums[1], file.len());
    let names = ["in the format v1", "that call the vote program", "lamports of priority fees", "compute units of failed transactions"];
    for (i, n) in names.iter().enumerate() {
        println!("  {n}: {} in all, {} with a needed nonce", sums[3 + i], sums[8 + i]);
    }
}
