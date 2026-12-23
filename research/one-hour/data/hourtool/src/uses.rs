// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Which accounts the blocks use, why, and what the receipts say about their lamports: the balance before the first use, and whether every later
//! "before" is the "after" of the use before it.
use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
};

pub type Key = [u8; 32];
pub const NAMED: u32 = 1;
pub const TABLE: u32 = 2;
pub const CREDITED: u32 = 64;
pub const MINT: u32 = 128;
pub const INVOKED: u32 = 256;
pub const LOADED: u32 = 512;
/// place of something that happens after the last transaction of a block
pub const END: u32 = u32::MAX;

#[derive(Default)]
pub struct KeyHasher(u64);
impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        for c in b.chunks(8) {
            let mut x = [0u8; 8];
            x[..c.len()].copy_from_slice(c);
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(x)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
        self.0 ^= self.0 >> 32;
    }
    fn write_usize(&mut self, _: usize) {}
}
pub type KeyMap<V> = HashMap<Key, V, BuildHasherDefault<KeyHasher>>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Track {
    pub flags: u32,
    pub uses: u32,
    pub first: (u64, u32, u64),
    pub last: (u64, u32, u64),
}
/// A balance that is not the one that the last use left behind: slot, place, address, expected, found, last use.
pub type Break = (u64, u32, Key, u64, u64, (u64, u32));

#[derive(Default)]
pub struct Uses {
    pub map: KeyMap<Track>,
    pub breaks: Vec<Break>,
}
impl Uses {
    /// a key without a balance (lookup table, mint)
    pub fn mark(&mut self, k: Key, flag: u32) {
        self.map.entry(k).or_insert(Track { flags: 0, uses: 0, first: (0, 0, 0), last: (0, 0, 0) }).flags |= flag;
    }
    pub fn used(&mut self, k: Key, flag: u32, slot: u64, at: u32, pre: u64, post: u64) {
        let t = self.map.entry(k).or_insert(Track { flags: 0, uses: 0, first: (0, 0, 0), last: (0, 0, 0) });
        t.flags |= flag;
        if t.uses == 0 {
            t.first = (slot, at, pre);
        } else if t.last.2 != pre {
            self.breaks.push((slot, at, k, t.last.2, pre, (t.last.0, t.last.1)));
        }
        t.uses += 1;
        t.last = (slot, at, post);
    }
    /// Puts the uses of a later piece behind these.
    pub fn append(&mut self, k: Key, n: Track) {
        let Some(t) = self.map.get_mut(&k) else {
            self.map.insert(k, n);
            return;
        };
        t.flags |= n.flags;
        if n.uses == 0 {
            return;
        }
        if t.uses == 0 {
            t.first = n.first;
        } else if t.last.2 != n.first.2 {
            self.breaks.push((n.first.0, n.first.1, k, t.last.2, n.first.2, (t.last.0, t.last.1)));
        }
        t.uses += n.uses;
        t.last = n.last;
    }
    pub fn bytes(&self) -> Vec<u8> {
        let mut rows: Vec<_> = self.map.iter().collect();
        rows.sort_unstable_by_key(|x| *x.0);
        let mut o = Vec::with_capacity(rows.len() * ROW);
        for (k, t) in rows {
            o.extend(k);
            o.extend(t.flags.to_le_bytes());
            o.extend(t.uses.to_le_bytes());
            o.extend(t.first.0.to_le_bytes());
            o.extend(t.first.1.to_le_bytes());
            o.extend(t.last.1.to_le_bytes());
            o.extend(t.first.2.to_le_bytes());
            o.extend(t.last.0.to_le_bytes());
            o.extend(t.last.2.to_le_bytes());
        }
        o
    }
}
/// Row of a file of uses: address, flags, uses, slot and place of the first use, place of the last, balance before, slot of the last, balance after.
pub const ROW: usize = 80;
pub fn row(b: &[u8]) -> (Key, Track) {
    let w = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
    let d = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    (b[..32].try_into().unwrap(), Track { flags: w(32), uses: w(36), first: (d(40), w(48), d(56)), last: (d(64), w(52), d(72)) })
}
