#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# build.sh : makes bin/fang, the replay program of this folder with Fang on several cores. `../setup.sh fang` calls it.
# build.sh compiler : makes bin/fang-compiler instead: Agave as published, and of Fang only the compiler with its checker. `../others/build.sh fang-compiler` calls it.
#
#   WORK, BIN, JOBS, OFFLINE, FEATURES   as in ../setup.sh      BAZEL=PROGRAM  default bazel
#
# Needs Rattle next to this repository, built as the main README says, and what research/block-race/setup.sh needs.
# The sources come in four layers, each from its own place: the published crates; the patches of the first race; the patch of fang/engine, with the
# checker; and engine.patch of this folder. Then the replay program of ../replay is built with these crates and with the files in src/.
# For `compiler` only the changed solana-sbpf of these sources is used, and ../others/fang-compiler/engine.patch starts the compiler and its checker from there.
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); HOUR=$(cd "$HERE/.." && pwd); ROOT=$(cd "$HOUR/../.." && pwd)
RACE=$ROOT/research/block-race; PROVED=$ROOT/fang/engine; BAZEL=${BAZEL:-bazel}
WORK=${WORK:-$HOUR/work}; BIN=${BIN:-$HOUR/bin}; mkdir -p "$WORK" "$BIN"; WORK=$(cd "$WORK" && pwd); BIN=$(cd "$BIN" && pwd)
export JOBS=${JOBS:-$(nproc)} OFFLINE=${OFFLINE:-0}
case ${1:-fang} in fang) NAME=fang; PART=$HERE;; compiler) NAME=fang-compiler; PART=$HOUR/others/$NAME;; *) echo "STOP: build.sh, or build.sh compiler" >&2; exit 1;; esac
F=$WORK/$NAME; T=$F/rattlesnake; R=$F/replay
cd "$ROOT"

echo "== the names of the two functions of the checker, for Rust's linker"
$BAZEL build //fang/engine:exports.imports
NAMES=$(readlink -f "$($BAZEL cquery --output=files //fang/engine:exports.imports 2> /dev/null)")

echo "== the crates: as published, then three patches"
mkdir -p "$F"; [ ! -d "$T" ] || find "$T" -delete
WORK=$F BIN=$F/bin BUILD=0 "$RACE/setup.sh" agave rattlesnake
# Agave's own compiler makes the code of a program whose code was refused: two files of solana-sbpf 0.27.0
J=$T/patch/sbpf-ceil/src/jit; mkdir -p "$J/agave"
cp "$F/agave/patch/sbpf/src/jit.rs" "$J/agave.rs"; cp "$F/agave/patch/sbpf/src/x86.rs" "$J/agave/x86.rs"
patch -s -p1 -F0 --no-backup-if-mismatch -d "$T" < "$PROVED/engine.patch"
patch -s -p1 -F0 --no-backup-if-mismatch -d "$T" < "$HERE/engine.patch"
if [ $NAME = fang-compiler ]; then
  # the second crate that is changed for it: solana-program-runtime as published. Whoever has built `agave` has it in the cache of cargo
  c=$(ls "${CARGO_HOME:-$HOME/.cargo}"/registry/cache/*/solana-program-runtime-4.5.1.crate 2> /dev/null | head -1 || true)
  echo "7a196c69c6c2e5e66e39324973de5fc3b7aa58a1393d6c82d06866d4a7b72804  ${c:-none}" | sha256sum -c --status - 2> /dev/null || { echo "STOP: cargo has no solana-program-runtime 4.5.1 yet. ../setup.sh agave fetches it" >&2; exit 1; }
  mkdir "$T/patch/program-runtime"; tar -xzf "$c" -C "$T/patch/program-runtime" --strip-components=1
  patch -s -p1 -F0 --no-backup-if-mismatch -d "$T" < "$PART/engine.patch"
fi

echo "== the replay program with these crates"
mkdir -p "$R/src"; find "$R/src" -type f -delete
cp "$HOUR/replay/build.rs" "$R/"; cp "$HOUR"/replay/src/*.rs "$R/src/"
[ $NAME = fang-compiler ] || cp "$HERE"/src/*.rs "$T"/bank/src/{checker,hugetext}.rs "$R/src/"
# Cargo.toml.part has two halves: more dependencies, and the crates that replace the published ones
{ sed -e "/^# the dependencies of Fang are put here/r /dev/stdin" "$HOUR/replay/Cargo.toml" < <(sed '/^\[patch/,$d' "$PART/Cargo.toml.part")
  echo; sed -n '/^\[patch/,$p' "$PART/Cargo.toml.part"; } > "$R/Cargo.toml"
cp "$PART/Cargo.lock" "$R/"
net=(); [ "$OFFLINE" != 1 ] || net=(--offline)
features=${FEATURES:-}
if [ $NAME = fang ]; then
  # mistakes on purpose are in two places: in the scheduler, and in the runtime (vote accounts, hashes)
  [[ $features != *mistakes* ]] || features+=,solana-runtime/mistakes
  features=$(cat "$HERE/features.txt")${features:+,$features}
fi
(cd "$R" && FANG_LIBRARY=$NAMES cargo build --profile fat --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target/fang" --features "$features")

echo "== the code of the checker, into the program"
rm -f "$PROVED/image.bin"; cp "$WORK/target/fang/fat/replay-hour" "$PROVED/image.bin"      # it knows only the names, and cannot run yet
$BAZEL build //fang/engine:fang
cp "$(readlink -f bazel-bin/fang/engine/fang)" "$BIN/$NAME.new"; chmod +wx "$BIN/$NAME.new"; mv "$BIN/$NAME.new" "$BIN/$NAME"; rm "$PROVED/image.bin"
echo "done: $BIN/$NAME"
