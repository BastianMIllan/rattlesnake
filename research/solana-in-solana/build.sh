#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# build.sh: makes the Solana program from the source of our VM, and compares it with rattlesnake.so. It needs Python, Rust, and Solana's
# platform tools v1.57, which `cargo build-sbf --tools-version v1.57` downloads to ~/.cache/solana.
cd "$(dirname "$0")" || exit 1
HERE=$PWD TOOLS=${TOOLS:-$HOME/.cache/solana/v1.57/platform-tools}
mkdir -p vm/src && python3 strip.py ../../vm/src/lib.rt vm/src/lib.rs || exit 1
# always in the same folder: the compiler's output depends on the path of the source
AT=/tmp/solana-in-solana-build
rm -rf $AT && mkdir $AT && cp -r vm program $AT && rm -rf $AT/program/target && cd $AT/program || exit 1
export RUSTC=$TOOLS/rust/bin/rustc PATH=$TOOLS/llvm/bin:$TOOLS/rust/bin:$PATH RUSTFLAGS="--remap-path-prefix=$AT=." CARGO_TARGET_DIR=$AT/target
cargo build --release --locked --target sbpfv3-solana-solana || exit 1
NEW=$AT/target/sbpfv3-solana-solana/release/rattlesnake.so
[ "$1" = keep ] && cp $NEW "$HERE/rattlesnake.so"
cmp $NEW "$HERE/rattlesnake.so" && echo "the same as rattlesnake.so" && sha256sum < $NEW
