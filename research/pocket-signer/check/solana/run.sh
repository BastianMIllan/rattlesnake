#!/bin/bash
# Our reader against Solana's own code (solana-message 6.0.0, the version in Agave 4.5.1).
#   ./run.sh [N]    N = how many damaged messages on top of the recorded ones, 300000 without a number
# Run ../../build.sh first. Needs Rust; cargo gets Solana's code from crates.io.
set -euo pipefail
cd "$(dirname "$0")"; ulimit -c 0; N=${1:-300000}; PARTS=12; W=$(mktemp -d); trap 'rm -rf "$W"' EXIT
READER=$PWD/../../build/lean/.lake/build/bin/reader; [ -x "$READER" ] || { echo "run ../../build.sh first"; exit 1; }
cargo build --release --locked ${CARGO_FLAGS:-}
SOLANA=${CARGO_TARGET_DIR:-target}/release/against-solana
for f in known real bad; do gzip -dc ../messages/$f.bin.gz > "$W/$f"; done
one() { "$SOLANA" "$1" > "$1.solana"; "$READER" machine "$1" > "$1.ours"; }
for f in known real bad; do one "$W/$f" & done; wait
python3 compare.py "$W/known" "$W/real" "$W/bad"
echo "== $N damaged messages"
for k in $(seq $PARTS); do
  (python3 damage.py "$k" $((N / PARTS)) "$W/d$k" "$W/known" "$W/real" && one "$W/d$k" && python3 compare.py "$W/d$k" > "$W/d$k.txt") &
  [ $((k % 4)) = 0 ] && wait
done; wait
cat "$W"/d*.txt | sed 's/,//' | awk -v want=$((N / PARTS * PARTS)) '/^NOT/ {print; bad = 1} /^ *[0-9]/ {n = $1; $1 = ""; sum[$0] += n; if ($0 ~ /both|by us only/) all += n}
  END {for (w in sum) printf "%9d %s\n", sum[w], w; if (all != want) {print "NOT ALL: " all " of " want " were compared"; bad = 1}; if (!bad) print "no difference"; exit bad}'
