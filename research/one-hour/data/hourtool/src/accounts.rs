// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! The list of the accounts that an hour can touch, and the file with their states.
use crate::{
    scan::{META, merge, read_want},
    uses::{self, CREDITED, Key, KeyMap, MINT, NAMED, TABLE},
};
use curve25519_dalek::edwards::CompressedEdwardsY;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufWriter, Write},
    path::Path,
};

/// Reasons in accounts.idx: 1 named by a transaction, 2 lookup table, 4 ProgramData of an address of the list, 8 fixed (sysvars, loaders, ...), 16 feature,
/// 32 vote account of the epoch, 64 credited by a block or able to be, 128 mint that only a receipt names.
const PROGRAM_DATA: u32 = 4;
const LOADER: &str = "BPFLoaderUpgradeab1e11111111111111111111111";
pub const ROW: usize = 104;

/// Address of the ProgramData account of a program of the upgradeable loader.
fn program_data(program: &Key, loader: &Key) -> Key {
    for bump in (0..=255u8).rev() {
        let h: Key = Sha256::new().chain_update(program).chain_update([bump]).chain_update(loader).chain_update(b"ProgramDerivedAddress").finalize().into();
        if CompressedEdwardsY(h).decompress().is_none() {
            return h;
        }
    }
    panic!("no address");
}
/// want USES FIXED OUT: rows of 36 bytes (address, reasons), sorted. FIXED is json {address: reasons}.
/// Whether an address is a program is not known yet, so the ProgramData address of every named account is on the list; what does not exist is dropped later.
pub fn want(a: &[String]) {
    let mut list: KeyMap<u32> = Default::default();
    let used = fs::read(&a[0]).unwrap();
    for r in used.chunks_exact(uses::ROW) {
        let (k, t) = uses::row(r);
        *list.entry(k).or_default() |= t.flags & (NAMED | TABLE | CREDITED | MINT);
    }
    let named = list.len();
    let fixed: BTreeMap<String, u32> = serde_json::from_slice(&fs::read(&a[1]).unwrap()).unwrap();
    for (k, f) in &fixed {
        *list.entry(bs58::decode(k).into_vec().unwrap().try_into().unwrap()).or_default() |= f;
    }
    let loader: Key = bs58::decode(LOADER).into_vec().unwrap().try_into().unwrap();
    let keys: Vec<Key> = list.keys().copied().collect();
    let made: Vec<Key> = std::thread::scope(|s| {
        let hands: Vec<_> = keys.chunks(keys.len().div_ceil(6)).map(|c| s.spawn(move || c.iter().map(|k| program_data(k, &loader)).collect::<Vec<_>>())).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    for k in made {
        *list.entry(k).or_default() |= PROGRAM_DATA;
    }
    let mut rows: Vec<_> = list.into_iter().collect();
    rows.sort_unstable();
    let mut o = Vec::with_capacity(rows.len() * 36);
    for (k, f) in &rows {
        o.extend(k);
        o.extend(f.to_le_bytes());
    }
    crate::write(&a[2], &o);
    println!("{}", json!({"from_blocks":named,"fixed":fixed.len(),"with_program_data":rows.len()}));
}
struct Row<'a>(&'a [u8]);
impl Row<'_> {
    fn u64(&self, i: usize) -> u64 {
        u64::from_le_bytes(self.0[i..i + 8].try_into().unwrap())
    }
    fn lamports(&self) -> u64 {
        self.u64(48)
    }
    fn data(&self) -> &[u8] {
        &self.0[META..META + self.u64(8) as usize]
    }
}
/// accounts OUT WANT USES PARENT LAST PART...: accounts.idx and accounts.bin from the files of the parts, with every check that needs no replay.
pub fn accounts(a: &[String]) {
    let dir = Path::new(&a[0]);
    let want = read_want(&a[1]);
    let used = fs::read(&a[2]).unwrap();
    let parent: u64 = a[3].parse().unwrap();
    let last: u64 = a[4].parse().unwrap();
    let (best, twice) = merge(&a[5..]);
    let mut keys: Vec<(&Key, &u32)> = want.iter().collect();
    keys.sort_unstable();
    let (mut idx, mut data) = (vec![], BufWriter::with_capacity(1 << 20, fs::File::create(dir.join("accounts.bin.part")).unwrap()));
    let (mut at, mut present, mut absent, mut dropped, mut deleted) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut sum = Sha256::new();
    let loader = bs58::decode(LOADER).into_vec().unwrap();
    let mut lack = vec![];
    let (mut programs, mut program_data_bytes, mut largest) = (0u64, 0u64, 0u64);
    // a program that was closed keeps its account and names a ProgramData that is gone: whoever loads it asks for that address, so it stays on the list
    let named: std::collections::HashSet<Key> = keys
        .iter()
        .filter_map(|(k, _)| best.get(*k))
        .map(|x| Row(&x.1))
        .filter(|v| v.lamports() > 0 && v.0[64..96] == loader[..] && v.data().len() == 36 && v.data()[..4] == [2, 0, 0, 0])
        .map(|v| v.data()[4..36].try_into().unwrap())
        .collect();
    for (k, why) in &keys {
        let Some((slot, row)) = best.get(*k).filter(|x| Row(&x.1).lamports() > 0) else {
            deleted += u64::from(best.contains_key(*k));
            if **why == PROGRAM_DATA && !named.contains(*k) {
                dropped += 1;
                continue;
            }
            absent += 1;
            let mut r = [0u8; ROW];
            r[..32].copy_from_slice(*k);
            r[94..96].copy_from_slice(&(**why as u16).to_le_bytes());
            idx.extend(r);
            continue;
        };
        assert!(*slot <= parent);
        let v = Row(row);
        let d = v.data();
        // a program of the upgradeable loader names its ProgramData account itself
        if v.0[64..96] == loader[..] && d.len() == 36 && d[..4] == [2, 0, 0, 0] {
            programs += 1;
            let other: Key = d[4..36].try_into().unwrap();
            match best.get(&other).filter(|x| Row(&x.1).lamports() > 0) {
                Some(x) => program_data_bytes += Row(&x.1).data().len() as u64,
                None => lack.push(json!([crate::b58(*k), crate::b58(&other), want.contains_key(&other)])),
            }
        }
        present += 1;
        largest = largest.max(d.len() as u64);
        let mut r = [0u8; ROW];
        r[..32].copy_from_slice(*k);
        r[32..64].copy_from_slice(&v.0[64..96]);
        r[64..72].copy_from_slice(&v.0[48..56]);
        r[72..80].copy_from_slice(&v.0[56..64]);
        r[80..88].copy_from_slice(&at.to_le_bytes());
        r[88..92].copy_from_slice(&(d.len() as u32).to_le_bytes());
        assert!(v.0[96] <= 1);
        r[92] = v.0[96];
        r[93] = 1;
        r[94..96].copy_from_slice(&(**why as u16).to_le_bytes());
        r[96..104].copy_from_slice(&slot.to_le_bytes());
        idx.extend(r);
        let pad = &[0u8; 7][..(8 - d.len() % 8) % 8];
        for b in [d, pad] {
            data.write_all(b).unwrap();
            sum.update(b);
            at += b.len() as u64;
        }
    }
    data.flush().unwrap();
    fs::rename(dir.join("accounts.bin.part"), dir.join("accounts.bin")).unwrap();
    crate::write(dir.join("accounts.idx").to_str().unwrap(), &idx);
    // the balance before the first use in the blocks must be the one in the state
    let (mut tested, mut wrong) = (0u64, vec![]);
    for r in used.chunks_exact(uses::ROW) {
        let (k, t) = uses::row(r);
        if t.uses == 0 {
            continue;
        }
        let have = best.get(&k).map_or(0, |x| Row(&x.1).lamports());
        tested += 1;
        if have != t.first.2 {
            wrong.push(json!([crate::b58(&k), have, t.first.2, t.first.0, t.first.1, want.get(&k)]));
        }
    }
    let info: Value = json!({"present":present,"absent":absent,"no_program_data":dropped,"without_lamports":deleted,"bytes":at,"largest":largest,"programs":programs,"program_data_bytes":program_data_bytes,
        "program_data_missing":lack,"twice":twice,"first_balances":tested,"first_balances_that_differ":wrong,"last_slot":last,
        "sha256":{"accounts.idx":format!("{:x}",Sha256::digest(&idx)),"accounts.bin":format!("{:x}",sum.finalize())}});
    fs::write(Path::new(&a[1]).with_file_name("accounts.json"), info.to_string()).unwrap();
    let mut short = info.clone();
    for f in ["program_data_missing", "first_balances_that_differ"] {
        let v = short[f].as_array().unwrap().clone();
        short[f] = json!({"number":v.len(),"first":v.iter().take(12).collect::<Vec<_>>()});
    }
    println!("{short}");
}
