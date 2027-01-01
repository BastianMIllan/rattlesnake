#!/bin/bash
# Makes the .so files of this folder. SBF: where Solana's compiler is.
set -e
cd "$(dirname "$0")"
SBF=${SBF:-/sbf}
T=$(mktemp -d)
build() { # target, output
    "$SBF/rust/bin/rustc" --edition 2021 --target "$1" --crate-type cdylib -C opt-level=3 -C panic=abort \
        -C linker="$SBF/llvm/bin/ld.lld" -o "$T/$2" meddler.rs
    "$SBF/llvm/bin/llvm-objcopy" --strip-all "$T/$2" "$2"
}
build sbpf-solana-solana meddler.so
rm -r "$T"
ls -l *.so
