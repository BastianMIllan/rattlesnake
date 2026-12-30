// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! A block as blocks.bin holds it: one zstd frame. Its last part, the footer and the tick, is stored as it is (a "raw" block of the frame), so that the
//! bank hash, which nobody knows while the blocks are made, can be written into the finished file.
//!
//! The addresses of all traders and pools stand in a dictionary, blocks.dict. Without it every block has to hold each of its addresses once, and the day
//! has 5.5 GB instead of 3.7, at any level of zstd.

use zstd::zstd_safe::{
    CCtx, CParameter, InBuffer, OutBuffer, ResetDirective, compress_bound, get_error_name,
    zstd_sys::ZSTD_EndDirective::ZSTD_e_flush,
};

pub struct Packer(CCtx<'static>);

impl Packer {
    /// `settings`: the level, and more settings of zstd behind it if they are to be other ones than those of the level: "1:window=23:hash=20:target=4".
    /// `window`: it looks back over so many bytes (a power of two). An address comes back anywhere in its block, so that should be the whole block.
    pub fn new(settings: &str, dictionary: &[u8]) -> Self {
        let mut c = CCtx::create();
        let mut set = |p| c.set_parameter(p).unwrap_or_else(|e| panic!("zstd {settings}: {}", get_error_name(e)));
        let mut words = settings.split(':');
        set(CParameter::CompressionLevel(words.next().unwrap().parse().expect("a level of zstd")));
        for w in words {
            let (name, n) = w.split_once('=').expect("a setting of zstd: NAME=N");
            let n: u32 = n.parse().expect("a setting of zstd: NAME=N");
            set(match name {
                "window" => CParameter::WindowLog(n),
                "hash" => CParameter::HashLog(n),
                "chain" => CParameter::ChainLog(n),
                "search" => CParameter::SearchLog(n),
                "min" => CParameter::MinMatch(n),
                "target" => CParameter::TargetLength(n),
                _ => panic!("zstd has no setting {name}"),
            });
        }
        if !dictionary.is_empty() {
            c.load_dictionary(dictionary).unwrap_or_else(|e| panic!("{}", get_error_name(e)));
        }
        Self(c)
    }
    /// `tail`: from here on the block is stored as it is.
    pub fn pack(&mut self, block: &[u8], tail: usize) -> Vec<u8> {
        let mut packed: Vec<u8> = Vec::with_capacity(compress_bound(block.len()) + 64);
        self.0.reset(ResetDirective::SessionOnly).unwrap();
        self.0.set_pledged_src_size(Some(block.len() as u64)).unwrap();
        let mut input = InBuffer::around(&block[..tail]);
        let mut output = OutBuffer::around(&mut packed);
        while self.0.compress_stream2(&mut output, &mut input, ZSTD_e_flush).unwrap_or_else(|e| panic!("{}", get_error_name(e))) > 0 {}
        assert_eq!(input.pos, tail);
        packed.extend(raw(block.len() - tail));
        packed.extend(&block[tail..]);
        packed
    }
}

/// The three bytes in front of a raw block, the last one of its frame.
pub fn raw(len: usize) -> [u8; 3] {
    assert!(len <= 128 << 10);
    let [a, b, c, _] = ((len as u32) << 3 | 1).to_le_bytes();
    [a, b, c]
}
