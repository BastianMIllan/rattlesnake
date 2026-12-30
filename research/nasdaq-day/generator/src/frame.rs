// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! What the day takes from the recorded hour, and nothing else: 3 MB instead of 5.9 GB, so nobody has to load the hour to make the blocks. The result is a
//! window whose blocks have a header, a footer and a tick and no transactions, with the accounts that every block needs, and with the bank before it.
//!
//! One file is not as recorded. `parent/status_cache` lists the transactions of the 300 slots before the first block, so that none of them runs twice. All
//! transactions of the day are new, so the list is empty here. No bank hash depends on it.

use {
    crate::{
        state::is_needed,
        window::{ACCOUNT, ROW, TICK, is_skipped, put32, put64, recorded_block, split, table, u32_at, u64_at},
    },
    serde_json::{Value, json},
    std::{
        fs::{self, File},
        io::Write,
        os::unix::fs::FileExt,
        path::Path,
    },
};

pub fn write(from: &Path, to: &Path, blocks: usize) {
    let read = |name: &str| fs::read(from.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    fs::create_dir_all(to.join("parent/metadata-only")).unwrap();

    // the slots, and three parts of every block
    let (index, recorded) = (read("slots.idx"), File::open(from.join("blocks.bin")).expect("blocks.bin"));
    let (mut rows, mut bytes, mut left) = (index[..ROW].to_vec(), vec![], blocks);
    for row in index[ROW..].chunks_exact(ROW) {
        if left == 0 {
            break;
        }
        let mut row = row.to_vec();
        if !is_skipped(&row) {
            let block = recorded_block(&recorded, &row);
            let [header, .., footer, tick] = split(&block)[..] else { panic!("a block without header, footer and tick") };
            assert_eq!(tick.len(), TICK);
            let begin = bytes.len();
            bytes.resize(begin + table(3), 0);
            [3, header.len(), footer.len(), TICK].iter().enumerate().for_each(|(i, n)| put32(&mut bytes[begin..], 4 * i, *n));
            [header, footer, tick].iter().for_each(|part| bytes.extend(*part));
            let len = (bytes.len() - begin) as u64;
            bytes.resize(bytes.len().next_multiple_of(8), 0);
            row[16] = 0; // not packed
            [(20, 3), (48, 0), (52, 1), (56, 0), (60, 0)].iter().for_each(|(at, n)| put32(&mut row, *at, *n)); // parts, transactions, entries, failed, signatures
            [(24, begin as u64), (32, len), (40, 0), (64, 0), (296, len)].iter().for_each(|(at, n)| put64(&mut row, *at, *n)); // place, length, first, units
            left -= 1;
        }
        rows.extend(row);
    }
    assert_eq!(left, 0, "the recording has not so many blocks");
    fs::write(to.join("slots.idx"), &rows).unwrap();
    fs::write(to.join("blocks.bin"), &bytes).unwrap();
    fs::write(to.join("receipts.bin"), []).unwrap();

    // the accounts
    let (index, old) = (read("accounts.idx"), File::open(from.join("accounts.bin")).expect("accounts.bin"));
    let (mut list, mut data) = (vec![], vec![]);
    for row in index.chunks_exact(ACCOUNT).filter(|row| is_needed(row)) {
        let mut row = row.to_vec();
        if row[93] != 0 {
            let mut content = vec![0; u32_at(&row, 88)];
            old.read_exact_at(&mut content, u64_at(&row, 80)).unwrap();
            put64(&mut row, 80, data.len() as u64);
            data.extend(content);
            data.resize(data.len().next_multiple_of(8), 0);
        }
        list.extend(row);
    }
    fs::write(to.join("accounts.idx"), &list).unwrap();
    fs::write(to.join("accounts.bin"), &data).unwrap();

    // the bank before the first block, as an archive that Agave reads: without accounts, and with an empty list of transactions
    let roots = read("parent/roots.bin");
    let mut slots: Vec<u64> = roots.chunks_exact(8).map(|r| u64_at(r, 0)).collect();
    slots.sort();
    let mut none = (slots.len() as u64).to_le_bytes().to_vec();
    for slot in slots {
        none.extend(slot.to_le_bytes());
        none.push(1); // final
        none.extend([0; 8]); // so many blockhashes with transactions
    }
    fs::write(to.join("parent/roots.bin"), roots).unwrap();
    fs::write(to.join("parent/status_cache"), &none).unwrap();
    let slot = u64_at(&rows, 0);
    let archive = fs::read_dir(from.join("parent/metadata-only")).expect("parent/metadata-only").next().expect("an archive").unwrap();
    let mut packed = zstd::Encoder::new(File::create(to.join("parent/metadata-only").join(archive.file_name())).unwrap(), 1).unwrap();
    let mut file = |name: &str, content: &[u8]| tar(&mut packed, name, content);
    file("version", b"1.2.0");
    file("snapshots/", &[]);
    file(&format!("snapshots/{slot}/"), &[]);
    file(&format!("snapshots/{slot}/{slot}"), &read("parent/bank-header.bin"));
    file("snapshots/status_cache", &none);
    packed.write_all(&[0; 1024]).unwrap();
    packed.finish().unwrap();

    let old: Value = serde_json::from_slice(&read("window.json")).unwrap();
    let new = json!({
        "format": old["format"], "parent": old["parent"], "shred_version": old["shred_version"], "epoch": old["epoch"],
        "about": "slots, headers, footers, ticks and the accounts that every block needs, from the recorded hour behind this slot. No transactions",
        "produced": blocks,
    });
    fs::write(to.join("window.json"), serde_json::to_string_pretty(&new).unwrap()).unwrap();
    println!("{blocks} blocks without transactions, {} accounts: {:.1} MB", list.len() / ACCOUNT, (rows.len() + bytes.len() + list.len() + data.len()) as f64 / 1e6);
}

/// A file, or a folder if the name ends with a slash, in the format `ustar`.
fn tar(out: &mut impl Write, name: &str, content: &[u8]) {
    let mut head = [0; 512];
    let mut put = |at: usize, text: &str| head[at..at + text.len()].copy_from_slice(text.as_bytes());
    put(0, name);
    put(100, if name.ends_with('/') { "0000755\0" } else { "0000644\0" });
    put(108, "0000000\0");
    put(116, "0000000\0");
    put(124, &format!("{:011o}\0", content.len()));
    put(136, "00000000000\0");
    put(148, "        ");
    put(156, if name.ends_with('/') { "5" } else { "0" });
    put(257, "ustar\x0000");
    let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
    head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    out.write_all(&head).unwrap();
    out.write_all(content).unwrap();
    out.write_all(&vec![0; content.len().next_multiple_of(512) - content.len()]).unwrap();
}
