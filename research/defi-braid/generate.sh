#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# generate.sh [WINDOW [BLOCKS]] : makes the state and the blocks, lets stock Agave 4.5.1 write down the results, and checks the window
#
#   ./generate.sh                     windows/defi-braid, 64 blocks
#   ./generate.sh windows/short 16    the first 16 of them
#
# WINDOW may not exist before. The steps:
#   1. defi-braid-gen builds the bank before the first block and the blocks, and writes an unsealed window (../one-hour/data/FORMAT.md)
#   2. ../one-hour/data/parenthash.py computes the bank hash before the first block again
#   3. bin/agave replays the window on one core and records every bank hash and receipt; defi-braid-gen writes them into the window and seals it
#   4. bin/reread, which shares no code with a replay program, checks every block: signatures, hashes, lookups, nonces, fees
#
# BIN, WORK and HOUR as in setup.sh.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# generate.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); HOUR=$(cd "${HOUR:-$HERE/../one-hour}" && pwd)
BIN=${BIN:-$HERE/bin}; WORK=${WORK:-$HERE/work}
OUT=${1:-$HERE/windows/defi-braid}; BLOCKS=${2:-64}
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
for x in defi-braid-gen agave reread; do [ -x "$BIN/$x" ] || die "$BIN/$x is missing, see setup.sh"; done
[ -f "$BIN/programs/braid_venues.so" ] || die "$BIN/programs has no programs, see setup.sh"
[ ! -e "$OUT" ] && [ ! -L "$OUT" ] || die "$OUT exists already. Name a new folder, or remove it"
mkdir -p "$WORK" "$(dirname "$OUT")"
RUN=$(mktemp -d "$WORK/record.XXXXXX"); trap 'rm -rf "$RUN"' EXIT

echo "== 1/4 the state before the first block, and $BLOCKS blocks"
"$BIN/defi-braid-gen" init "$BIN/programs" "$OUT" "$BLOCKS"
echo "== 2/4 the bank hash before the first block"
python3 "$HOUR/data/parenthash.py" "$OUT/parent"
echo "== 3/4 bank hashes and receipts, from stock Agave 4.5.1 on one core"
"$BIN/agave" "$OUT" --engine=serial --files="$RUN/files" --record="$RUN/record" > "$RUN/log" 2>&1 || { grep -v '^RESULT ' "$RUN/log" >&2; die "the recording replay did not end well"; }
"$BIN/defi-braid-gen" finalize "$OUT" "$RUN/record"
(cd "$OUT" && sha256sum --check --quiet SHA256SUMS)
echo "== 4/4 the independent reader"
"$BIN/reread" check "$OUT" threads=6 signatures=1
echo "== SHA-256 of SHA256SUMS: $(sha256sum < "$OUT/SHA256SUMS" | cut -d' ' -f1)"
