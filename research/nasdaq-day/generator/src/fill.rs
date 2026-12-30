// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Puts into the window what stock Agave has found: the bank hash of every block, its leader, the compute units, and the receipts if there are any.

use {
    crate::{
        pack::raw,
        window::{CONTENT, RECEIPT, ROW, TICK, is_footer, is_skipped, put32, put64, u32_at, u64_at},
    },
    std::{
        fs::{self, OpenOptions},
        os::unix::fs::FileExt,
        path::Path,
    },
};

/// Bank hash, identity and vote account of the leader. In a record without receipts the compute units of the block follow (u64).
const BANK: usize = 96;

pub fn fill(dir: &Path, record: &Path) {
    let mut rows = fs::read(dir.join("slots.idx")).expect("slots.idx");
    let record = fs::read(record).expect("the record");
    let blocks = OpenOptions::new().read(true).write(true).open(dir.join("blocks.bin")).expect("blocks.bin");
    let produced = || rows.chunks_exact(ROW).skip(1).filter(|r| !is_skipped(r));
    let (count, swaps) = (produced().count(), produced().map(|r| u32_at(r, 48)).sum::<usize>());
    let (step, receipts) = match record.len() {
        n if n == (BANK + 8) * count => (BANK + 8, None),
        n if n == BANK * count + RECEIPT * swaps => (BANK, Some(&record[BANK * count..])),
        n => panic!("a record of {n} bytes does not belong to {count} blocks with {swaps} swaps"),
    };
    let (mut failed, mut units) = (0, 0);
    for (row, bank) in rows.chunks_exact_mut(ROW).skip(1).filter(|r| !is_skipped(r)).zip(record.chunks_exact(step)) {
        row[224..256].copy_from_slice(&bank[..32]);
        row[96..160].copy_from_slice(&bank[32..96]);
        let of_block = match receipts {
            None => (0, u64_at(bank, 96)),
            Some(all) => {
                let list = all[u64_at(row, 40) as usize * RECEIPT..][..u32_at(row, 48) * RECEIPT].chunks_exact(RECEIPT);
                (list.clone().filter(|r| r[0] != 0).count(), list.map(|r| u32_at(r, 32) as u64).sum())
            }
        };
        put32(row, 56, of_block.0);
        put64(row, 64, of_block.1);
        (failed, units) = (failed + of_block.0, units + of_block.1);
        // footer and tick stand at the end of the packed block as they are, behind three bytes that say how long they are
        let tail = u32_at(row, 292) + TICK;
        let at = u64_at(row, 24) + u64_at(row, 32) - tail as u64;
        let mut front = [0; 14];
        blocks.read_exact_at(&mut front, at - 3).unwrap();
        assert!(front[..3] == raw(tail) && is_footer(&front[3..]), "slot {}: no footer at the end of the block", u64_at(row, 0));
        blocks.write_all_at(&bank[..32], at + CONTENT as u64).unwrap();
    }
    fs::write(dir.join("slots.idx"), rows).unwrap();
    // an empty file says that there are no receipts to compare with
    fs::write(dir.join("receipts.bin"), receipts.unwrap_or_default()).unwrap();
    let receipts = if receipts.is_some() { "with receipts" } else { "without receipts" };
    println!("filled: {count} bank hashes, {receipts}; {swaps} swaps, {failed} of them failed, {units} compute units");
}
