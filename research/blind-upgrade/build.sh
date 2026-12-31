#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# build.sh [PART ...] : builds the programs of this experiment into bin/
#
#   ./build.sh           the first four parts
#   ./build.sh agave     agave: the replay program with Agave 4.5.1 as published. It doesn't know SIMD-0706
#   ./build.sh anza      anza: the same with Anza's own SIMD-0706 (engine/anza-16661.patch)
#   ./build.sh blind     blind: Fang with the SIMD-0706 that the AI built from the text alone (ai/upgrade.patch)
#   ./build.sh corrected corrected: the same with the one rule changed that the text leaves out (engine/corrected.patch)
#   ./build.sh tests     runs the 17 tests that the AI wrote for its version
#   ./build.sh text      downloads the official text that the AI got, and checks that it's the same one
#
#   JOBS=N   compiler jobs (default: all processors). One job needs up to 6 GB of memory at the end
#   WORK=DIR sources and compiler output, up to 7 GB (default work)      BIN=DIR the finished programs (default bin)
#   OFFLINE=1  no network, only crates that cargo has already            BAZEL=PROGRAM  default bazel
#
# Needs what research/nasdaq-day/build.sh needs: bash, patch, curl, a C compiler, make, perl, python3, Rust 1.100.1, and for Fang also Bazel, and Rattle next to
# this repository, built as the main README says.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# build.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); DAY=$HERE/../nasdaq-day; RUST=1.100.1
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo}; export PATH="$CARGO_HOME/bin:$PATH" JOBS=${JOBS:-$(nproc)} OFFLINE=${OFFLINE:-0}
mkdir -p "${WORK:=$HERE/work}" "${BIN:=$HERE/bin}"; WORK=$(cd "$WORK" && pwd); BIN=$(cd "$BIN" && pwd)
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
use(){ patch -s -p1 -F0 --no-backup-if-mismatch -d "$1" < "$2"; }
# crate NAME LOCKFILE DIR : a published crate of version 4.5.1 in the new folder DIR, checked against the checksum in the lock file
crate(){
  local f=$1-4.5.1.crate sum p
  sum=$(awk -v n="name = \"$1\"" '$0==n {on=1} on && /^checksum/ {gsub(/"/,"",$3); print $3; exit}' "$2"); [ -n "$sum" ] || die "$1 has no checksum in $2"
  p=$(ls "$CARGO_HOME"/registry/cache/*/"$f" 2> /dev/null | head -1 || true)
  if [ -z "$p" ]; then
    [ "$OFFLINE" != 1 ] || die "$f is not in cargo's cache and OFFLINE=1"
    mkdir -p "$WORK/crates"; p=$WORK/crates/$f; [ -f "$p" ] || { curl -fsSL --retry 3 -o "$p.part" "https://static.crates.io/crates/$1/$f"; mv "$p.part" "$p"; }
  fi
  echo "$sum  $p" | sha256sum -c --quiet || die "$f has another checksum"
  mkdir -p "$3"; tar xzf "$p" --strip-components=1 -C "$3"
}
# local_crates FOLDER PREFIX NAME ... : cargo takes these crates from PREFIX instead of crates.io
local_crates(){
  python3 - "$@" <<'P'
import re, sys
folder, prefix, *names = sys.argv[1:]
lock = open(folder + '/Cargo.lock').read(); toml = open(folder + '/Cargo.toml').read()
for n in names:
    lock, k = re.subn(r'(name = "%s"\nversion = "4\.5\.1"\n)source = .*\nchecksum = .*\n' % re.escape(n), r'\1', lock); assert k == 1, n
if '[patch.crates-io]' not in toml: toml += '\n[patch.crates-io]\n'
toml = toml.replace('[patch.crates-io]\n', '[patch.crates-io]\n' + ''.join('%s = { path = "%s/%s" }\n' % (n, prefix, n) for n in names))
open(folder + '/Cargo.lock', 'w').write(lock); open(folder + '/Cargo.toml', 'w').write(toml)
P
}
text(){
  local url=https://raw.githubusercontent.com/solana-foundation/solana-improvement-documents/44a4406237de1597ce56c1d106161dda950cbc68/proposals/0706-reject-invalid-syscalls.md
  curl -fsSL --retry 3 -o "$WORK/SIMD-0706.md" "$url"; (cd "$WORK" && sha256sum -c "$HERE/ai/text.sha256")
}
sources(){ # the sources of research/nasdaq-day, and in both programs the switch --activate
  "$DAY/tools/sources.sh" "$WORK"; use "$WORK/agave" "$HERE/engine/activate.patch"; use "$WORK/fang" "$HERE/engine/activate.patch"
  local a=${WORK:?}/anza n; names=(agave-feature-set solana-svm-feature-set solana-program-runtime solana-bpf-loader-program solana-runtime solana-syscalls)
  [ ! -d "$a" ] || find "${WORK:?}/anza" -delete; mkdir -p "$a"; cp -r "$WORK/agave/replay" "$a/"
  for n in "${names[@]}"; do crate $n "$WORK/agave/replay/Cargo.lock" "$a/crates/$n"; done
  use "$a/crates" "$HERE/engine/anza-16661.patch"; local_crates "$a/replay" ../crates "${names[@]}"
  for n in agave-feature-set solana-svm-feature-set; do crate $n "$WORK/agave/replay/Cargo.lock" "$WORK/fang/rattlesnake/patch/$n"; done
  use "$WORK/fang" "$HERE/ai/upgrade.patch"; mkdir -p "$WORK/fang/simd0706"; cp -r "$HERE/ai/simd0706/." "$WORK/fang/simd0706/"
}
day(){ WORK=$WORK BIN=$1 SOURCES=0 "$DAY/build.sh" "$2"; }

[ "$*" != text ] || { text; exit; }
sources
for part in "${@:-agave anza blind corrected}"; do for p in $part; do
  echo "== $p"
  case $p in
    text) text;;
    tests) net=(); [ "$OFFLINE" != 1 ] || net=(--offline); (cd "$WORK/fang/simd0706" && cargo test --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target/tests");;
    agave) day "$BIN" agave;;
    anza) # as research/nasdaq-day/build.sh does it for agave
      if [ "$(rustc -V | cut -d' ' -f2)" != $RUST ] && command -v rustup > /dev/null; then export RUSTUP_TOOLCHAIN=$RUST; fi
      net=(); [ "$OFFLINE" != 1 ] || net=(--offline)
      (cd "$WORK/anza/replay" && cargo build --profile fat --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target/anza"); cp -f "$WORK/target/anza/fat/replay-hour" "$BIN/anza";;
    blind) day "$WORK/out" fang; cp -f "$WORK/out/fang" "$BIN/blind";;
    corrected) use "$WORK/fang" "$HERE/engine/corrected.patch"; day "$WORK/out" fang; cp -f "$WORK/out/fang" "$BIN/corrected"
      patch -s -R -p1 -F0 --no-backup-if-mismatch -d "$WORK/fang" < "$HERE/engine/corrected.patch";;
    *) die "no part called $p";;
  esac
done; done
echo "done: $(cd "$BIN" && ls | tr '\n' ' ')"
