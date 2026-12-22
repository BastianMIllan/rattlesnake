#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# setup.sh [ENGINE ...] : builds the programs of the race from the published crates and the patches in this folder
#
#   ./setup.sh                      agave agave-next lean-svm-jit trjitt rattlesnake
#   ./setup.sh agave rattlesnake    only these
#   ./setup.sh agave-parrot         Agave with Anza's experimental branch parrot/perf of solana-sbpf, measured after the race
#   ./setup.sh controls             also agave and rattlesnake with Agave's own allocator (jemalloc)
#
#   OFFLINE=1   no network: crates from the local cargo cache only, other sources must already be in work/src
#   RACED=1     exactly the raced replay program, which only knows the processors 14,16,18,20,22,24 (without replay/other-machine.patch)
#   LTO=1       link-time optimisation over all crates, one codegen unit: a control that was run after the race. The programs go to bin-lto
#   BUILD=0     stop after the sources are written and checked, compile nothing
#   WORK=DIR    where sources and compiler output go (default: work, about 6 GB)     BIN=DIR  the finished programs (default: bin)
#   JOBS=N      compiler jobs (default: all processors)     TRJITT_LIB=FILE  a finished libleansvm_jit.so instead of building it with Lean
#
# Needs bash, patch, tar, git, curl, python3, a C compiler (we had gcc and clang), make, perl (for OpenSSL) and rustc 1.100.1. trjitt also needs elan (Lean 4.36.0)
# and about an hour more. If the clock of the machine jumps, the build of OpenSSL can stop ("modification time in the future"): start setup.sh again.
# Nothing is written outside WORK and BIN, except what cargo, rustup and elan keep in their own caches.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# setup.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
LTO=${LTO:-0}; WORK=${WORK:-$HERE/work}; BIN=${BIN:-$HERE/bin$([ "$LTO" != 1 ] || echo -lto)}; OFFLINE=${OFFLINE:-0}; RACED=${RACED:-0}; BUILD=${BUILD:-1}; JOBS=${JOBS:-$(nproc)}
CARGO_HOME=${CARGO_HOME:-$HOME/.cargo}; RUST=1.100.1
export PATH="$CARGO_HOME/bin:$HOME/.elan/bin:$PATH"
say(){ printf '%s\n' "$*"; }
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
is(){ echo "$2  $1" | sha256sum -c --status -; } # FILE SHA256
mkdir -p "$WORK/crates" "$WORK/src" "$BIN"; WORK=$(cd "$WORK" && pwd); BIN=$(cd "$BIN" && pwd)

crate(){ # NAME VERSION SHA256 DIR : a fresh copy of a published crate, checked against the checksum in the crates.io index
  local f="$1-$2.crate" p
  p=$(ls "$CARGO_HOME"/registry/cache/*/"$f" 2>/dev/null | head -1 || true)
  if [ -z "$p" ]; then
    p="$WORK/crates/$f"
    if [ ! -f "$p" ]; then
      [ "$OFFLINE" = 1 ] && die "$f is not in the cargo cache and OFFLINE=1"
      curl -fsSL --retry 3 -o "$p.part" "https://static.crates.io/crates/$1/$2/download"; mv "$p.part" "$p"
    fi
  fi
  is "$p" "$3" || die "$p is not the published $1 $2"
  mkdir -p "$4"; tar -xzf "$p" -C "$4" --strip-components=1
}
file(){ # NAME URL SHA256 : one file of somebody else's repository, in work/src
  local p="$WORK/src/$1"
  if [ ! -f "$p" ]; then
    [ "$OFFLINE" = 1 ] && die "OFFLINE=1 and $p is missing, it comes from $2"
    curl -fsSL --retry 3 -o "$p.part" "$2"; mv "$p.part" "$p"
  fi
  is "$p" "$3" || die "$p has another hash than the file that was used here"
}
clone(){ # NAME URL COMMIT : somebody else's repository at the raced commit, in work/src
  local p="$WORK/src/$1"
  if [ ! -d "$p/.git" ]; then
    [ "$OFFLINE" = 1 ] && die "OFFLINE=1 and $p is missing: put a clone of $2 there"
    git clone --quiet "$2" "$p"
  fi
  [ "$(git -C "$p" rev-parse HEAD)" = "$3" ] || git -C "$p" checkout --quiet "$3"
}

tree(){ # ENGINE : work/ENGINE/patch (changed crates) and work/ENGINE/bank (replay program), equal to what the raced program was built from
  local e=$1 E="$HERE/engines/$1" T="$WORK/$1" d n v s f mark
  [ -d "$E" ] || die "no contestant called $e"
  mark=$(cd "$HERE"; { find setup.sh "engines/$e" replay -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum; echo "RACED=$RACED"; } | sha256sum)
  if [ "$(cat "$T/complete" 2>/dev/null)" = "$mark" ]; then say "== $e: the sources are there already (delete $T to write them again)"; return; fi
  say "== $e: sources"; rm -rf "$T"; mkdir -p "$T/patch" "$T/bank"
  while read -r d n v s; do
    case "$d" in '#'*|'') continue;; esac
    crate "$n" "$v" "$s" "$T/patch/$d"
    if [ -f "$E/patches/$d.patch" ]; then patch -s -p1 -F0 --no-backup-if-mismatch -d "$T/patch/$d" < "$E/patches/$d.patch"; fi
  done < "$E/crates.txt"
  cp -r "$E/files/." "$T/patch/"
  case $e in
    lean-svm-jit) # the engine itself, and the adapter of its authors, which is compiled in but not used in the race
      clone lean-svm-jit https://github.com/aeyakovenko/lean-svm-jit ec0f91e5554dedd1ac675e524960830e1af5ca2e
      file lean_jit.rs https://raw.githubusercontent.com/aeyakovenko/sbpf/7cab76ec924d43ffaeb3dd5c3e71045959bfbf60/src/lean_jit.rs 5f22dd46abc680d61e952b323ea1f5b160271d6a12d3de1044c6d0c1257e7314
      cp "$WORK/src/lean_jit.rs" "$T/patch/sbpf/src/lean_authors.rs"; patch -s -F0 --no-backup-if-mismatch "$T/patch/sbpf/src/lean_authors.rs" "$E/patches/lean_authors.rs.patch";;
    agave-parrot) # the branch parrot/perf of solana-sbpf: the files that its Cargo.toml would publish, and the clock of the race
      clone anza-sbpf https://github.com/anza-xyz/sbpf 927ed7ed277d29e9d920554a37941e318399f49b
      git -C "$WORK/src/anza-sbpf" archive 927ed7ed277d29e9d920554a37941e318399f49b Cargo.toml LICENSE-APACHE LICENSE-MIT README.md src benches examples tests | tar -x -C "$T/patch/sbpf"
      patch -s -p1 -F0 --no-backup-if-mismatch -d "$T/patch/sbpf" < "$E/patches/sbpf.patch";;
    trjitt)
      clone trjitt https://github.com/emberian/trjitt 07b430f6ffdf41b4d631d20aa6b7232373addcc5
      git -C "$WORK/src/trjitt" show HEAD:scripts/validator-bench/trjitt_023.rs > "$T/patch/sbpf/src/trjitt_jit.rs"
      is "$T/patch/sbpf/src/trjitt_jit.rs" 719ac587eccf3e6e7acbb3a54cb5c61555581cb53904f6730d88c02eef12458c || die "trjitt_023.rs has another hash"
      patch -s -F0 --no-backup-if-mismatch "$T/patch/sbpf/src/trjitt_jit.rs" "$E/patches/trjitt_jit.rs.patch";;
    rattlesnake) ln -s sbpf-ceil "$T/patch/sbpf";;
  esac
  cp "$HERE/replay/Cargo.toml" "$HERE/replay/Cargo.lock" "$T/bank/"; cp -r "$HERE/replay/src" "$T/bank/"
  # types.rs is a part of a file of Agave (private there), taken out of the published crate
  rm -rf "$WORK/runtime"; crate solana-runtime 4.5.1 2482f1d811564544599d1eae57327bd5c4cbd335d64ebf9647b69a72a67601cb "$WORK/runtime"
  { echo "// Agave 4.5.1 serde_snapshot/status_cache.rs, exact local wire mirror and conversions. Apache-2.0."
    sed -n 135,546p "$WORK/runtime/src/serde_snapshot/status_cache.rs"; } > "$T/bank/src/types.rs"; rm -rf "$WORK/runtime"
  if [ -f "$E/replay.patch" ]; then patch -s -p1 -F0 --no-backup-if-mismatch -d "$T/bank" < "$E/replay.patch"; fi
  if [ -d "$E/replay-files" ]; then cp -r "$E/replay-files/." "$T/bank/"; fi
  # two marks that cargo leaves in unpacked crates: kept exactly where the raced tree had them, so that the fingerprint over all files fits
  (cd "$T/patch"; find . -type f -name '.cargo*' | while read -r f; do grep -qF "  $f" "$E/patch.sha256" || rm "$f"; done
   sed -n 's/^[0-9a-f]*  //p' "$E/patch.sha256" | grep '/\.cargo-ok$' | while read -r f; do [ -f "$f" ] || printf '{"v":1}' > "$f"; done)
  (cd "$T/patch"; sha256sum -c --quiet "$E/patch.sha256") || die "$e: the patched crates differ from the raced ones"
  (cd "$T/bank"; sha256sum -c --quiet "$E/bank.sha256") || die "$e: the replay program differs from the raced one"
  [ "$(find "$T/patch" -type f | wc -l)" = "$(wc -l < "$E/patch.sha256")" ] || die "$e: a file too many in $T/patch"
  say "   $(wc -l < "$E/patch.sha256") files of the changed crates and $(wc -l < "$E/bank.sha256") files of the replay program equal the lists in engines/$e"
  if [ "$RACED" != 1 ]; then patch -s -p1 -F0 --no-backup-if-mismatch -d "$T/bank" < "$HERE/replay/other-machine.patch"; fi
  echo "$mark" > "$T/complete"
}
jemalloc(){ # ENGINE : the same with the allocator that Agave ships with
  local T="$WORK/$1-jemalloc" s=tikv-jemalloc-sys v=0.6.0+5.3.0-1-ge13ca993e8ccb9ba9847cc330696e02839f328f7
  tree "$1"; if [ "$(cat "$T/complete" 2>/dev/null)" = "$(cat "$WORK/$1/complete")" ]; then return; fi
  [ -d "$WORK/src/$s-$v" ] || crate $s $v cd3c60906412afa9c2b5b5a48ca6a5abe5736aec9eb48ad05037a677e52e4e2d "$WORK/src/$s-$v"
  [ -d "$WORK/src/tikv-jemallocator-0.6.0" ] || crate tikv-jemallocator 0.6.0 4cec5ff18518d81584f477e9bfdf957f5bb0979b0bac3af4ca30b5b3ae2d2865 "$WORK/src/tikv-jemallocator-0.6.0"
  rm -rf "$T"; mkdir -p "$T"; ln -s "../$1/patch" "$T/patch"; cp -r "$WORK/$1/bank" "$T/bank"; patch -s -p1 -F0 --no-backup-if-mismatch -d "$T/bank" < "$HERE/engines/$1/jemalloc.patch"
  cp "$WORK/$1/complete" "$T/complete"
}
build(){ # TREE FEATURE : compile, copy to bin/TREE
  local net=() p=release; [ "$OFFLINE" != 1 ] || net=(--offline); [ "$LTO" != 1 ] || p=fat
  say "== $1: compiling"
  (cd "$WORK/$1/bank" && cargo build --profile $p --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target" --features "$2")
  cp "$WORK/target/$p/ceiling-bank" "$BIN/$1.new"; mv "$BIN/$1.new" "$BIN/$1"; say "   $BIN/$1"
}
library(){ # libleansvm_jit.so of trjitt, built as for the race: Lean 4.36.0 and six repaired proofs in four files (the author names 4.37.0-rc2)
  local s="$WORK/src/trjitt" p="$HERE/engines/trjitt/lean-4.36-proof-repairs.patch"
  if [ -n "${TRJITT_LIB:-}" ]; then cp "$TRJITT_LIB" "$BIN/libleansvm_jit.so"; return; fi
  if [ -f "$BIN/libleansvm_jit.so" ]; then return; fi
  if [ -f "$HERE/bin/libleansvm_jit.so" ]; then cp "$HERE/bin/libleansvm_jit.so" "$BIN/"; return; fi
  command -v lake > /dev/null || { say "   no Lean here (elan): trjitt is left out. Its library is missing in $BIN"; return 1; }
  if git -C "$s" apply --check "$p" 2> /dev/null; then git -C "$s" apply "$p"; fi
  (cd "$s" && LAKE_NO_CACHE=true lake --no-ansi --no-cache build libleansvm_jit); cp "$s/.lake/build/lib/libleansvm_jit.so" "$BIN/"
}

all=(); controls=0
for x in "$@"; do if [ "$x" = controls ]; then controls=1; else all+=("$x"); fi; done
[ ${#all[@]} -gt 0 ] || all=(agave agave-next lean-svm-jit trjitt rattlesnake)
for x in patch tar git curl python3 cc make perl sha256sum; do command -v $x > /dev/null || die "$x is missing"; done
if [ "$BUILD" = 1 ]; then
  command -v cargo > /dev/null || die "cargo is missing, see https://rustup.rs"
  if [ "$(rustc -V | cut -d' ' -f2)" != $RUST ]; then
    if command -v rustup > /dev/null && { rustup run $RUST rustc -V > /dev/null 2>&1 || { [ "$OFFLINE" != 1 ] && rustup toolchain install $RUST --profile minimal; }; }; then export RUSTUP_TOOLCHAIN=$RUST
    else say "NOTE: the race was built with rustc $RUST, here is $(rustc -V)"; fi
  fi
fi
for e in "${all[@]}"; do tree "$e"; done
if [ $controls = 1 ]; then for e in agave rattlesnake; do jemalloc $e; done; fi
[ "$BUILD" = 1 ] || { say "sources are in $WORK, nothing compiled (BUILD=0)"; exit 0; }
for e in "${all[@]}"; do
  if [ "$e" = trjitt ]; then library || continue; fi
  build "$e" fastalloc
done
if [ $controls = 1 ]; then for e in agave rattlesnake; do build $e-jemalloc jemalloc; done; fi
say "done: $(ls "$BIN" | tr '\n' ' ')"
