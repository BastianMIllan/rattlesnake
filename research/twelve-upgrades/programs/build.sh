#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# build.sh [TO] : makes the small on-chain programs of the tests from their sources, into the folder TO (default: out). The .so files next to this script are what
# came out here, so nobody has to do this
#
#   SBF=DIR  Solana's compiler: the folder platform-tools with rust/ and llvm/. Ours is version v1.57 of github.com/anza-xyz/platform-tools
#
#   nest     calls programs as its data says, to any depth                     forward, new, fixed   hand all their accounts on: with the call of today, with the call of
#   callee   writes into the log how many accounts it got                                            SIMD-0670, and with that one and a list made at compile time
#   small.py  makes noop_v3, modexp_v3 and show_v3, and noop_v0 is test_elfs/out/noop_aligned.so of the published crate solana-bpf-loader-program 4.5.1
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"; : "${SBF:?set SBF to the folder platform-tools}"; to=${1:-out}; mkdir -p "$to"; to=$(cd "$to" && pwd); export RUSTC=$SBF/rust/bin/rustc
net=(); [ "${OFFLINE:-0}" != 1 ] || net=(--offline)
make(){ (cd "$1" && "$SBF/rust/bin/cargo" build -q --release --locked "${net[@]}" --target "$2-solana-solana" --target-dir "$to/target"); cp "$to/target/$2-solana-solana/release/$3.so" "$to/$4.so"; }
make nest sbpf nest nest_v0; make nest sbpfv3 nest nest_v3; make forward sbpfv3 old670 forward; for p in new fixed callee; do make $p sbpfv3 ${p}670 $p; done
python3 small.py "$to"
for f in "$to"/*.so; do cmp "$f" "$(basename "$f")" && echo "$(basename "$f") is the same"; done
