#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# build.sh ENGINE [NAME] : builds the two test programs, stakes and open, with the sources of an engine
#
#   ENGINE   a folder with the sources: ENGINE/rattlesnake (the crates that the engine changes) and ENGINE/replay/Cargo.toml, whose section [patch.crates-io]
#            names them. It's only read
#   NAME     what this version is called from now on, and the folder of its programs: work/NAME. Without it that is the name of the folder ENGINE, or of the one
#            around it if ENGINE is called fang, as in ../engines/work/deepseek-first/fang
#
#   JOBS=N     compiler jobs (default: all processors)
#   WORK=DIR   sources, compiler output and programs (default work). Up to 3 GB for the published crates, and about 1 GB more for each engine
#   OFFLINE=1  no network, only crates that cargo has already
#
# Needs bash, a C compiler, make, perl (for OpenSSL), python3 and Rust 1.100.1. If rustup is there and this version isn't, it gets installed.
set -euo pipefail
case "${1:-}" in -h|--help|'') sed -n '/^# build.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
[ $# -le 2 ] || { echo "usage: build.sh ENGINE [NAME]" >&2; exit 2; }
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); RUST=1.100.1
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
ENGINE=$(cd "$1" && pwd) || die "no folder $1"
NAME=${2:-$(basename "${ENGINE%/fang}")}; [[ $NAME =~ ^[A-Za-z0-9._-]+$ && $NAME != target ]] || die "a name has letters, digits, and . _ -"
[ -d "$ENGINE/rattlesnake/patch/solana-runtime" ] && [ -f "$ENGINE/replay/Cargo.toml" ] || die "$1 has no rattlesnake/patch/solana-runtime or no replay/Cargo.toml"
mkdir -p "${WORK:=$HERE/work}"; WORK=$(cd "$WORK" && pwd); W=$WORK/$NAME
if [ "$(rustc -V | cut -d' ' -f2)" != $RUST ]; then
  if command -v rustup > /dev/null && { rustup run $RUST rustc -V > /dev/null 2>&1 || { [ "${OFFLINE:-0}" != 1 ] && rustup toolchain install $RUST --profile minimal; }; }; then export RUSTUP_TOOLCHAIN=$RUST
  else echo "NOTE: our programs were built with rustc $RUST, here is $(rustc -V)"; fi
fi
net=(); [ "${OFFLINE:-0}" != 1 ] || net=(--offline)

# A copy of the sources with the time of now. Cargo goes by the time of a file, and would take an older version for one that it has built already
[ ! -d "$W/source" ] || find "$W/source" -delete
mkdir -p "$W/source"; cp -r "$ENGINE/rattlesnake" "$HERE/src" "$HERE/feature-id.txt" "$HERE/Cargo.lock" "$W/source/"
{ cat "$HERE/Cargo.toml"; echo; sed -n '/^\[patch.crates-io\]/,$p' "$ENGINE/replay/Cargo.toml" | sed 's#"\.\./rattlesnake#"rattlesnake#g'; } > "$W/source/Cargo.toml"
grep -q '^solana-runtime = { path = "rattlesnake/' "$W/source/Cargo.toml" || die "replay/Cargo.toml doesn't take solana-runtime from rattlesnake/"
cd "$W/source"
start=$(date +%s)
cargo build "${net[@]}" -j "${JOBS:-$(nproc)}" --target-dir "$WORK/target" > "$W/build.log" 2>&1 || { tail -40 "$W/build.log" >&2; die "it doesn't compile, see $W/build.log"; }
# An engine may bring crates of its own in place of published ones. Cargo changes the lock file for that, but it may not choose any other published crate
python3 - "$HERE/Cargo.lock" Cargo.lock <<'P'
import re, sys
a, b = ({(m[1], m[2], m[3]) for m in re.finditer(r'name = "(.*)"\nversion = "(.*)"\nsource = .*\nchecksum = "(.*)"', open(f).read())} for f in sys.argv[1:])
if b - a: sys.exit('STOP: cargo chose published crates that are not in our Cargo.lock: %s' % sorted(x[:2] for x in b - a))
P
cp -f "$WORK/target/debug/stakes" "$WORK/target/debug/open" "$W/"
echo "$NAME: built in $(($(date +%s) - start)) s, $("$W/stakes" list | wc -l) and $("$W/open" list | wc -l) chains"
