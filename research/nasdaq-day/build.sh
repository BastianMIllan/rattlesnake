#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# build.sh [PART ...] : builds the programs of this experiment into bin/
#
#   ./build.sh            all three parts
#   ./build.sh generator  nasdaqday: makes the blocks of the day. Half a minute
#   ./build.sh agave      agave: the replay program with the crates of Agave 4.5.1 as published. And spin.so, for a setting of it that is a little faster
#   ./build.sh fang       fang: the same replay program with the crates of Fang and the checker that is written in Rattle. Needs also Bazel, and Rattle next to
#                         this repository, built as the main README says
#
#   JOBS=N   compiler jobs (default: all processors). One job needs up to 6 GB of memory at the end of `agave` and `fang`
#   WORK=DIR sources and compiler output, up to 2.5 GB for each of the two (default work)       BIN=DIR the finished programs (default bin)
#   OFFLINE=1  no network, only crates that cargo has already                                   BAZEL=PROGRAM  default bazel
#   SOURCES=0  leaves the sources in WORK as they are, for somebody who changes them there. Without it they are written again, and changes are lost
#
# Needs bash, patch, curl, a C compiler, make, perl (for OpenSSL), python3 and Rust 1.100.1, as research/one-hour does. The program for the graphics card comes
# finished (card/kernel/kernel.ptx) and needs no tools of Nvidia. Nothing is written outside WORK and BIN, except what cargo, rustup and Bazel keep in their own
# caches, and fang/engine/image.bin while `fang` is linked.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# build.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); ROOT=$(cd "$HERE/../.." && pwd); HOUR=$ROOT/research/one-hour; RUST=1.100.1
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" JOBS=${JOBS:-$(nproc)} OFFLINE=${OFFLINE:-0}; BAZEL=${BAZEL:-bazel}
WORK=${WORK:-$HERE/work}; BIN=${BIN:-$HERE/bin}; mkdir -p "$WORK" "$BIN"; WORK=$(cd "$WORK" && pwd); BIN=$(cd "$BIN" && pwd)
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
for x in cc make perl patch python3; do command -v $x > /dev/null || die "$x is missing"; done
command -v cargo > /dev/null || die "cargo is missing, see https://rustup.rs"
if [ "$(rustc -V | cut -d' ' -f2)" != $RUST ]; then
  if command -v rustup > /dev/null && { rustup run $RUST rustc -V > /dev/null 2>&1 || { [ "$OFFLINE" != 1 ] && rustup toolchain install $RUST --profile minimal; }; }; then export RUSTUP_TOOLCHAIN=$RUST
  else echo "NOTE: our programs were built with rustc $RUST, here is $(rustc -V)"; fi
fi
net=(); [ "$OFFLINE" != 1 ] || net=(--offline)
compile(){ # FOLDER PROFILE NAME [cargo arguments]
  local folder=$1 profile=$2 name=$3; shift 3
  (cd "$folder" && cargo build --profile "$profile" --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target/$name" "$@")
}
put(){ cp "$1" "$BIN/$2.new"; chmod +wx "$BIN/$2.new"; mv "$BIN/$2.new" "$BIN/$2"; }

sources=0
for part in "${@:-generator agave fang}"; do for p in $part; do
  echo "== $p"
  case $p in
    agave|fang) [ $sources = 1 ] || [ "${SOURCES:-1}" = 0 ] || "$HERE/tools/sources.sh" "$WORK"; sources=1;;&
    generator) compile "$HERE/generator" release generator; put "$WORK/target/generator/release/nasdaqday" nasdaqday;;
    agave) compile "$WORK/agave/replay" fat agave; put "$WORK/target/agave/fat/replay-hour" agave
      cc -O2 -shared -fPIC -o "$BIN/spin.so" "$HOUR/replay/spin.c" -ldl;;
    fang) # Rust links the program with the names of the checker's functions, and Rattle puts their code in
      cd "$ROOT"; $BAZEL build //fang/engine:exports.imports
      names=$(readlink -f "$($BAZEL cquery --output=files //fang/engine:exports.imports 2> /dev/null)")
      FANG_LIBRARY=$names compile "$WORK/fang/replay" fat fang --features "$(cat "$HOUR/engine/features.txt"),card"
      rm -f fang/engine/image.bin; cp "$WORK/target/fang/fat/replay-hour" fang/engine/image.bin      # it knows only the names, and cannot run yet
      $BAZEL build //fang/engine:fang; put "$(readlink -f bazel-bin/fang/engine/fang)" fang; rm fang/engine/image.bin; cd "$HERE";;
    *) die "no part called $p";;
  esac
done; done
echo "done: $(cd "$BIN" && ls | tr '\n' ' ')"
