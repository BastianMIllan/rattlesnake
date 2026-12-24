// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Transactions and instructions as bytes, and small random programs.

use {solana_keypair::Keypair, solana_pubkey::Pubkey, solana_signer::Signer};

pub type Key = [u8; 32];

#[derive(Clone, Copy)]
pub struct Meta {
    pub key: Key,
    pub signer: bool,
    pub writable: bool,
}
/// writable, signer
pub fn w(key: Key) -> Meta {
    Meta { key, signer: false, writable: true }
}
pub fn ws(key: Key) -> Meta {
    Meta { key, signer: true, writable: true }
}
pub fn r(key: Key) -> Meta {
    Meta { key, signer: false, writable: false }
}
pub fn rs(key: Key) -> Meta {
    Meta { key, signer: true, writable: false }
}

#[derive(Clone)]
pub struct Ix {
    pub program: Key,
    pub metas: Vec<Meta>,
    pub data: Vec<u8>,
}

fn short(out: &mut Vec<u8>, mut n: usize) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        out.push(if n == 0 { byte } else { byte | 0x80 });
        if n == 0 {
            return;
        }
    }
}

pub fn id(text: &str) -> Key {
    text.parse::<Pubkey>().expect("an address").to_bytes()
}
pub fn text(key: &Key) -> String {
    bs58::encode(key).into_string()
}

/// The bytes of a signed transaction and its first signature. `table`: address and content of a lookup table; then it is a transaction of version 0.
pub fn transaction(payer: &Keypair, others: &[&Keypair], ixs: &[Ix], blockhash: &Key, table: Option<(&Key, &[Key])>) -> (Vec<u8>, String) {
    let first = payer.pubkey().to_bytes();
    let mut keys: Vec<Meta> = vec![ws(first)];
    let mut add = |m: Meta| match keys.iter_mut().find(|k| k.key == m.key) {
        Some(k) => {
            k.signer |= m.signer;
            k.writable |= m.writable;
        }
        None => keys.push(m),
    };
    for ix in ixs {
        ix.metas.iter().for_each(|m| add(*m));
    }
    for ix in ixs {
        add(r(ix.program));
    }
    let mut looked_up: [Vec<(u8, Key)>; 2] = [vec![], vec![]];
    if let Some((_, content)) = table {
        keys.retain(|k| {
            let place = content.iter().position(|c| *c == k.key);
            let stays = k.signer || ixs.iter().any(|ix| ix.program == k.key) || place.is_none();
            if !stays {
                looked_up[usize::from(!k.writable)].push((place.unwrap() as u8, k.key));
            }
            stays
        });
    }
    // the payer first, then the usual four groups
    keys[1..].sort_by_key(|k| (!k.signer, !k.writable));
    let signers: Vec<Key> = keys.iter().filter(|k| k.signer).map(|k| k.key).collect();
    let mut m = Vec::with_capacity(400);
    if table.is_some() {
        m.push(0x80);
    }
    m.push(signers.len() as u8);
    m.push(keys.iter().filter(|k| k.signer && !k.writable).count() as u8);
    m.push(keys.iter().filter(|k| !k.signer && !k.writable).count() as u8);
    short(&mut m, keys.len());
    keys.iter().for_each(|k| m.extend_from_slice(&k.key));
    m.extend_from_slice(blockhash);
    let all: Vec<Key> = keys.iter().map(|k| k.key).chain(looked_up.iter().flatten().map(|(_, k)| *k)).collect();
    let index = |key: &Key| all.iter().position(|k| k == key).unwrap() as u8;
    short(&mut m, ixs.len());
    for ix in ixs {
        m.push(index(&ix.program));
        short(&mut m, ix.metas.len());
        ix.metas.iter().for_each(|x| m.push(index(&x.key)));
        short(&mut m, ix.data.len());
        m.extend_from_slice(&ix.data);
    }
    if let Some((address, _)) = table {
        let used = !looked_up.iter().all(|l| l.is_empty());
        short(&mut m, usize::from(used));
        if used {
            m.extend_from_slice(address);
            for list in &looked_up {
                short(&mut m, list.len());
                list.iter().for_each(|(place, _)| m.push(*place));
            }
        }
    }
    let mut out = Vec::with_capacity(m.len() + 65 * signers.len());
    short(&mut out, signers.len());
    let mut name = String::new();
    for s in &signers {
        let key = std::iter::once(payer).chain(others.iter().copied()).find(|k| k.pubkey().to_bytes() == *s).expect("a key for every signer");
        let signature = key.sign_message(&m);
        if name.is_empty() {
            name = bs58::encode(signature.as_ref()).into_string();
        }
        out.extend_from_slice(signature.as_ref());
    }
    out.extend_from_slice(&m);
    (out, name)
}

/// Random numbers that a seed repeats (SplitMix64).
pub struct Random(pub u64);
impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The number of a system call: MurmurHash3 (32 bits) of its name.
fn murmur(name: &str) -> i32 {
    let (bytes, mut h) = (name.as_bytes(), 0u32);
    let mix = |mut k: u32| {
        k = k.wrapping_mul(0xcc9e_2d51);
        k.rotate_left(15).wrapping_mul(0x1b87_3593)
    };
    let mut blocks = bytes.chunks_exact(4);
    for b in &mut blocks {
        h ^= mix(u32::from_le_bytes(b.try_into().unwrap()));
        h = h.rotate_left(13).wrapping_mul(5).wrapping_add(0xe654_6b64);
    }
    let rest = blocks.remainder();
    if !rest.is_empty() {
        h ^= mix(rest.iter().rev().fold(0, |k, b| k << 8 | u32::from(*b)));
    }
    h ^= bytes.len() as u32;
    h = (h ^ (h >> 16)).wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    (h ^ (h >> 16)) as i32
}

/// A program of SBPF version 3 as a file. It has one account with 64 bytes: it reads its first 16 bytes, the call's 8 bytes of data and the clock, computes with them in a loop of `size` random
/// instructions (`turns` times), and writes two numbers and a counter back. No two of these programs do the same.
pub fn random_program(random: &mut Random, size: usize, turns: i32) -> Vec<u8> {
    const STATE: i16 = 8 + 88; // the data of the first account in the input
    let mut code: Vec<u8> = vec![];
    let mut put = |op: u8, dst: u8, src: u8, off: i16, imm: i32| {
        code.extend_from_slice(&[op, src << 4 | dst]);
        code.extend_from_slice(&off.to_le_bytes());
        code.extend_from_slice(&imm.to_le_bytes());
    };
    // r6: the input, r7: the call's data
    put(0xbf, 6, 1, 0, 0);
    put(0x79, 7, 2, 0, 0);
    // the clock onto the stack: slot, start of the epoch, epoch, next epoch, time
    put(0xbf, 1, 10, 0, 0);
    put(0x07, 1, 0, 0, -64);
    put(0x85, 0, 0, 0, murmur("sol_get_clock_sysvar"));
    put(0x79, 0, 10, -64, 0);
    put(0x79, 1, 10, -32, 0);
    put(0x79, 2, 6, STATE, 0);
    put(0x79, 3, 6, STATE + 8, 0);
    put(0xbf, 4, 7, 0, 0);
    put(0xb7, 5, 0, 0, random.next() as i32);
    put(0x7b, 10, 4, -8, 0);
    put(0x7b, 10, 2, -16, 0);
    put(0xb7, 8, 0, 0, turns);
    let mut left = size;
    let mut skip = 0; // instructions that a jump may still leave out
    while left > 0 {
        left -= 1;
        let (d, s, n) = (random.below(6) as u8, random.below(6) as u8, random.next() as i32);
        match random.below(14) {
            0 if left > 8 && skip == 0 => {
                // a jump over the next one to four instructions, by comparison of two registers or with a number, 64 or 32 bits
                skip = 1 + random.below(4) as i16;
                let kind = [0x1d, 0x2d, 0x3d, 0xad, 0xbd, 0x5d, 0x6d, 0x7d, 0xcd, 0xdd][random.below(10)];
                let class = if random.below(3) == 0 { 0x01 } else { 0x00 }; // 5 is a jump of 64 bits, 6 of 32
                if random.below(2) == 0 { put(kind + class, d, s, skip, 0) } else { put(kind + class - 8, d, 0, skip, n) }
                skip += 1;
            }
            1 => put(0x7b, 10, d, -8 * (1 + random.below(6) as i16), 0),
            2 => put(0x79, d, 10, -8 * (1 + random.below(2) as i16), 0),
            3 => {
                let bits = random.below(2);
                let op = [0x67, 0x77, 0xc7][random.below(3)] - if bits == 0 { 3 } else { 0 };
                put(op, d, 0, 0, random.below(if bits == 0 { 32 } else { 64 }) as i32);
            }
            4 => put([0x37, 0x97, 0x34, 0x94][random.below(4)], d, 0, 0, n | 1),
            5 | 6 => put([0x04, 0x14, 0x24, 0x44, 0x54, 0xa4, 0xb4][random.below(7)] + 8 * (random.below(2) as u8), d, s, 0, 0),
            7 | 8 => put([0x07, 0x17, 0x27, 0x47, 0x57, 0xa7][random.below(6)], d, 0, 0, n),
            9 => put([0x87, 0x84][random.below(2)], d, 0, 0, 0),
            _ => put([0x0f, 0x1f, 0x2f, 0x4f, 0x5f, 0xaf, 0xbf][random.below(7)], d, s, 0, 0),
        }
        skip = (skip - 1).max(0);
    }
    // a place to land for a jump at the end
    for _ in 0..5 {
        put(0x07, 0, 0, 0, 1);
    }
    let back = -(code.len() as i32 / 8 - 14 + 2) as i16;
    let mut put = |op: u8, dst: u8, src: u8, off: i16, imm: i32| {
        code.extend_from_slice(&[op, src << 4 | dst]);
        code.extend_from_slice(&off.to_le_bytes());
        code.extend_from_slice(&imm.to_le_bytes());
    };
    put(0x07, 8, 0, 0, -1);
    put(0x55, 8, 0, back, 0);
    for other in [1, 3, 5] {
        put(0xaf, 0, other, 0, 0);
    }
    put(0x0f, 2, 4, 0, 0);
    put(0x7b, 6, 0, STATE, 0);
    put(0x7b, 6, 2, STATE + 8, 0);
    put(0x79, 1, 6, STATE + 16, 0);
    put(0x07, 1, 0, 0, 1);
    put(0x7b, 6, 1, STATE + 16, 0);
    // one call in 16 fails
    put(0x57, 7, 0, 0, 15);
    put(0xb7, 0, 0, 0, 0);
    put(0x55, 7, 0, 1, 0);
    put(0xb7, 0, 0, 0, 7);
    put(0x95, 0, 0, 0, 0);

    let mut file: Vec<u8> = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let start = 1u64 << 32;
    file.extend_from_slice(&3u16.to_le_bytes());
    file.extend_from_slice(&247u16.to_le_bytes());
    file.extend_from_slice(&1u32.to_le_bytes());
    file.extend_from_slice(&start.to_le_bytes());
    file.extend_from_slice(&64u64.to_le_bytes());
    file.extend_from_slice(&0u64.to_le_bytes());
    file.extend_from_slice(&3u32.to_le_bytes()); // SBPF version 3
    for n in [64u16, 56, 1, 64, 0, 0] {
        file.extend_from_slice(&n.to_le_bytes());
    }
    file.extend_from_slice(&1u32.to_le_bytes());
    file.extend_from_slice(&1u32.to_le_bytes());
    for n in [120, start, start, code.len() as u64, code.len() as u64, 8] {
        file.extend_from_slice(&n.to_le_bytes());
    }
    file.extend_from_slice(&code);
    file
}
