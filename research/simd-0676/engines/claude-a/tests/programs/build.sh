#!/bin/sh
# Makes meddler.so. SBF: where Solana's compiler is.
set -e
cd "$(dirname "$0")"
SBF=${SBF:-/sbf}
T=$(mktemp -d)
"$SBF/rust/bin/rustc" --edition 2021 --target sbpf-solana-solana --crate-type cdylib -C opt-level=3 -C panic=abort \
    -C linker="$SBF/llvm/bin/ld.lld" -o "$T/meddler.so" meddler.rs
"$SBF/llvm/bin/llvm-objcopy" --strip-all "$T/meddler.so" meddler.so
rm -r "$T"
ls -l *.so
