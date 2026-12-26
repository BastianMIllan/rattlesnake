#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# generate.sh [WINDOW [BLOCKS [SEED]]] : makes the blocks from a seed, lets stock Agave 4.5.1 write down the results, and checks the window from four sides
#
#   ./generate.sh                                         windows/complected, 64 blocks, the public seed 0x5eed202612240001
#   ./generate.sh windows/long 512                        the same seed, 512 blocks
#   ./generate.sh windows/other 64 0x0123456789abcdef     another seed
#
# It writes three folders, and none of them may exist before:
#   WINDOW           the window (../one-hour/data/FORMAT.md)
#   WINDOW.fixture   the same signed transactions as a fixture (README.md, "The fixture"), with the results of the generator's own bank
#   WINDOW.seeded    the fixture as it is without a window: its blockhashes come from the seed, not from the entries
# The steps:
#   1. storm-gen builds each transaction from the state that its sender would have seen, runs it in Agave's bank, and writes the fixture and the unsealed window
#   2. ../one-hour/data/parenthash.py computes the bank hash before the first block again
#   3. bin/agave replays the window on one core and records every bank hash and receipt; storm-gen writes them into the window and seals it
#   4. bin/reread, which shares no code with a replay program, checks every block: signatures, hashes, lookups, nonces, fees
#   5. verify_receipts.py, in plain Python, checks both fixtures and their signatures
#   6. compare_window.py compares the window with the fixture transaction by transaction: the signed bytes, and the four fields that both receipts have
#
# BIN, WORK and HOUR as in setup.sh.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# generate.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); HOUR=$(cd "${HOUR:-$HERE/../one-hour}" && pwd)
BIN=${BIN:-$HERE/bin}; WORK=${WORK:-$HERE/work}
OUT=${1:-$HERE/windows/complected}; BLOCKS=${2:-64}; SEED=${3:-0x5eed202612240001}
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
for x in storm-gen agave reread; do [ -x "$BIN/$x" ] || die "$BIN/$x is missing, see setup.sh"; done
for path in "$OUT" "$OUT.fixture" "$OUT.seeded"; do [ ! -e "$path" ] && [ ! -L "$path" ] || die "$path exists already. Name a new folder, or remove the three"; done
mkdir -p "$WORK" "$(dirname "$OUT")"
RUN=$(mktemp -d "$WORK/record.XXXXXX"); trap 'rm -rf "$RUN"' EXIT
python3 "$HERE/fetch_programs.py" "$HERE/programs"

echo "== 1/6 the transactions of $BLOCKS blocks, from seed $SEED"
"$BIN/storm-gen" make "$HERE/programs" "$OUT.fixture" --slots "$BLOCKS" --seed "$SEED" --window-v3 "$OUT"
echo "== 2/6 the bank hash before the first block"
python3 "$HOUR/data/parenthash.py" "$OUT/parent"
echo "== 3/6 bank hashes and receipts, from stock Agave 4.5.1 on one core"
"$BIN/agave" "$OUT" --engine=serial --files="$RUN/files" --record="$RUN/record" > "$RUN/log" 2>&1 || { grep -v '^RESULT ' "$RUN/log" >&2; die "the recording replay did not end well"; }
"$BIN/storm-gen" finalize "$OUT" "$RUN/record"
(cd "$OUT" && sha256sum --check --quiet SHA256SUMS)
echo "== 4/6 the independent reader"
"$BIN/reread" check "$OUT" threads=6 signatures=1
echo "== 5/6 the fixtures"
python3 "$HERE/verify_receipts.py" fixture "$OUT.fixture" "$HERE/programs"
"$BIN/storm-gen" make "$HERE/programs" "$OUT.seeded" --slots "$BLOCKS" --seed "$SEED" > "$RUN/seeded.log"
python3 "$HERE/verify_receipts.py" fixture "$OUT.seeded" "$HERE/programs"
echo "== 6/6 window against fixture"
python3 "$HERE/compare_window.py" "$OUT.fixture" "$OUT" --seeded "$OUT.seeded"
echo "== SHA-256 of SHA256SUMS: $(sha256sum < "$OUT/SHA256SUMS" | cut -d' ' -f1)"
