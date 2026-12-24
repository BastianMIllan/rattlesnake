#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# setup.sh [PART ...] : builds the programs of this folder into bin/
#
#   ./setup.sh          data agave
#   ./setup.sh data     hourtool and reread: they write and check a window of blocks (data/README.md)
#   ./setup.sh agave    agave: the replay program with the crates of Agave 4.5.1 as published. And madeup, which makes chains with skipped slots, and spin.so, for a control
#   ./setup.sh fang     fang: the same replay program with the crates of Fang (engine/README.md). Needs also Bazel, and Rattle next to this repository
#   ./setup.sh others   agave-next, trjitt, and fang-compiler if there is Bazel: the same replay program with Agave and another engine for programs. Not trjitt-newest: others/build.sh trjitt-newest
#   ./setup.sh ledger   ledger: makes a ledger folder that Agave's own agave-ledger-tool can replay (ledger/README.md). Needs also a C++ compiler and libclang (Ubuntu: g++ and libclang-dev)
#
#   JOBS=N   compiler jobs (default: all processors)      OFFLINE=1  no network, only crates that cargo has already. That is for cargo: Bazel asks its own registry once in a fresh clone
#   WORK=DIR sources and compiler output (default work)   BIN=DIR    the finished programs (default bin)
#   FEATURES=refuse,mistakes   for tests only: programs that can be fed wrong blocks, or that make mistakes on purpose (fang). Use another BIN for them
#
# Needs bash, a C compiler, make, perl (for OpenSSL) and Rust 1.100.1; for `fang` and `others` also what research/block-race/setup.sh names.
# Nothing is written outside WORK and BIN, except what cargo, rustup and Bazel keep in their own caches (and fang/engine/image.bin while `fang` is linked).
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# setup.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); RUST=1.100.1
WORK=${WORK:-$HERE/work}; BIN=${BIN:-$HERE/bin}; mkdir -p "$WORK" "$BIN"; WORK=$(cd "$WORK" && pwd); BIN=$(cd "$BIN" && pwd)
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" JOBS=${JOBS:-$(nproc)} OFFLINE=${OFFLINE:-0} FEATURES=${FEATURES:-} WORK BIN
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
for x in cc make perl; do command -v $x > /dev/null || die "$x is missing"; done
command -v cargo > /dev/null || die "cargo is missing, see https://rustup.rs"
if [ "$(rustc -V | cut -d' ' -f2)" != $RUST ]; then
  if command -v rustup > /dev/null && { rustup run $RUST rustc -V > /dev/null 2>&1 || { [ "$OFFLINE" != 1 ] && rustup toolchain install $RUST --profile minimal; }; }; then export RUSTUP_TOOLCHAIN=$RUST
  else echo "NOTE: the programs of the race were built with rustc $RUST, here is $(rustc -V)"; fi
fi

build(){ # FOLDER PROFILE PROGRAM NAME [cargo arguments] : compile the package in FOLDER, copy PROGRAM to bin/NAME
  local folder=$1 profile=$2 program=$3 name=$4 net=(); shift 4; [ "$OFFLINE" != 1 ] || net=(--offline)
  echo "== $name"
  (cd "$folder" && cargo build --profile "$profile" --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target/$name" "$@")
  cp "$WORK/target/$name/$profile/$program" "$BIN/$name.new"; mv "$BIN/$name.new" "$BIN/$name"
}
ledger(){ # Agave's block store needs a few things that the published crate rocksdb does not have: they are put into a copy of it
  # the build needs libclang and would stop without it, but only after some minutes. So we look first, in the places where it will look
  [ -n "${LIBCLANG_PATH:-}" ] || command -v llvm-config > /dev/null ||
    [ -n "$(IFS=:; find -L /usr/lib* /usr/local/lib* /usr/local/llvm* ${LD_LIBRARY_PATH:-} ${LIBRARY_PATH:-} -maxdepth 3 \( -name libclang.so -o -name 'libclang-[0-9]*.so' \) 2> /dev/null | head -1)" ] ||
    die "libclang.so is missing (Ubuntu: the package libclang-dev). If you have it in an unusual place, name its folder in LIBCLANG_PATH"
  local v=0.24.0 d="$WORK/rocksdb" f; f=$(ls "${CARGO_HOME:-$HOME/.cargo}"/registry/cache/*/rocksdb-$v.crate 2> /dev/null | head -1 || true)
  if [ -z "$f" ]; then
    f=$WORK/rocksdb-$v.crate; [ "$OFFLINE" != 1 ] || [ -f "$f" ] || die "rocksdb-$v.crate is not in the cache of cargo, and OFFLINE=1"
    [ -f "$f" ] || { curl -fsSL --retry 3 -o "$f.part" "https://static.crates.io/crates/rocksdb/$v/download"; mv "$f.part" "$f"; }
  fi
  echo "ddb7af00d2b17dbd07d82c0063e25411959748ff03e8d4f96134c2ff41fce34f  $f" | sha256sum -c --status - || die "$f is not the published rocksdb $v"
  [ ! -d "$d" ] || find "$d" -delete
  mkdir -p "$d"; tar -xzf "$f" -C "$d" --strip-components=1; patch -s -p1 -F0 --no-backup-if-mismatch -d "$d" < "$HERE/ledger/rocksdb.patch"
  build "$HERE/ledger" release ledger ledger --config "patch.crates-io.rocksdb.path='$d'"
}
for part in "${@:-data agave}"; do for p in $part; do
  case $p in
    data) build "$HERE/data/hourtool" release hourtool hourtool; build "$HERE/data/reread" release reread reread;;
    agave) build "$HERE/replay" fat replay-hour agave ${FEATURES:+--features "$FEATURES"}; build "$HERE/replay/madeup" release madeup madeup; cc -O2 -shared -fPIC -o "$BIN/spin.so" "$HERE/replay/spin.c" -ldl;;
    fang) "$HERE/engine/build.sh";;
    others) "$HERE/others/build.sh";;
    ledger) ledger;;
    *) die "no part called $p";;
  esac
done; done
echo "done: $(cd "$BIN" && ls | tr '\n' ' ')"
