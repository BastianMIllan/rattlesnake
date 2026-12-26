#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# build.sh : makes bin/replay, the replay program of ../one-hour/replay with switch.rs in it
#
#   JOBS=N   compiler jobs (default: all processors)      OFFLINE=1  no network, only crates that cargo has already
#   WORK=DIR sources and compiler output (default work)   PROFILE=quick  a shorter build, a slower program
#
# Needs Linux on x86-64, a C compiler, make, perl (for OpenSSL), patch and Rust 1.100.1.
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); WORK=${WORK:-$HERE/work}; mkdir -p "$WORK" "$HERE/bin"; WORK=$(cd "$WORK" && pwd)
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"; P=${PROFILE:-fat}; net=(); [ "${OFFLINE:-0}" != 1 ] || net=(--offline)
if [ "$(rustc -V | cut -d' ' -f2)" != 1.100.1 ]; then export RUSTUP_TOOLCHAIN=1.100.1; fi
[ ! -d "$WORK/replay" ] || find "$WORK/replay" -delete
cp -r "$HERE/../one-hour/replay" "$WORK/replay"; cp "$HERE/switch.rs" "$WORK/replay/src/switch.rs"
patch -s -p1 -F0 --no-backup-if-mismatch -d "$WORK/replay" < "$HERE/replay.patch"
cd "$WORK/replay"; cargo build --profile "$P" --locked "${net[@]}" -j "${JOBS:-$(nproc)}" --target-dir "$WORK/target"
cp "$WORK/target/$P/replay-hour" "$HERE/bin/replay.new"; mv "$HERE/bin/replay.new" "$HERE/bin/replay"; echo "$HERE/bin/replay is ready"
