#!/bin/sh
# Makes the .so files of this folder. SBF: where Solana's compiler is.
set -e
cd "$(dirname "$0")"
SBF=${SBF:-/sbf}
T=$(mktemp -d)
build() { # target, output, source, other arguments
    target=$1 out=$2 in=$3
    shift 3
    "$SBF/rust/bin/rustc" --edition 2021 --target "$target" --crate-type cdylib -C opt-level=3 -C panic=abort \
        -C linker="$SBF/llvm/bin/ld.lld" "$@" -o "$T/$out" "$in"
    "$SBF/llvm/bin/llvm-objcopy" --strip-all "$T/$out" "$out"
}
v0() { build sbpf-solana-solana "$@"; }
v3() { build sbpfv3-solana-solana "$@"; }
v0 caller.so caller.rs --cfg 'feature="modexp"'
v0 caller_old.so caller.rs
v0 relay.so relay.rs
v0 plain1.so plain.rs
v0 plain2.so plain.rs --cfg 'feature="second"'
v0 fees.so plain.rs --cfg 'feature="fees"'
v3 caller_v3.so caller.rs --cfg 'feature="modexp"'
v3 plain1_v3.so plain.rs
v3 plain2_v3.so plain.rs --cfg 'feature="second"'
v3 fees_v3.so plain.rs --cfg 'feature="fees"'
rm -r "$T"
ls -l *.so
