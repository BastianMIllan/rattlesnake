#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# epochs.sh [PROGRAM ...] : what happens around the change of an epoch. The recorded blocks and the test blocks of check.sh have no such change, and SIMD-0688 and SIMD-0690 act only there.
# The test program epochs/ is built once with Agave 4.5.1 as published and once with the sources of each PROGRAM (default: twelve), and what it prints has to be the same, line for line.
#
#   env    60 chains in which programs are deployed and replaced just before a feature changes what programs may do (SIMD-0688)
#   move  135 chains in which a program of the chain is replaced by a buffer with the right file, a wrong one, or none (SIMD-0690)
#   run    20 chains for SIMD-0268, 0582 and 0683, ten of them without the older SIMD-0449, which mainnet has had since slot 476064000
#
#   JOBS=N compiler jobs        WORK=DIR sources and compiler output (default work), up to 5 GB        OFFLINE=1 only crates that cargo has already
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# epochs.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
ulimit -c 0; HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH" JOBS=${JOBS:-$(nproc)}
mkdir -p "${WORK:=$HERE/work}"; export WORK=$(cd "$WORK" && pwd); O=$WORK/epochs; net=(); [ "${OFFLINE:-0}" != 1 ] || net=(--offline)
! command -v rustup > /dev/null || ! rustup run 1.100.1 rustc -V > /dev/null 2>&1 || export RUSTUP_TOOLCHAIN=1.100.1
[ $# -gt 0 ] || set -- twelve
make(){ # NAME : the test program with the engine NAME -> work/epochs/NAME
  local s=$O/source; mkdir -p "$O/$1"; [ ! -d "$s" ] || find "$s" -delete; mkdir -p "$s/elf"
  cp -r "$HERE/epochs/src" "$HERE/epochs/Cargo.toml" "$HERE/epochs/Cargo.lock" "$s/"; cp "$HERE"/programs/*.so "$s/elf/"
  if [ "$1" != agave ]; then
    "$HERE/build.sh" "sources-$1" > /dev/null; echo >> "$s/Cargo.toml"; sed -n '/^\[patch.crates-io\]/,$p' "$WORK/fang/replay/Cargo.toml" | sed "s#\"\.\./rattlesnake#\"$WORK/fang/rattlesnake#" >> "$s/Cargo.toml"
    grep -q "^solana-runtime = { path = " "$s/Cargo.toml"
  fi
  (cd "$s" && cargo build "${net[@]}" $([ "$1" != agave ] || echo --locked) -j "$JOBS" --target-dir "$WORK/target/epochs") > "$O/$1/build.log" 2>&1 || { tail -30 "$O/$1/build.log"; exit 1; }
  [ "$1" = agave ] || python3 "$HERE/tools/locks.py" "$s/Cargo.lock" "$HERE/epochs/Cargo.lock" "$WORK/fang/replay/Cargo.lock" || exit 1
  cp "$WORK/target/epochs/debug/epochs" "$O/$1/epochs"
}
for p in agave "$@"; do
  make "$p"
  for t in env move run; do (cd "$O/$p" && timeout 1500 ./epochs $t > $t.txt 2> $t.err) || { echo "STOP: $p stopped in $t, see $O/$p/$t.err"; exit 1; }; done
done
for p in "$@"; do for t in env move run; do printf '%s %-4s ' "$p" $t; python3 "$HERE/tools/epcmp.py" "$O/agave/$t.txt" "$O/$p/$t.txt" "${LINES_OF:-0}"; done; done
