#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# setup.sh [PART ...] : fetches and builds what this folder needs, into programs/ and bin/
#
#   ./setup.sh               programs generator runners
#   ./setup.sh programs      the nine deployed programs, from a public RPC node, and the router of router/. Every SHA-256 has to be the one in programs.sha256
#   ./setup.sh generator     storm-gen: makes the transactions with the crates of Agave 4.5.1 as published, and writes the window
#   ./setup.sh runners       agave, reread and spin.so, and fang if there is Bazel: ../one-hour/setup.sh builds those that ../one-hour/bin lacks, and bin/ gets links to them
#   ./setup.sh emberdancer   links an Emberdancer that you have built into bin/ (emberdancer/README.md). Needs EMBERDANCER_DIR and TRJITT_LIB
#
#   JOBS=N    compiler jobs (default: all processors)     OFFLINE=1  no network for cargo. The programs have to be in programs/ already
#   WORK=DIR  compiler output (default work)              BIN=DIR    the finished programs (default bin)
#   HOUR=DIR  another copy of ../one-hour                 SOLANA_RPC_URL  where the deployed programs come from (default: the public node of mainnet-beta)
#
# Needs bash, Python 3.10, Rust 1.100.1, cargo-build-sbf with the platform tools v1.53, and what ../one-hour/setup.sh names.
# Nothing is written outside WORK, BIN and programs/, except what cargo and rustup keep in their own caches and what ../one-hour/setup.sh writes in its folder.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# setup.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); HOUR=$(cd "${HOUR:-$HERE/../one-hour}" && pwd); RUST=1.100.1
WORK=${WORK:-$HERE/work}; BIN=${BIN:-$HERE/bin}; mkdir -p "$WORK" "$BIN"; WORK=$(cd "$WORK" && pwd); BIN=$(cd "$BIN" && pwd)
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$HOME/.local/share/solana/install/active_release/bin:$PATH" JOBS=${JOBS:-$(nproc)} OFFLINE=${OFFLINE:-0}
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
command -v cargo > /dev/null || die "cargo is missing, see https://rustup.rs"

programs(){
  mkdir -p "$HERE/programs"
  [ -f "$HERE/programs/storm_router.so" ] || CARGO_TARGET_DIR="$WORK/router" "$HERE/router/build.sh" "$HERE/programs"
  python3 "$HERE/fetch_programs.py" "$HERE/programs"
}
generator(){
  local net=(); [ "$OFFLINE" != 1 ] || net=(--offline)
  echo "== storm-gen"
  (cd "$HERE/generator" && cargo build --release --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target")
  cp "$WORK/target/release/storm-gen" "$BIN/storm-gen.new"; mv "$BIN/storm-gen.new" "$BIN/storm-gen"
}
runners(){ # ../one-hour builds into its own folders, whatever WORK and BIN are here
  local parts=() x
  [ -x "$HOUR/bin/reread" ] || parts+=(data)
  [ -x "$HOUR/bin/agave" ] && [ -e "$HOUR/bin/spin.so" ] || parts+=(agave)
  if [ ! -x "$HOUR/bin/fang" ]; then
    if command -v "${BAZEL:-bazel}" > /dev/null; then parts+=(fang); else echo "NOTE: no Bazel here, so fang is not built (../one-hour/setup.sh fang)"; fi
  fi
  [ ${#parts[@]} = 0 ] || env -u WORK -u BIN "$HOUR/setup.sh" "${parts[@]}"
  for x in agave fang reread spin.so; do [ ! -e "$HOUR/bin/$x" ] || ln -sfn "$HOUR/bin/$x" "$BIN/$x"; done
}
emberdancer(){
  [ -n "${EMBERDANCER_DIR:-}" ] && [ -n "${TRJITT_LIB:-}" ] || die "name the source tree of Emberdancer in EMBERDANCER_DIR and libleansvm_jit.so in TRJITT_LIB (emberdancer/README.md)"
  [ -n "$(find "$EMBERDANCER_DIR/build" -path '*/unit-test/test_replay_multitile' -type f 2> /dev/null | head -1)" ] || die "no unit-test/test_replay_multitile under $EMBERDANCER_DIR/build (emberdancer/README.md)"
  [ -f "$TRJITT_LIB" ] || die "$TRJITT_LIB is no file"
  ln -sfn "$(realpath "$EMBERDANCER_DIR")" "$BIN/emberdancer-tree"; ln -sfn "$(realpath "$TRJITT_LIB")" "$BIN/libleansvm_jit.so"; ln -sfn "$HERE/emberdancer/run.sh" "$BIN/emberdancer"
}
for part in "${@:-programs generator runners}"; do for p in $part; do
  case $p in
    programs|generator|runners|emberdancer) $p;;
    *) die "no part called $p";;
  esac
done; done
echo "done: $(cd "$BIN" && ls | tr '\n' ' ')"
