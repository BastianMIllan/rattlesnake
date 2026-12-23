// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Turns pieces of the public block archive into the compact form of an hour (FORMAT.md).
//!
//!   hourtool chunk RAW RANGES BASE FROM TO OUT      one piece of the archive, slots FROM to TO, to OUT.{rows,blocks,receipts,uses,json}
//!   hourtool assemble DIR CHUNKS P N                all pieces to DIR/{slots.idx,blocks.bin,receipts.bin} and CHUNKS/../uses.bin
//!   hourtool want USES FIXED OUT                    list of the accounts to look for in the snapshot
//!   hourtool scan WANT P OUT                        reads parts of the snapshot archive from pipes (see snap.py)
//!   hourtool accounts DIR WANT USES P LAST PART...  DIR/{accounts.idx,accounts.bin}
mod accounts;
mod block;
mod car;
mod receipt;
mod scan;
mod uses;
use block::{Counts, PACKED, PARENT, ROW, Row, SKIPPED};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use solana_entry::block_component::BlockComponent;
use solana_hash::Hash;
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};
use uses::{Break, Uses};

fn b58(b: &[u8]) -> String {
    bs58::encode(b).into_string()
}
fn write(path: &str, b: &[u8]) {
    let part = format!("{path}.part");
    fs::write(&part, b).unwrap();
    fs::rename(&part, path).unwrap();
}
fn breaks(list: &[Break]) -> Vec<Value> {
    list.iter().map(|b| json!([b.0, b.1, b58(&b.2), b.3, b.4, b.5.0, b.5.1])).collect()
}
/// place and length of the slots BASE, BASE+1, ... in the archive
fn ranges(path: &str) -> Vec<(u64, u32)> {
    fs::read(path).unwrap().chunks_exact(12).map(|r| (u64::from_le_bytes(r[..8].try_into().unwrap()), u32::from_le_bytes(r[8..].try_into().unwrap()))).collect()
}
fn chunk(a: &[String]) {
    let raw = fs::read(&a[0]).unwrap();
    let rows = ranges(&a[1]);
    let num = |i: usize| a[i].parse::<u64>().unwrap();
    let (base, from, to, out) = (num(2), num(3), num(4), &a[5]);
    // the index gives a skipped slot no place
    let start = (from..=to).map(|s| rows[(s - base) as usize]).find(|r| r.1 > 0).map_or(0, |r| r.0);
    let (mut idx, mut blocks, mut records) = (vec![], vec![], vec![]);
    let (mut used, mut n) = (Uses::default(), Counts::default());
    let mut tip: Option<Hash> = None;
    let mut before: Option<(u64, Hash, u64)> = None;
    let mut errors = vec![];
    for s in from..=to {
        let (at, len) = rows[(s - base) as usize];
        if len == 0 {
            let mut r = Row([0; ROW]);
            r.put(0, &s.to_le_bytes());
            r.put(16, &SKIPPED.to_le_bytes());
            idx.extend(r.0);
            continue;
        }
        let piece = &raw[(at - start) as usize..(at - start) as usize + len as usize];
        match block::slot(piece, s, tip, &mut used, &mut n) {
            Err(e) => {
                errors.push(format!("{s}: {e}"));
                tip = None;
                before = None;
            }
            Ok((mut r, packed, recs)) => {
                if let Some((slot, id, height)) = before {
                    if (r.u64(8), r.hash(192), r.u64(72)) != (slot, id, height + 1) {
                        errors.push(format!("{s}: parent {} block id {} height {} do not follow slot {slot}", r.u64(8), r.hash(192), r.u64(72)));
                    }
                }
                before = Some((s, r.hash(160), r.u64(72)));
                tip = Some(r.hash(256));
                r.put(24, &(blocks.len() as u64).to_le_bytes());
                r.put(40, &((records.len() / 72) as u64).to_le_bytes());
                blocks.extend(&packed);
                blocks.resize((blocks.len() + 7) & !7, 0);
                records.extend(recs);
                idx.extend(r.0);
            }
        }
    }
    let info = json!({"from":from,"to":to,"errors":errors,"notes":n.notes,"transactions":n.transactions,"failed":n.failed,"signatures":n.signatures,"units":n.units,
        "entries":n.entries,"logs_cut":n.cut,"split_payloads":n.split,"raw":n.raw,"packed":n.packed,"versions":n.versions,"rewards":n.rewards,"keys":used.map.len(),"breaks":breaks(&used.breaks)});
    if errors.is_empty() {
        write(&format!("{out}.rows"), &idx);
        write(&format!("{out}.blocks"), &blocks);
        write(&format!("{out}.receipts"), &records);
        write(&format!("{out}.uses"), &used.bytes());
        write(&format!("{out}.json"), info.to_string().as_bytes());
    } else {
        println!("{}", json!({"from":from,"errors":errors}));
        std::process::exit(3);
    }
}
struct Out(BufWriter<fs::File>, Sha256, u64);
impl Out {
    fn new(p: &Path) -> Self {
        Self(BufWriter::with_capacity(1 << 20, fs::File::create(p).unwrap()), Sha256::new(), 0)
    }
    fn put(&mut self, b: &[u8]) {
        self.0.write_all(b).unwrap();
        self.1.update(b);
        self.2 += b.len() as u64;
    }
    fn done(mut self) -> (String, u64) {
        self.0.flush().unwrap();
        (format!("{:x}", self.1.finalize()), self.2)
    }
}
/// Puts all pieces together and checks what no single piece could: that they follow each other.
fn assemble(a: &[String]) {
    let (dir, chunks) = (Path::new(&a[0]), Path::new(&a[1]));
    let num = |i: usize| a[i].parse::<u64>().unwrap();
    let (p, n) = (num(2), num(3));
    let text = |x: &str| -> Value { serde_json::from_slice(&fs::read(dir.join(x)).unwrap_or_else(|e| panic!("{x}: {e}"))).unwrap() };
    let parent = text("parent/parent.json");
    let epoch = parent["epoch"].as_u64().unwrap();
    assert_eq!((parent["slot"].as_u64().unwrap(), p / 432_000, (p + n) / 432_000), (p, epoch, epoch));
    let schedule = fs::read(dir.join(format!("parent/schedule-{epoch}.bin"))).unwrap();
    let ranks = text("parent/ranks.json");
    let map = text(&format!("parent/mainnet-rank-map-{epoch}.json"));
    let bls: std::collections::HashMap<&str, u64> = map["entries"].as_array().unwrap().iter().map(|r| (r["vote_pubkey"].as_str().unwrap(), r["rank"].as_u64().unwrap())).collect();
    let mut list: Vec<(u64, u64, String)> = fs::read_dir(chunks)
        .unwrap()
        .filter_map(|f| {
            let f = f.unwrap().path();
            (f.extension()? == "json").then(|| {
                let j: Value = serde_json::from_slice(&fs::read(&f).unwrap()).unwrap();
                (j["from"].as_u64().unwrap(), j["to"].as_u64().unwrap(), f.with_extension("").to_str().unwrap().to_owned())
            })
        })
        .collect();
    list.sort();
    list.retain(|c| c.0 <= p + n);
    assert_eq!(list[0].0, p, "the first piece starts with the parent slot");
    assert!(list.windows(2).all(|w| w[0].1 + 1 == w[1].0), "pieces are missing");
    assert_eq!(list.last().unwrap().1, p + n);
    let (mut idx, mut blocks, mut records) = (Out::new(&dir.join("slots.idx")), Out::new(&dir.join("blocks.bin")), Out::new(&dir.join("receipts.bin")));
    let mut used = Uses::default();
    let mut all_breaks: Vec<Value> = vec![];
    let mut notes: Vec<Value> = vec![];
    let (mut prev, mut tip): (Option<(u64, Hash, u64)>, Hash) = (None, Hash::default());
    let (mut tx, mut failed, mut sigs, mut units, mut entries, mut produced, mut raw) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let mut largest = (0u64, 0u64);
    let mut leaders = std::collections::BTreeSet::new();
    let mut sums = std::collections::BTreeMap::<&str, u64>::new();
    let mut arrays = std::collections::BTreeMap::<&str, Vec<u64>>::new();
    for (k, (from, _, name)) in list.iter().enumerate() {
        let part = |e: &str| fs::read(format!("{name}.{e}")).unwrap();
        let (rows, body, recs, us) = (part("rows"), part("blocks"), part("receipts"), part("uses"));
        let info: Value = serde_json::from_slice(&part("json")).unwrap();
        notes.extend(info["notes"].as_array().unwrap().iter().cloned());
        // the parent slot is there for its hashes only: its transactions are not part of the hour
        let whole = *from > p;
        let mut first = true;
        let share = |v: &Value| if whole { v.as_u64().unwrap() } else { 0 };
        for f in ["logs_cut", "split_payloads"] {
            *sums.entry(f).or_default() += share(&info[f]);
        }
        for f in ["versions", "rewards"] {
            let v = info[f].as_array().unwrap();
            let s = arrays.entry(f).or_insert_with(|| vec![0; v.len()]);
            v.iter().zip(s).for_each(|(a, b)| *b += share(a));
        }
        for (i, r) in rows.chunks_exact(ROW).enumerate() {
            let mut r = Row(r.try_into().unwrap());
            let slot = r.u64(0);
            assert_eq!(slot, from + i as u64);
            if r.u32(16) & SKIPPED != 0 {
                idx.put(&r.0);
                continue;
            }
            if let Some((s, id, height)) = prev {
                assert_eq!((r.u64(8), r.hash(192), r.u64(72)), (s, id, height + 1), "slot {slot} does not follow {s}");
                if std::mem::take(&mut first) {
                    // the first entry of a piece could not be checked there
                    let b = zstd::bulk::decompress(&body[r.u64(24) as usize..(r.u64(24) + r.u64(32)) as usize], r.u64(296) as usize).unwrap();
                    // a block without transactions has only the tick, and that stands behind the footer
                    let e = block::split(&b).into_iter().find_map(|c| match block::component(c).unwrap() {
                        BlockComponent::EntryBatch(e) => Some(e),
                        BlockComponent::BlockMarker(_) => None,
                    });
                    assert!(e.unwrap_or_else(|| panic!("no entries in {slot}"))[0].verify(&tip), "first entry of {slot}");
                }
            } else {
                assert_eq!(slot, p);
                assert_eq!(
                    (r.hash(160).to_string(), r.hash(224).to_string()),
                    (parent["block_id"].as_str().unwrap().into(), parent["bank_hash"].as_str().unwrap().into()),
                    "the parent block does not belong to the snapshot"
                );
                assert_eq!(r.u64(72), parent["block_height"].as_u64().unwrap());
            }
            prev = Some((slot, r.hash(160), r.u64(72)));
            tip = r.hash(256);
            let rank = u16::from_le_bytes(schedule[2 * ((slot % 432_000) / 4) as usize..][..2].try_into().unwrap());
            let v = &ranks[rank as usize];
            assert_eq!(v["rank"], rank);
            let (identity, vote) = (v["identity"].as_str().unwrap(), v["vote"].as_str().unwrap());
            leaders.insert(identity.to_owned());
            r.put(88, &rank.to_le_bytes());
            r.put(90, &(bls[vote] as u16).to_le_bytes());
            for (at, k) in [(96, identity), (128, vote)] {
                r.put(at, &bs58::decode(k).into_vec().unwrap());
            }
            if slot == p {
                assert_eq!(identity, parent["leader"].as_str().unwrap());
                r.put(16, &PARENT.to_le_bytes());
                for at in [24, 32, 40, 296] {
                    r.put(at, &[0; 8]);
                }
                r.put(20, &[0; 4]);
                r.put(48, &[0; 24]);
                idx.put(&r.0);
                continue;
            }
            assert_eq!(r.u32(16), PACKED);
            let (at, len) = (r.u64(24) as usize, r.u64(32) as usize);
            let (first, count) = (r.u64(40) as usize, r.u32(48) as usize);
            r.put(24, &blocks.2.to_le_bytes());
            r.put(40, &(records.2 / 72).to_le_bytes());
            blocks.put(&body[at..at + len]);
            blocks.put(&[0; 7][..(8 - len % 8) % 8]);
            records.put(&recs[72 * first..72 * (first + count)]);
            idx.put(&r.0);
            produced += 1;
            tx += count as u64;
            entries += r.u32(52) as u64;
            failed += r.u32(56) as u64;
            sigs += r.u32(60) as u64;
            units += r.u64(64);
            raw += r.u64(296);
            largest = (largest.0.max(count as u64), largest.1.max(r.u64(296)));
        }
        if whole {
            all_breaks.extend(info["breaks"].as_array().unwrap().iter().cloned());
            for u in us.chunks_exact(uses::ROW) {
                let (key, t) = uses::row(u);
                used.append(key, t);
            }
        } else {
            assert_eq!(k, 0);
            assert_eq!(info["to"], p, "the parent slot has a piece of its own");
        }
    }
    all_breaks.extend(breaks(&used.breaks));
    let files = json!({"slots.idx":idx.done().0,"blocks.bin":blocks.done().0,"receipts.bin":records.done().0});
    fs::write(chunks.join("../uses.bin"), used.bytes()).unwrap();
    fs::write(chunks.join("../breaks.json"), json!(all_breaks).to_string()).unwrap();
    let info = json!({"parent_slot":p,"slots":n,"produced":produced,"skipped":n-produced,"transactions":tx,"failed":failed,"signatures":sigs,"units":units,"entries":entries,
        "bytes_of_blocks":raw,"largest_block":{"transactions":largest.0,"bytes":largest.1},"leaders":leaders.len(),"keys":used.map.len(),"balance_breaks":all_breaks.len(),
        "logs_cut":sums["logs_cut"],"split_payloads":sums["split_payloads"],"transaction_versions":arrays["versions"],"reward_kinds":arrays["rewards"],"notes":notes,"sha256":files});
    fs::write(chunks.join("../blocks.json"), info.to_string()).unwrap();
    println!("{info}");
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("chunk") => chunk(&a[1..]),
        Some("assemble") => assemble(&a[1..]),
        Some("want") => accounts::want(&a[1..]),
        Some("scan") => scan::scan(&a[1..]),
        Some("accounts") => accounts::accounts(&a[1..]),
        _ => panic!("chunk, assemble, want, scan or accounts"),
    }
}
