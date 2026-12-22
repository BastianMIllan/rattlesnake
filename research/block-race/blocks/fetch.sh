#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# fetch.sh : gets real mainnet blocks and the account states before them, from public servers, without any key
#
#   blocks/fetch.sh                    shows which windows can be fetched now (a few small requests)
#   blocks/fetch.sh newest [COUNT]     fetches the newest one of them; COUNT blocks, default 192, at most 256
#   blocks/fetch.sh FILE [COUNT]       the one behind this snapshot, FILE as the list shows it: snapshot-SLOT-HASH.tar.zst
#   blocks/fetch.sh raced              the window of the race from its packed file (RACED_URL, see README.md)
#
# The result is blocks/SLOT, SLOT being the slot of the snapshot. It takes about 130 GB of traffic, because the whole snapshot is read once (it is not
# stored), and about 12 MB of disk per block. The snapshots stay on the server for a few days only. An interrupted fetch goes on where it stopped.
# Servers: snapshots.vx.tools (snapshot), files.old-faithful.net (blocks), api.mainnet-beta.solana.com (public RPC). They belong to others: please fetch a window once and keep it.
# A window with a skipped slot or the end of an epoch in it cannot be taken. If the script stops for that reason, take another FILE or a smaller COUNT.
# Needs curl, python3 with the package "cryptography", and libzstd.so.1; "raced" needs only curl, sha256sum, tar and xz. PARTS=N: how many pieces are read at the same time (default 6).
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); C=(python3 -B "$HERE/collect.py")
RACED_URL=${RACED_URL:-} # address of raced-window.tar.xz (see README.md in this folder); empty as long as the file is not published
RACED_SHA=6d851581bfb19149227bc0f4de76990d50b5348d7c75aeec9e45b80ed91cd27d # its SHA-256, compared before it is unpacked
[ "${1:-}" = raced ] || python3 -c 'import cryptography, ctypes; ctypes.CDLL("libzstd.so.1")' || { echo "STOP: python3 needs the package cryptography, and libzstd.so.1 has to be installed"; exit 1; }
case "${1:-list}" in
  list) "${C[@]}" check --go --out "$HERE"; echo "USABLE: blocks/fetch.sh can fetch it now. no: the server has deleted the snapshot (HTTP 404), or the block archive of its epoch is not there yet"; exit;;
  raced)
    [ -n "$RACED_URL" ] || { echo "STOP: the packed file of the raced window is not in this repository, see blocks/README.md. To fetch another window: blocks/fetch.sh newest"; exit 1; }
    D="$HERE/484198446"; P="$D/raced-window.tar.xz.part"; mkdir -p "$D"; curl -fL --retry 3 -o "$P" "$RACED_URL" || { rm -f "$P"; echo "STOP: no file from $RACED_URL"; exit 1; }
    [ "$(sha256sum < "$P")" = "$RACED_SHA  -" ] || { rm -f "$P"; echo "STOP: this is not the packed file of the race, its SHA-256 is another one. Nothing was unpacked"; exit 1; }
    tar -xJf "$P" -C "$D"; rm -f "$P"
    cd "$D" && sha256sum -c --quiet "$HERE/raced-window.sha256" && echo "all files are those of the race: $D"; exit;;
  newest)
    L=$("${C[@]}" check --go --out "$HERE"); echo "$L"; N=$(awk '$1=="USABLE" && n=="" {n=$NF} END {print n}' <<< "$L"); [ -n "$N" ] || { echo "STOP: no usable snapshot right now, try again tomorrow"; exit 1; };;
  *) N=$1;;
esac
S=${N#snapshot-}; S=${S%%-*}; COUNT=${2:-192}; D="$HERE/$S"; [[ $S =~ ^[0-9]+$ ]] || { echo "STOP: $N is not the name of a snapshot"; exit 1; }
[ ! -f "$D/harness/window.json" ] || { echo "$D is complete already. Next: race/race.py blocks/$S"; exit 0; }
echo "== parent $S"; [ -f "$D/parent/parent.json" ] || "${C[@]}" head -p "$S" --name "$N" --go --out "$HERE"
echo "== $COUNT blocks"
for try in 1 2 3; do [ -f "$D/blocks.json" ] || "${C[@]}" blocks -p "$S" -n "$COUNT" --go --out "$HERE" || sleep 20; done # a public server sometimes answers without a result
[ -f "$D/blocks.json" ] || { echo "STOP: not all blocks could be read. Start this command again"; exit 1; }
[ -f "$D/keys.json" ] || "${C[@]}" keys -p "$S" -n "$COUNT" --out "$HERE"
for try in 1 2 3; do
  left=$(for i in $(seq 24); do [ -f "$D/part-$i-24.json" ] || echo "$i"; done); [ -n "$left" ] || break
  echo "== account states: $(echo $left | wc -w) of 24 parts of the snapshot to read"
  echo "$left" | xargs -P "${PARTS:-6}" -I{} sh -c 'python3 -B "$0"/collect.py stream -p "$1" --part {}/24 --go --out "$0" > "$2/stream-{}.log" 2>&1 && echo "   part {} done" || echo "   part {} failed: $(tail -1 "$2/stream-{}.log")"' "$HERE" "$S" "$D"
done
[ -z "$(for i in $(seq 24); do [ -f "$D/part-$i-24.json" ] || echo "$i"; done)" ] || { echo "STOP: parts are missing. If the server has deleted the snapshot, take a newer one; else start this command again"; exit 1; }
echo "== check and pack"; "${C[@]}" pack -p "$S" -n "$COUNT" --out "$HERE"
rm -f "$D"/part-*-24.bin "$D"/part-*-24.json "$D"/stream-*.log
echo "done. Next: race/race.py blocks/$S"
