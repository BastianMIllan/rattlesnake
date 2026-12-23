// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Makes a chain with skipped slots and empty blocks out of recorded blocks that have neither. Nobody has recorded what such a chain does, so stock
//! Agave says it:
//!
//!   madeup shift FROM TO COUNT GAPS EMPTY [OUT]    the first COUNT blocks of the window FROM; GAPS = "20:4,33:1": in front of block 20 four slots
//!                                            are skipped, in front of block 33 one more; EMPTY = "33,51" or "-": blocks that lose all transactions;
//!                                            OUT = "34:7": transaction 7 of block 34 is left out (its payer has no money any more, for example)
//!   replay-hour TO --engine=serial --record=FILE       with stock Agave
//!   madeup fill TO FILE                      puts the bank hashes, leaders and receipts of that run into TO
//!
//! Slot numbers change in slots.idx and in the headers of the blocks, and with them the leaders: who earns the fees is another one. A reward certificate names the slot of its block minus 8 and is signed, so the
//! blocks behind the first gap lose theirs. From the first empty block on every blockhash is a new one: transactions that name an old one of these
//! are taken out, too, and those with a durable nonce, which is made from a blockhash.

use {
    agave_transaction_view::transaction_view::UnsanitizedTransactionView,
    bytes::Bytes,
    sha2::{Digest, Sha256},
    solana_entry::{
        block_component::ParsedBlockComponent,
        block_component_parser::parse,
        entry::{entry_views_to_verification_data, hash_signatures},
    },
    std::{collections::HashSet, fs, os::unix::fs::symlink, path::Path},
};

const ROW: usize = 384;
const RECEIPT: usize = 72;

fn u32_at(b: &[u8], i: usize) -> usize {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as usize
}
fn u64_at(b: &[u8], i: usize) -> usize {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap()) as usize
}
fn put32(b: &mut [u8], i: usize, v: usize) {
    b[i..i + 4].copy_from_slice(&(v as u32).to_le_bytes());
}
fn put64(b: &mut [u8], i: usize, v: usize) {
    b[i..i + 8].copy_from_slice(&(v as u64).to_le_bytes());
}

/// u32 number of parts, u32 length of each, zeros up to a multiple of 8, the parts
fn split(b: &[u8]) -> Vec<Vec<u8>> {
    let n = u32_at(b, 0);
    let mut at = (4 + 4 * n).next_multiple_of(8);
    let mut next = |len| {
        at += len;
        b[at - len..at].to_vec()
    };
    (1..=n).map(|i| next(u32_at(b, 4 * i))).collect()
}
fn join(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut b: Vec<u8> = (parts.len() as u32).to_le_bytes().to_vec();
    parts.iter().for_each(|p| b.extend((p.len() as u32).to_le_bytes()));
    b.resize(b.len().next_multiple_of(8), 0);
    parts.iter().for_each(|p| b.extend(p));
    b
}

/// A marker: 8 zero bytes, u16 1, u8 kind, u16 length of the rest, u8 1, content. (A batch of entries begins with their number.)
const CONTENT: usize = 14;

/// Footer: bank hash, u64 time, u8 length and name of the producer, then three certificates that may be missing (u8 0): finalization, two for rewards.
fn without_rewards(footer: &mut Vec<u8>) {
    assert_eq!(footer[..11], [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0], "a footer");
    let votes = |at: usize| at + 96 + 2 + usize::from(footer[at + 96]) + 256 * usize::from(footer[at + 97]);
    let mut at = CONTENT + 40;
    at += 1 + usize::from(footer[at]);
    at = match footer[at] {
        0 => at + 1,
        _ => {
            let second = votes(at + 1 + 8 + 32);
            if footer[second] == 0 { second + 1 } else { votes(second + 1) }
        }
    };
    footer.truncate(at);
    footer.extend([0, 0]);
    let len = (footer.len() - 13) as u16;
    footer[11..13].copy_from_slice(&len.to_le_bytes());
}

fn sha(parts: &[&[u8]]) -> [u8; 32] {
    parts.iter().fold(Sha256::new(), |h, p| h.chain_update(p)).finalize().into()
}

/// What is left of a block, and the hash of its last entry.
struct Rest {
    last: [u8; 32],
    kept: Vec<bool>,
    entries: usize,
    signatures: usize,
}

/// The first instruction of a transaction with a durable nonce advances this nonce: number 4 of the system program.
fn has_nonce(t: &UnsanitizedTransactionView<Bytes>) -> bool {
    let first = t.instructions_iter().next();
    first.is_some_and(|i| i.data.starts_with(&[4, 0, 0, 0]) && t.static_account_keys()[i.program_id_index as usize].as_ref() == [0; 32])
}

/// Writes a batch of entries again with the transactions that `stays` wants (number in the block, transaction). None: nothing is left.
fn again(batch: &[u8], stays: impl Fn(usize, &UnsanitizedTransactionView<Bytes>) -> bool, rest: &mut Rest) -> Option<Vec<u8>> {
    let ParsedBlockComponent::EntryBatch(entries) = parse(Bytes::copy_from_slice(batch)).unwrap() else { panic!("not a batch of entries") };
    let (mut count, mut out) = (0u64, vec![0; 8]);
    for e in entries {
        let mut left = vec![];
        for t in &e.transactions {
            let stays = stays(rest.kept.len(), t);
            rest.kept.push(stays);
            left.extend(stays.then_some(t));
        }
        if left.is_empty() && !e.transactions.is_empty() {
            continue;
        }
        let signatures: Vec<_> = left.iter().flat_map(|t| t.signatures()).collect();
        for _ in 1..e.num_hashes {
            rest.last = sha(&[&rest.last]);
        }
        rest.last = if left.is_empty() { sha(&[&rest.last]) } else { sha(&[&rest.last, hash_signatures(&signatures).as_ref()]) };
        out.extend(e.num_hashes.to_le_bytes());
        out.extend(rest.last);
        out.extend((left.len() as u64).to_le_bytes());
        left.iter().for_each(|t| out.extend(t.data()));
        count += 1;
        rest.signatures += signatures.len();
    }
    rest.entries += count as usize;
    out[..8].copy_from_slice(&count.to_le_bytes());
    (count > 0).then_some(out)
}

fn shift(from: &Path, to: &Path, count: usize, gaps: &[(usize, usize)], empty: &[usize], out: &[(usize, usize)]) {
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(to).unwrap();
    for f in ["parent", "accounts.idx", "accounts.bin", "window.json"] {
        symlink(fs::canonicalize(from.join(f)).unwrap(), to.join(f)).unwrap();
    }
    let read = |f: &str| fs::read(from.join(f)).unwrap();
    let (index, packed, old) = (read("slots.idx"), read("blocks.bin"), read("receipts.bin"));
    let (mut rows, mut blocks, mut receipts) = (index[..ROW].to_vec(), vec![], vec![]);
    let (mut shifted, mut parent, mut origin) = (0, u64_at(&index, 0), vec![]);
    let (mut gone, mut last) = (HashSet::<[u8; 32]>::new(), <[u8; 32]>::try_from(&index[256..288]).unwrap());
    for (i, r) in index[ROW..].chunks_exact(ROW).take(count).enumerate() {
        let mut r = r.to_vec();
        for _ in 0..gaps.iter().filter(|g| g.0 == i).map(|g| g.1).sum() {
            let mut skipped = vec![0; ROW];
            put64(&mut skipped, 0, u64_at(&r, 0) + shifted);
            skipped[16] = 1;
            rows.extend(skipped);
            shifted += 1;
        }
        let frame = &packed[u64_at(&r, 24)..][..u64_at(&r, 32)];
        let mut parts = split(&zstd::bulk::decompress(frame, u64_at(&r, 296)).unwrap());
        assert_eq!(u64_at(&parts[0], CONTENT), u64_at(&r, 8), "the header names the parent");
        put64(&mut parts[0], CONTENT, parent);
        if shifted > 0 {
            let footer = parts.len() - 2;
            without_rewards(&mut parts[footer]);
        }
        let first = u64_at(&r, 40);
        let mut kept = vec![true; u32_at(&r, 48)];
        if gone.is_empty() && !empty.contains(&i) {
            last.copy_from_slice(&r[256..288]);
        } else {
            let mut rest = Rest { last, kept: vec![], entries: 0, signatures: 0 };
            let is_batch = |p: &[u8]| p[..8] != [0; 8];
            let stays = |k, t: &UnsanitizedTransactionView<Bytes>| {
                !(empty.contains(&i) || out.contains(&(i, k)) || gone.contains(t.recent_blockhash().as_bytes()) || has_nonce(t))
            };
            parts = parts.iter().filter_map(|p| if is_batch(p) { again(p, stays, &mut rest) } else { Some(p.clone()) }).collect();
            (last, kept) = (rest.last, rest.kept);
            gone.insert(r[256..288].try_into().unwrap());
            r[256..288].copy_from_slice(&last);
            put32(&mut r, 48, kept.iter().filter(|k| **k).count());
            put32(&mut r, 52, rest.entries);
            put32(&mut r, 60, rest.signatures);
        }
        let block = join(&parts);
        let slot = u64_at(&r, 0) + shifted;
        put64(&mut r, 0, slot);
        put64(&mut r, 8, parent);
        r[16] = 0; // not packed
        put32(&mut r, 20, parts.len());
        put64(&mut r, 24, blocks.len());
        put64(&mut r, 32, block.len());
        put64(&mut r, 40, receipts.len() / RECEIPT);
        put64(&mut r, 296, block.len());
        origin.push(format!("{slot} {i} {:?}\n", kept.iter().enumerate().filter(|k| *k.1).map(|k| k.0).collect::<Vec<_>>()));
        for (k, _) in kept.iter().enumerate().filter(|k| *k.1) {
            receipts.extend(&old[(first + k) * RECEIPT..][..RECEIPT]);
        }
        blocks.extend(block);
        blocks.resize(blocks.len().next_multiple_of(8), 0);
        rows.extend(r);
        parent = slot;
    }
    // Agave's own check of what was written: every entry follows the one before it
    let mut last = solana_hash::Hash::new_from_array(index[256..288].try_into().unwrap());
    for r in rows[ROW..].chunks_exact(ROW).filter(|r| r[16] & 1 == 0) {
        for p in split(&blocks[u64_at(r, 24)..][..u64_at(r, 32)]) {
            if let ParsedBlockComponent::EntryBatch(entries) = parse(p).unwrap() {
                for e in entry_views_to_verification_data(&entries) {
                    assert!(e.verify(&last), "the chain of hashes");
                    last = e.hash;
                }
            }
        }
        assert_eq!(last.as_ref(), &r[256..288], "blockhash");
    }
    println!("{} of {} transactions are left", receipts.len() / RECEIPT, index[ROW..].chunks_exact(ROW).take(count).map(|r| u32_at(r, 48)).sum::<usize>());
    fs::write(to.join("slots.idx"), rows).unwrap();
    fs::write(to.join("blocks.bin"), blocks).unwrap();
    fs::write(to.join("receipts.bin"), receipts).unwrap();
    // slot, number of the block, and which of its transactions are left
    fs::write(to.join("origin.txt"), origin.concat()).unwrap();
}

fn fill(dir: &Path, record: &Path) {
    let read = |f: &str| fs::read(dir.join(f)).unwrap();
    let (mut rows, mut blocks, old, record) = (read("slots.idx"), read("blocks.bin"), read("receipts.bin"), fs::read(record).unwrap());
    let count = rows.chunks_exact(ROW).skip(1).filter(|r| r[16] & 1 == 0).count();
    let (banks, receipts) = record.split_at(96 * count);
    assert_eq!(receipts.len(), old.len());
    let mut changed = 0;
    for (r, bank) in rows.chunks_exact_mut(ROW).skip(1).filter(|r| r[16] & 1 == 0).zip(banks.chunks_exact(96)) {
        let (hash, leader) = bank.split_at(32);
        changed += usize::from(r[224..256] != *hash);
        r[224..256].copy_from_slice(hash);
        r[96..160].copy_from_slice(leader);
        let of_block = &receipts[u64_at(r, 40) * RECEIPT..][..u32_at(r, 48) * RECEIPT];
        put32(r, 56, of_block.chunks_exact(RECEIPT).filter(|x| x[0] != 0).count());
        put64(r, 64, of_block.chunks_exact(RECEIPT).map(|x| u32_at(x, 32)).sum());
        let block = &mut blocks[u64_at(r, 24)..][..u64_at(r, 32)];
        let parts = split(block);
        let footer = block.len() - parts[parts.len() - 1].len() - parts[parts.len() - 2].len();
        block[footer + CONTENT..][..32].copy_from_slice(hash);
    }
    // the bit "log cut" in byte 36 is a remark of the collector
    let differ = old.chunks_exact(RECEIPT).zip(receipts.chunks_exact(RECEIPT)).filter(|(a, b)| a[..36] != b[..36] || a[37..] != b[37..]).count();
    println!("{count} blocks, {changed} bank hashes and {differ} of {} receipts are not those of the real chain", old.len() / RECEIPT);
    fs::write(dir.join("slots.idx"), rows).unwrap();
    fs::write(dir.join("blocks.bin"), blocks).unwrap();
    fs::write(dir.join("receipts.bin"), receipts).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    let number = |s: &str| s.parse::<usize>().expect("a number");
    match a[..] {
        ["shift", from, to, count, gaps, empty, ref out @ ..] => {
            let pairs = |s: &str| s.split(',').map(|g| g.split_once(':').unwrap()).map(|(a, n)| (number(a), number(n))).collect::<Vec<_>>();
            let empty: Vec<_> = empty.split(',').filter(|e| *e != "-").map(number).collect();
            shift(from.as_ref(), to.as_ref(), number(count), &pairs(gaps), &empty, &out.first().map_or(vec![], |s| pairs(s)))
        }
        ["fill", dir, record] => fill(dir.as_ref(), record.as_ref()),
        _ => panic!("madeup shift FROM TO COUNT GAPS EMPTY [OUT] | madeup fill DIR FILE"),
    }
}
