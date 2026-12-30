// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Which settings of zstd fit these blocks: packs some blocks of a finished window with each of them, with its dictionary and without, and prints size and
//! speed.

use {
    crate::{
        pack::Packer,
        window::{ROW, TICK, is_skipped, now, u32_at, u64_at},
    },
    rayon::prelude::*,
    std::{
        fs::{self, File},
        hint::black_box,
        os::unix::fs::FileExt,
        path::Path,
    },
    zstd::bulk::Decompressor,
};

pub fn try_all(dir: &Path, count: usize, settings: &[String]) {
    let rows = fs::read(dir.join("slots.idx")).expect("slots.idx");
    let file = File::open(dir.join("blocks.bin")).expect("blocks.bin");
    let dictionary = fs::read(dir.join("blocks.dict")).unwrap_or_default();
    let rows: Vec<&[u8]> = rows.chunks_exact(ROW).skip(1).filter(|r| !is_skipped(r)).take(count).collect();
    let unpack = |r: &&[u8]| {
        let mut b = vec![0; u64_at(r, 32) as usize];
        file.read_exact_at(&mut b, u64_at(r, 24)).unwrap();
        let b = Decompressor::with_dictionary(&dictionary).unwrap().decompress(&b, u64_at(r, 296) as usize).unwrap();
        let tail = b.len() - TICK - u32_at(r, 292);
        (b, tail)
    };
    let blocks: Vec<(Vec<u8>, usize)> = rows.par_iter().map(unpack).collect();
    let (swaps, bytes) = (rows.iter().map(|r| u32_at(r, 48)).sum::<usize>(), blocks.iter().map(|b| b.0.len()).sum::<usize>());
    println!("{} blocks, {swaps} swaps, {:.1} bytes each", blocks.len(), bytes as f64 / swaps as f64);
    println!("{:38} {:>12} {:>16} {:>18} {:>20}", "zstd", "bytes a swap", "44,018,916 swaps", "packing, a thread", "unpacking, a thread");
    let kinds: Vec<(&str, &[u8])> = if dictionary.is_empty() { vec![("", &[])] } else { vec![(" + dictionary", &dictionary), ("", &[])] };
    for (text, (name, dictionary)) in settings.iter().flat_map(|s| kinds.iter().map(move |k| (s, *k))) {
        let pack = |p: &mut Packer, (b, tail): &(Vec<u8>, usize)| {
            let t = now();
            let out = p.pack(b, *tail);
            (out, now() - t)
        };
        let packed: Vec<(Vec<u8>, f64)> = blocks.par_iter().with_max_len(1).map_init(|| Packer::new(text, dictionary), pack).collect();
        let size = packed.iter().map(|p| p.0.len()).sum::<usize>();
        let time = packed.iter().map(|p| p.1).sum::<f64>();
        let mut unpacker = Decompressor::with_dictionary(dictionary).unwrap();
        let mut best = f64::MAX;
        for round in 0..3 {
            let t = now();
            for ((b, _), (p, _)) in blocks.iter().zip(&packed) {
                let out = black_box(unpacker.decompress(p, b.len()).unwrap());
                assert!(round > 0 || out == *b, "not the same after unpacking");
            }
            if round > 0 {
                best = best.min(now() - t);
            }
        }
        let each = size as f64 / swaps as f64;
        let speed = |seconds: f64| format!("{:.0} MB/s", bytes as f64 / seconds / 1e6);
        println!("{:38} {each:>12.1} {:>13.2} GB {:>18} {:>20}", format!("{text}{name}"), each * 44_018_916.0 / 1e9, speed(time), speed(best));
    }
}
