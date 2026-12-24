#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# setup.sh [agave] [fang] [programs] [load] : builds what the test cluster of this folder needs. Without a name: all four. Nothing here starts a validator.
#
#   agave      Agave 4.5.1, unchanged: agave-validator, agave-ledger-tool, solana-genesis, solana-keygen, solana    work/bin/stock
#   fang       the same sources, but ten crates and solana-sbpf from Fang, and validator.patch: agave-validator, agave-ledger-tool    work/bin/fang
#   programs   the programs that Agave's own scripts fetch-core-bpf.sh and fetch-spl.sh name, for the genesis    work/programs
#   load       the program that sends the transactions    work/bin/load
#
#   WORK=DIR    sources, compiler output and programs (default: work in this folder, about 15 GB)      JOBS=N  compiler jobs (default: all processors)
#   AGAVE=DIR   the sources of Agave 4.5.1 that are there already                                      OFFLINE=1  no network
#   BUILD=0     only write the sources                                                                 BAZEL=PROGRAM  default bazel
#
# Needs what Agave needs (rustup, clang, cmake, protobuf, pkg-config and the headers of openssl and libudev). `fang` also needs Rattle next to this repository, built as the main README says.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# setup.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); ROOT=$(cd "$HERE/../.." && pwd); RACE=$ROOT/research/block-race; HOUR=$ROOT/research/one-hour; PROVED=$ROOT/fang/engine
WORK=${WORK:-$HERE/work}; mkdir -p "$WORK/bin/stock" "$WORK/bin/fang"; WORK=$(cd "$WORK" && pwd); A=${AGAVE:-$WORK/agave}; F=$WORK/agave-fang; E=$WORK/engine
JOBS=${JOBS:-$(nproc)}; BAZEL=${BAZEL:-bazel}; BUILD=${BUILD:-1}; export OFFLINE=${OFFLINE:-0}; net=(); [ "$OFFLINE" != 1 ] || net=(--offline)
COMMIT=71c3b6a03aa6cb829635b3a1b57c5be3a4352250     # the tag v4.5.1
[ $# -gt 0 ] || set -- agave fang programs load

sources() { # Agave 4.5.1
  [ -f "$A/validator/Cargo.toml" ] && return
  git clone --quiet --depth 1 --branch v4.5.1 https://github.com/anza-xyz/agave "$A"
  [ "$(git -C "$A" rev-parse HEAD)" = $COMMIT ] || { echo "STOP: the tag v4.5.1 is another commit than the one that we used" >&2; exit 1; }; }
compile() { # tree, target folder, package ... : the target folders of the two trees are two. Cargo names a crate of a workspace by its place in it, so in one folder it would take crates of the other tree
  local tree=$1 target=$WORK/target/$2; shift 2
  (cd "$tree" && cargo build --release --locked "${net[@]}" -j "$JOBS" --target-dir "$target" "${@/#/--package=}"); }

for what in "$@"; do case $what in
agave)
  sources; [ "$BUILD" = 1 ] || continue
  compile "$A" agave agave-validator solana-genesis solana-keygen solana-cli; compile "$A/dev-bins" agave agave-ledger-tool
  cp "$WORK"/target/agave/release/{agave-validator,agave-ledger-tool,solana-genesis,solana-keygen,solana} "$WORK/bin/stock/";;
fang)
  sources
  echo "== the crates of Fang: as published, then three patches, the same steps as in ../one-hour/engine/build.sh"
  T=$E/rattlesnake; mkdir -p "$E"; [ ! -d "$T" ] || find "$T" -delete
  WORK=$E BIN=$E/bin BUILD=0 "$RACE/setup.sh" agave rattlesnake
  J=$T/patch/sbpf-ceil/src/jit; mkdir -p "$J/agave"; cp "$E/agave/patch/sbpf/src/jit.rs" "$J/agave.rs"; cp "$E/agave/patch/sbpf/src/x86.rs" "$J/agave/x86.rs"
  patch -s -p1 -F0 --no-backup-if-mismatch -d "$T" < "$PROVED/engine.patch"
  patch -s -p1 -F0 --no-backup-if-mismatch -d "$T" < "$HOUR/engine/engine.patch"
  echo "== Agave with these crates in the places of its own, then validator.patch"
  [ ! -d "$F" ] || find "$F" -delete
  mkdir -p "$F"; tar -C "$A" --exclude=./target --exclude=./dev-bins/target --exclude=./.git -cf - . | tar -C "$F" -xf -
  for c in accounts-db perf program-runtime runtime runtime-transaction svm svm-log-collector svm-measure syscalls transaction-context; do
    p=solana-$c; [ -d "$T/patch/$p" ] || p=$c
    find "$F/$c/src" -delete; cp -r "$T/patch/$p/src" "$F/$c/src"
  done
  mkdir -p "$F/fang/patch"; for c in account-hash certificates rsflat sbpf-ceil sig8 sigt; do cp -r "$T/patch/$c" "$F/fang/patch/$c"; done
  cp -r "$T/link" "$F/fang/link"
  patch -s -p1 -F0 --no-backup-if-mismatch -d "$F" < "$HERE/validator.patch"
  [ "$BUILD" = 1 ] || continue
  echo "== the names of the two functions of the checker, for Rust's linker; the two programs; then the code of the checker into each of them"
  cd "$ROOT"; $BAZEL build //fang/engine:exports.imports
  FANG_LIBRARY=$(readlink -f "$($BAZEL cquery --output=files //fang/engine:exports.imports 2> /dev/null)"); export FANG_LIBRARY
  compile "$F" fang agave-validator; compile "$F/dev-bins" fang agave-ledger-tool
  for p in agave-validator agave-ledger-tool; do
    rm -f "$PROVED/image.bin"; cp "$WORK/target/fang/release/$p" "$PROVED/image.bin"; $BAZEL build //fang/engine:fang
    cp "$(readlink -f bazel-bin/fang/engine/fang)" "$WORK/bin/fang/$p.new"; chmod +wx "$WORK/bin/fang/$p.new"; mv "$WORK/bin/fang/$p.new" "$WORK/bin/fang/$p"
  done; rm "$PROVED/image.bin";;
programs)
  sources; mkdir -p "$WORK/programs"; cd "$WORK/programs"
  "$A/fetch-core-bpf.sh"; "$A/fetch-spl.sh"
  for f in *.so; do head -c 4 "$f" | grep -q ELF || { echo "STOP: $f is not a program, the download was cut off. Delete it and start again" >&2; exit 1; }; done;;
load)
  [ "$BUILD" = 1 ] || continue
  (cd "$HERE/load" && cargo build --release --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target/load"); cp "$WORK/target/load/release/load" "$WORK/bin/";;
*) echo "STOP: agave, fang, programs, load" >&2; exit 1;;
esac; done
echo "done: $WORK/bin"
