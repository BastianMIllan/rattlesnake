#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# build.sh : makes research/block-race/bin/fang-checked, the replay program of the race with an engine that runs Fang's machine code only if the checker has accepted it
#
#   WORK=DIR   sources and compiler output, 1.1 GB (default research/block-race/work-checked)      BIN=DIR  where the program goes (default research/block-race/bin)
#   JOBS=N, OFFLINE=1   as in research/block-race/setup.sh, which does most of the work here      BAZEL=PROGRAM  default bazel
#
# Needs Rattle next to this repository, built as the main README says, and what setup.sh needs. The raced engine and its folder stay as they are.
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); ROOT=$(cd "$HERE/../.." && pwd); RACE=$ROOT/research/block-race; BAZEL=${BAZEL:-bazel}
OUT=${BIN:-$RACE/bin}; WORK=${WORK:-$RACE/work-checked}; mkdir -p "$OUT" "$WORK"; OUT=$(cd "$OUT" && pwd); WORK=$(cd "$WORK" && pwd); export WORK BIN="$WORK/bin"
cd "$ROOT"

echo "== the names of the two functions of the checker, for Rust's linker"
$BAZEL build //fang/engine:exports.imports
NAMES=$(readlink -f "$($BAZEL cquery --output=files //fang/engine:exports.imports 2> /dev/null)")

echo "== the sources of the raced engine, and the patch"
rm -rf "$WORK/rattlesnake"
BUILD=0 "$RACE/setup.sh" agave rattlesnake
T=$WORK/rattlesnake; J=$T/patch/sbpf-ceil/src/jit; mkdir -p "$J/agave"
# Agave's own compiler makes the code of a program whose code was refused: two files of solana-sbpf 0.27.0
cp "$WORK/agave/patch/sbpf/src/jit.rs" "$J/agave.rs"; cp "$WORK/agave/patch/sbpf/src/x86.rs" "$J/agave/x86.rs"
patch -s -p1 -F0 --no-backup-if-mismatch -d "$T" < "$HERE/engine.patch"

FANG_LIBRARY=$NAMES "$RACE/setup.sh" rattlesnake

echo "== the code of the checker, into the program"
rm -f "$HERE/image.bin"; cp "$BIN/rattlesnake" "$HERE/image.bin"      # it knows only the names, and cannot run yet
$BAZEL build //fang/engine:fang
cp "$(readlink -f bazel-bin/fang/engine/fang)" "$OUT/fang-checked.new"; chmod +wx "$OUT/fang-checked.new"; mv "$OUT/fang-checked.new" "$OUT/fang-checked"; rm "$HERE/image.bin"
echo "done: $OUT/fang-checked"
