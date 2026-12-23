// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! accounts.idx and accounts.bin: form, order, and whether the state is the one of the parent slot.
use crate::bytes::{Key, R, b58, hex, u16_at, u32_at, u64_at, unb58};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::File,
    hash::{BuildHasherDefault, Hasher},
    os::unix::fs::FileExt,
};

pub const ROW: usize = 104;
pub const LOADER: &str = "BPFLoaderUpgradeab1e11111111111111111111111";

/// Addresses are evenly spread except for hand-made beginnings, so bytes from the middle will do.
#[derive(Default)]
pub struct Middle(u64);
impl Hasher for Middle {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        if b.len() == 32 {
            self.0 = (u64_at(b, 8) ^ u64_at(b, 20).rotate_left(17)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
    }
    fn write_usize(&mut self, _: usize) {}
}
pub struct Accounts {
    idx: Vec<u8>,
    data: File,
    place: HashMap<Key, u32, BuildHasherDefault<Middle>>,
}
impl Accounts {
    pub fn open(dir: &str) -> Option<Self> {
        let idx = std::fs::read(format!("{dir}/accounts.idx")).ok()?;
        let data = File::open(format!("{dir}/accounts.bin")).ok()?;
        let mut place = HashMap::with_capacity_and_hasher(idx.len() / ROW, Default::default());
        for (i, r) in idx.chunks_exact(ROW).enumerate() {
            place.insert(r[..32].try_into().unwrap(), i as u32);
        }
        Some(Self { idx, data, place })
    }
    pub fn len(&self) -> usize {
        self.idx.len() / ROW
    }
    pub fn find(&self, k: &Key) -> Option<u32> {
        self.place.get(k).copied()
    }
    pub fn row(&self, i: u32) -> &[u8] {
        &self.idx[ROW * i as usize..ROW * (i as usize + 1)]
    }
    pub fn lamports(&self, i: u32) -> u64 {
        u64_at(self.row(i), 64)
    }
    pub fn why(&self, i: u32) -> u16 {
        u16_at(self.row(i), 94)
    }
    /// The first bytes of the data, at most `n`.
    pub fn head(&self, i: u32, n: usize) -> Vec<u8> {
        let r = self.row(i);
        let mut b = vec![0; n.min(u32_at(r, 88) as usize)];
        self.data.read_exact_at(&mut b, u64_at(r, 80)).expect("accounts.bin");
        b
    }
    pub fn data(&self, k: &str) -> R<Vec<u8>> {
        let i = self.find(&unb58(k)).ok_or_else(|| format!("{k} is not on the list"))?;
        if self.row(i)[93] != 1 { Err(format!("{k} is absent")) } else { Ok(self.head(i, usize::MAX)) }
    }
    /// Form of both files. Returns counts and the SHA-256 of accounts.bin.
    pub fn check(&self, parent: u64, parent_of_parent: (u64, Key), last_hash: &Key, bad: &mut Vec<String>) -> (Counts, String) {
        let mut n = Counts::default();
        if self.idx.len() % ROW != 0 {
            bad.push("accounts.idx: length".into());
        }
        let size = self.data.metadata().unwrap().len();
        let loader = unb58(LOADER);
        let mut at = 0u64;
        let mut gaps = vec![]; // zeros between the accounts
        let mut before: Option<&[u8]> = None;
        for i in 0..self.len() as u32 {
            let r = self.row(i);
            let who = || b58(&r[..32]);
            if before.is_some_and(|b| b >= &r[..32]) {
                bad.push(format!("accounts.idx: {} is not behind the address before it", who()));
            }
            before = Some(&r[..32]);
            let why = u16_at(r, 94);
            if why == 0 || why > 255 {
                bad.push(format!("{}: reason {why}", who()));
            }
            if r[93] == 0 {
                n.absent += 1;
                if r[32..93].iter().chain(&r[96..104]).any(|x| *x != 0) {
                    bad.push(format!("{}: absent, but its row is not empty", who()));
                }
                continue;
            }
            let (lamports, place, len, slot) = (u64_at(r, 64), u64_at(r, 80), u32_at(r, 88) as u64, u64_at(r, 96));
            if r[93] != 1 || r[92] > 1 || lamports == 0 || place != at || len > 10 << 20 || slot > parent || slot == 0 {
                bad.push(format!("{}: flags {} {}, {lamports} lamports, place {place} (should be {at}), {len} bytes, slot {slot}", who(), r[92], r[93]));
                at = place;
            }
            n.present += 1;
            at += len;
            if at % 8 != 0 {
                gaps.push((at, 8 - at % 8));
                at += 8 - at % 8;
            }
            if r[32..64] == loader && place + len <= size {
                let d = self.head(i, 45);
                if len == 36 && d[..4] == [2, 0, 0, 0] {
                    n.programs += 1;
                    let other: Key = d[4..36].try_into().unwrap();
                    match self.find(&other) {
                        None => bad.push(format!("{}: its ProgramData {} is not on the list", who(), b58(&other))),
                        Some(j) if self.why(j) & 4 == 0 => bad.push(format!("{}: its ProgramData {} is not marked", who(), b58(&other))),
                        Some(j) if self.row(j)[93] == 0 => n.closed += 1,
                        Some(j) => {
                            let e = self.head(j, 45);
                            if self.row(j)[32..64] != loader || e.len() < 45 || e[..4] != [3, 0, 0, 0] {
                                bad.push(format!("{}: {} is no ProgramData", who(), b58(&other)));
                            }
                        }
                    }
                }
            }
        }
        if at != size {
            bad.push(format!("accounts.bin has {size} bytes, the list ends at {at}"));
        }
        n.bytes = size;
        // one pass over the data: checksum, and nothing but zeros between the accounts
        let (mut h, mut buf, mut from, mut g) = (Sha256::new(), vec![0u8; 8 << 20], 0u64, 0usize);
        while from < size {
            let k = (size - from).min(buf.len() as u64) as usize;
            self.data.read_exact_at(&mut buf[..k], from).unwrap();
            h.update(&buf[..k]);
            while g < gaps.len() && gaps[g].0 < from + k as u64 {
                let (a, z) = gaps[g];
                let i = (a - from) as usize;
                if buf[i..(i + z as usize).min(k)].iter().any(|x| *x != 0) {
                    bad.push(format!("accounts.bin: byte {a} should be zero"));
                }
                g += 1;
            }
            from += k as u64;
        }
        if let Err(e) = self.sysvars(parent, parent_of_parent, last_hash) {
            bad.push(e);
        }
        (n, hex(&h.finalize()))
    }
    /// The sysvars say which slot the state belongs to.
    fn sysvars(&self, parent: u64, before: (u64, Key), last_hash: &Key) -> R<()> {
        let clock = self.data("SysvarC1ock11111111111111111111111111111111")?;
        if (u64_at(&clock, 0), u64_at(&clock, 16)) != (parent, parent / 432_000) {
            return Err(format!("clock of slot {}", u64_at(&clock, 0)));
        }
        let hashes = self.data("SysvarS1otHashes111111111111111111111111111")?;
        if (u64_at(&hashes, 8), &hashes[16..48]) != (before.0, &before.1[..]) {
            return Err(format!("slot hashes begin with slot {}", u64_at(&hashes, 8)));
        }
        let history = self.data("SysvarS1otHistory11111111111111111111111111")?;
        if u64_at(&history, history.len() - 8) != parent + 1 {
            return Err(format!("slot history ends at {}", u64_at(&history, history.len() - 8)));
        }
        let recent = self.data("SysvarRecentB1ockHashes11111111111111111111")?;
        if recent.len() < 40 || recent[8..40] != last_hash[..] {
            return Err("recent blockhashes do not begin with the blockhash of the parent".into());
        }
        Ok(())
    }
}
#[derive(Default, Debug)]
pub struct Counts {
    pub present: u64,
    pub absent: u64,
    pub bytes: u64,
    pub programs: u64,
    /// programs whose ProgramData does not exist: they were closed before the hour
    pub closed: u64,
}
