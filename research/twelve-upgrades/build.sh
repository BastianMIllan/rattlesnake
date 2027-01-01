#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# build.sh [PART ...] : builds the programs of this experiment into bin/
#
#   ./build.sh             agave and twelve
#   ./build.sh agave       agave: the replay program with Agave 4.5.1 as published. It has Anza's code of all twelve upgrades, switched off
#   ./build.sh twelve      twelve: Fang without Anza's code of the twelve (engine/without), and with what the four AIs built instead (engine/joined.patch)
#   ./build.sh choices     choices: a test copy of twelve with five choices of Anza as switches (engine/choices.patch). See README.md
#   ./build.sh without     without: Fang with the twelve taken out and nothing put in
#   ./build.sh ai-0670     what one AI handed in, on the engine that it was given. Also ai-loader, ai-runtime, ai-last
#   ./build.sh tests       runs the tests that the four AIs wrote, each in the engine that this AI handed in. Or only some: TESTS="0670 last". loader took 23 minutes here
#   ./build.sh text        downloads the twelve official texts, and checks that they're the ones that the AIs got
#   ./build.sh sources     only puts the sources of twelve together, in work/fang. Also sources-choices, sources-ai-0670 and so on
#
#   JOBS=N   compiler jobs (default: all processors). One job needs up to 6 GB of memory at the end
#   WORK=DIR sources and compiler output, up to 6 GB, with the tests 10 GB (default work)      BIN=DIR the finished programs (default bin)
#   OFFLINE=1  no network, only crates that cargo has already            BAZEL=PROGRAM  default bazel
#
# Needs what research/nasdaq-day/build.sh needs: bash, patch, curl, a C compiler, make, perl, python3, Rust 1.100.1, and for everything but `agave` and `tests` also
# Bazel, and Rattle next to this repository, built as the main README says.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# build.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); ROOT=$HERE; until [ -f "$ROOT/MODULE.bazel" ] || [ "$ROOT" = / ]; do ROOT=$(dirname "$ROOT"); done
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
DAY=$ROOT/research/nasdaq-day; [ -x "$DAY/build.sh" ] || die "this folder has to lie in the repository rattlesnake, it uses research/nasdaq-day"
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo}; export PATH="$CARGO_HOME/bin:$PATH" JOBS=${JOBS:-$(nproc)} OFFLINE=${OFFLINE:-0}
mkdir -p "${WORK:=$HERE/work}" "${BIN:=$HERE/bin}"; WORK=$(cd "$WORK" && pwd); BIN=$(cd "$BIN" && pwd)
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
# into FROM TO : makes TO the same as FROM. Only files with other contents are written, with the time of now: cargo goes by the time, and wouldn't see a change to an older file
into(){
  mkdir -p "$2"; local f
  (cd "$2" && find . \( -type f -o -type l \) -print) | while IFS= read -r f; do [ -e "$1/$f" ] || [ -L "$1/$f" ] || rm -f "${2:?}/$f"; done
  (cd "$1" && find . -type l -print) | while IFS= read -r f; do mkdir -p "$(dirname "$2/$f")"; ln -sfn "$(readlink "$1/$f")" "$2/$f"; done
  (cd "$1" && find . -type f -print) | while IFS= read -r f; do cmp -s "$1/$f" "$2/$f" || { mkdir -p "$(dirname "$2/$f")"; cp "$1/$f" "$2/$f"; touch "$2/$f"; }; done
}
fresh(){ [ ! -d "$1" ] || find "${1:?}" -delete; mkdir -p "$1"; }
# sources WHAT : the sources of agave, or of Fang with one of the variants
sources(){
  local new=$WORK/new f n k s; fresh "$new"; "$DAY/tools/sources.sh" "$new"
  use "$new/agave" "$ROOT/research/blind-upgrade/engine/activate.patch"; into "$new/agave/replay" "$WORK/agave/replay"; into "$new/card" "$WORK/card"
  if [ "$1" != agave ]; then
    f=$new/fang; use "$f" "$ROOT/research/blind-upgrade/engine/activate.patch"      # --activate: an upgrade is on from the first block
    for n in agave-feature-set solana-svm-feature-set solana-bpf-loader-program solana-compute-budget; do crate $n "$new/agave/replay/Cargo.lock" "$f/rattlesnake/patch/$n"; done
    k=4; case $1 in ai-0670) k=1;; ai-loader) k=2;; ai-runtime) k=3;; esac
    for s in "$HERE"/engine/without/*.patch; do [ "$(basename "$s" | cut -c1)" -gt $k ] || use "$f" "$s"; done
    case $1 in without) ;; ai-*) use "$f" "$HERE/ai/${1#ai-}/upgrade.patch";; *) use "$f" "$HERE/engine/joined.patch";; esac
    [ "$1" != choices ] || use "$f" "$HERE/engine/choices.patch"
    for n in rattlesnake replay; do into "$f/$n" "$WORK/fang/$n"; done
  fi
  find "${new:?}" -delete
}
day(){ WORK=$WORK BIN=$1 SOURCES=0 "$DAY/build.sh" "$2"; }

[ $# -gt 0 ] || set -- agave twelve
for p in "$@"; do
  echo "== $p"
  case $p in
    text) mkdir -p "$WORK/text"; while read -r sum file; do
        curl -fsSL --retry 3 -o "$WORK/text/$file" "https://raw.githubusercontent.com/solana-foundation/solana-improvement-documents/$(cat "$HERE/ai/text.commit")/proposals/$file"
      done < "$HERE/ai/text.sha256"; (cd "$WORK/text" && sha256sum -c "$HERE/ai/text.sha256");;
    agave) sources agave; day "$BIN" agave;;
    sources) sources twelve;;
    sources-*) sources "${p#sources-}";;
    twelve|choices|without|ai-0670|ai-loader|ai-runtime|ai-last) sources "$p"; day "$WORK/out" fang; cp -f "$WORK/out/fang" "$BIN/$p";;
    tests) net=(); [ "$OFFLINE" != 1 ] || net=(--offline)
      for a in ${TESTS:-0670 loader runtime last}; do
        sources "ai-$a"; t=$(basename "$(dirname "$(ls "$HERE/ai/$a"/*/Cargo.toml)")"); into "$HERE/ai/$a/$t" "$WORK/fang/$t"; echo "== $t"
        (cd "$WORK/fang/$t" && cargo test --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target/tests")
      done;;
    *) die "no part called $p";;
  esac
done
echo "done: $(cd "$BIN" && ls | tr '\n' ' ')"
