#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# build.sh : makes research/one-hour/bin/fang-library, the replay program of the hour with an engine that calls all nineteen proved functions
#
#   WORK=DIR   sources and compiler output (default research/one-hour/work)      BIN=DIR  where the program goes (default research/one-hour/bin)
#   JOBS=N, OFFLINE=1, FEATURES=refuse,mistakes   as in research/one-hour/setup.sh      BAZEL=PROGRAM  default bazel
#
# Needs Rattle next to this repository, built as the main README says, and what research/block-race/setup.sh needs. The programs of the race and their folders stay as they are.
# The sources are put together as in research/one-hour/engine/build.sh: the published crates, the patches of the first race, the patch of fang/engine, the patch of the hour.
# Then comes engine.patch of this folder. It changes the crates and the replay program.
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); ROOT=$(cd "$HERE/../.." && pwd); HOUR=$ROOT/research/one-hour; ENGINE=$HOUR/engine; NAME=fang-library; RUST=1.100.1
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" JOBS=${JOBS:-$(nproc)} OFFLINE=${OFFLINE:-0}; BAZEL=${BAZEL:-bazel}
WORK=${WORK:-$HOUR/work}; BIN=${BIN:-$HOUR/bin}; mkdir -p "$WORK" "$BIN"; WORK=$(cd "$WORK" && pwd); BIN=$(cd "$BIN" && pwd)
F=$WORK/$NAME; T=$F/rattlesnake; R=$F/replay
cd "$ROOT"

echo "== the names of the proved functions, for Rust's linker"
$BAZEL build //fang/library:exports.imports
NAMES=$(readlink -f "$($BAZEL cquery --output=files //fang/library:exports.imports 2> /dev/null)")

echo "== the crates: as published, then three patches"
mkdir -p "$F"; [ ! -d "$T" ] || find "$T" -delete
WORK=$F BIN=$F/bin BUILD=0 "$ROOT/research/block-race/setup.sh" agave rattlesnake
# Agave's own compiler makes the code of a program whose code was refused: two files of solana-sbpf 0.27.0
J=$T/patch/sbpf-ceil/src/jit; mkdir -p "$J/agave"
cp "$F/agave/patch/sbpf/src/jit.rs" "$J/agave.rs"; cp "$F/agave/patch/sbpf/src/x86.rs" "$J/agave/x86.rs"
patch -s -p1 -F0 --no-backup-if-mismatch -d "$T" < "$ROOT/fang/engine/engine.patch"
patch -s -p1 -F0 --no-backup-if-mismatch -d "$T" < "$ENGINE/engine.patch"

echo "== the replay program, and the patch of this folder"
mkdir -p "$R/src"; find "$R/src" -type f -delete
cp "$HOUR/replay/build.rs" "$ENGINE/Cargo.lock" "$R/"; cp "$HOUR"/replay/src/*.rs "$ENGINE"/src/*.rs "$T"/bank/src/{checker,hugetext}.rs "$R/src/"
{ sed -e "/^# the dependencies of Fang are put here/r /dev/stdin" "$HOUR/replay/Cargo.toml" < <(sed '/^\[patch/,$d' "$ENGINE/Cargo.toml.part")
  echo; sed -n '/^\[patch/,$p' "$ENGINE/Cargo.toml.part"; } > "$R/Cargo.toml"
patch -s -p1 -F0 --no-backup-if-mismatch -d "$F" < "$HERE/engine.patch"

echo "== compiling"
if command -v rustup > /dev/null && [ "$(rustc -V | cut -d' ' -f2)" != $RUST ]; then export RUSTUP_TOOLCHAIN=$RUST; fi
net=(); [ "$OFFLINE" != 1 ] || net=(--offline)
features=${FEATURES:-}; [[ $features != *mistakes* ]] || features+=,solana-runtime/mistakes
features=$(cat "$ENGINE/features.txt")${features:+,$features}
(cd "$R" && FANG_LIBRARY=$NAMES cargo build --profile fat --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target/$NAME" --features "$features")

echo "== the code of the proved functions, into the program"
rm -f "$HERE/image.bin"; cp "$WORK/target/$NAME/fat/replay-hour" "$HERE/image.bin"      # it knows only the names, and cannot run yet
$BAZEL build //fang/library:fang
cp "$(readlink -f bazel-bin/fang/library/fang)" "$BIN/$NAME.new"; chmod +wx "$BIN/$NAME.new"; mv "$BIN/$NAME.new" "$BIN/$NAME"; rm "$HERE/image.bin"
echo "done: $BIN/$NAME"
