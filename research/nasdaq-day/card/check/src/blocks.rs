// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The signatures of recorded blocks (the format is described in research/one-hour/data/FORMAT.md).

use {
    bytes::Bytes,
    solana_entry::{block_component::ParsedBlockComponent, block_component_parser::parse},
    std::{fs::File, os::unix::fs::FileExt, path::Path},
};

/// What the card gets for one block: its transactions one after the other, and a row for each signature.
#[derive(Default, Clone)]
pub struct Input {
    pub bytes: Vec<u8>,
    pub rows: Vec<[u32; 4]>,
    pub transactions: usize,
}

fn number(b: &[u8], at: usize, n: usize) -> usize {
    b[at..at + n].iter().rev().fold(0, |x, b| x << 8 | *b as usize)
}

/// The blocks `from..to` of a window
pub fn read(window: &Path, from: usize, to: usize) -> Vec<Input> {
    let index = std::fs::read(window.join("slots.idx")).unwrap();
    let file = File::open(window.join("blocks.bin")).unwrap();
    // the blocks of the day are packed with a dictionary that lies beside them, recorded ones without
    let dictionary = std::fs::read(window.join("blocks.dict")).unwrap_or_default();
    let rows: Vec<&[u8]> = index[384..].chunks_exact(384).filter(|r| r[16] & 1 == 0).collect();
    let rows = &rows[from.min(rows.len())..to.min(rows.len())];
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut all: Vec<(usize, Input)> = std::thread::scope(|s| {
        let tasks: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    let mut list = vec![];
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(row) = rows.get(i) else { return list };
                        list.push((i, block(&file, row, &dictionary)));
                    }
                })
            })
            .collect();
        tasks.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}

fn block(file: &File, row: &[u8], dictionary: &[u8]) -> Input {
    let mut raw = vec![0; number(row, 32, 8)];
    file.read_exact_at(&mut raw, number(row, 24, 8) as u64).unwrap();
    if row[16] & 2 != 0 {
        raw = zstd::bulk::Decompressor::with_dictionary(dictionary).unwrap().decompress(&raw, number(row, 296, 8)).unwrap();
    }
    let count = number(&raw, 0, 4);
    let mut at = (4 + 4 * count).next_multiple_of(8);
    let raw = Bytes::from(raw);
    let mut input = Input::default();
    for i in 1..=count {
        let len = number(&raw, 4 * i, 4);
        if let ParsedBlockComponent::EntryBatch(entries) = parse(raw.slice(at..at + len)).unwrap() {
            for t in entries.iter().flat_map(|e| &e.transactions) {
                let (data, start) = (t.data(), input.bytes.len());
                let place = |p: *const u8| (start + p as usize - data.as_ptr() as usize) as u32;
                input.bytes.extend_from_slice(data);
                let message = t.message_data();
                for (signature, key) in t.signatures().iter().zip(t.static_account_keys()) {
                    input.rows.push([place(signature.as_ref().as_ptr()), place(key.as_ref().as_ptr()), place(message.as_ptr()), message.len() as u32]);
                }
                input.transactions += 1;
            }
        }
        at += len;
    }
    assert_eq!((input.transactions, input.rows.len()), (number(row, 48, 4), number(row, 60, 4)), "slot {}", number(row, 0, 8));
    input
}
