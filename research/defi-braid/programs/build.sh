#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# build.sh [OUT_DIR] : builds the four on-chain programs of this folder into OUT_DIR (default ../bin/programs), with the platform tools v1.53
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=$(mkdir -p "${1:-$here/../bin/programs}" && cd "${1:-$here/../bin/programs}" && pwd)
command -v cargo-build-sbf > /dev/null || { echo "STOP: cargo-build-sbf is missing: install the Solana platform tools" >&2; exit 1; }
for package in braid-token braid-venues braid-router braid-arb; do
  RUSTC_WRAPPER='' cargo-build-sbf --tools-version v1.53 --manifest-path "$here/$package/Cargo.toml" --sbf-out-dir "$out"
  test -s "$out/${package//-/_}.so"
done
rm -f "$out"/*-keypair.json
sha256sum "$out"/braid_*.so
