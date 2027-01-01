#!/bin/sh
# Builds the programs of the tests with the compiler of Solana: sh build.sh [folder of the compiler]
set -e
cd "$(dirname "$0")"
SBF=${1:-/sbf}
build() {
    "$SBF/rust/bin/rustc" --edition 2021 --target sbpfv3-solana-solana --crate-type cdylib -C opt-level=2 -C panic=abort \
        -C strip=symbols -C linker="$SBF/llvm/bin/ld.lld" -o "$2" "$1"
}
build caller.rs caller.so
SIZE=16 ANSWER=0 build answer.rs small.so
SIZE=16 ANSWER=7 build answer.rs seven.so
SIZE=30000 ANSWER=0 build answer.rs large.so
ls -l caller.so small.so seven.so large.so
