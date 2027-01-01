#!/usr/bin/env bash
# Copyright 2027 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# again.sh NAME [CHAIN ...] : records a version of an engine anew, and compares with our recordings of it
#
#   Six or so of the recordings can differ from ours, see below. If check.sh has built the judge, the new ones are judged as well.
#
#   NAME    a version as in ../engines, for example deepseek-round7. `../engines/build.sh deepseek round7` has to have made its sources
#   CHAIN   only these, as s003 or o070. Default: all 183
#
#   ENGINES=DIR  where the sources are (default ../engines/work)     WORK=DIR  compiler output and recordings (default work)
#   JOBS=N       compiler jobs (default: all processors)             OFFLINE=1 no network, only crates that cargo has already
#
# Needs what ../chains/build.sh needs. The recordings come to work/NAME/recorded. A chain that loads a snapshot locks memory, so they run one after the other.
set -euo pipefail
case "${1:-}" in -h|--help|'') sed -n '/^# again.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
N=$1; shift; E=${ENGINES:-$HERE/../engines/work}/$N/fang; [ -d "$E/rattlesnake" ] || { echo "there are no sources in $E, see ../engines/build.sh" >&2; exit 2; }; E=$(cd "$E" && pwd)
mkdir -p "${WORK:=$HERE/work}"; WORK=$(cd "$WORK" && pwd); S=$WORK/$N/recorder; O=$WORK/$N/recorded
if [ "$(rustc -V | cut -d' ' -f2)" != 1.100.1 ] && command -v rustup > /dev/null && rustup run 1.100.1 rustc -V > /dev/null 2>&1; then export RUSTUP_TOOLCHAIN=1.100.1; fi
net=(); [ "${OFFLINE:-0}" != 1 ] || net=(--offline)
for p in stakes open13; do
  mkdir -p "$S/src/bin/$p"; python3 "$HERE/recorder/patch.py" $p "$HERE/recorder/from/$p.rs" "$S/src/bin/$p/main.rs"
  cp "$HERE/recorder/rec.rs" "$S/src/bin/$p/"; cp "$HERE/../chains/feature-id.txt" "$S/src/bin/$p/key.in"
done
cp "$HERE/../chains/Cargo.lock" "$S/"
{ cat "$HERE/../chains/Cargo.toml"; echo; sed -n '/^\[patch.crates-io\]/,$p' "$E/replay/Cargo.toml" | sed "s#\"\.\./rattlesnake#\"$E/rattlesnake#g"; } > "$S/Cargo.toml"
(cd "$S" && cargo build "${net[@]}" -j "${JOBS:-$(nproc)}" --bins --target-dir "$WORK/target" > build.log 2>&1) || { tail -40 "$S/build.log" >&2; exit 1; }
cp -f "$WORK/target/debug/stakes" "$WORK/target/debug/open13" "$S/"
mkdir -p "$O"; find "$O" -type f -delete
[ $# != 0 ] || set -- $(seq -f 's%03.0f' "$("$S/stakes" list | wc -l)") $(seq -f 'o%03.0f' "$("$S/open13" list | wc -l)")
for c in "$@"; do
  p=stakes; [ "${c:0:1}" = s ] || p=open13; name=$("$S/$p" list | sed -n "$((10#${c:1}))p")
  for k in 1 2 3 4 5; do
    find "$O" -name "$c-*.txt" -delete; REC=$O/$c- timeout 200 "$S/$p" "$name" > "$S/print" 2> "$S/err" || echo "$c ended with an error"
    grep -qa "Cannot allocate memory" "$S/err" || break; sleep 2
  done
done
mkdir -p "$WORK/ours"; tar xJf "$HERE/recordings.tar.xz" -C "$WORK/ours"
same=0 other=""
for f in "$O"/*.txt; do if cmp -s "$f" "$WORK/ours/$N/$(basename "$f")"; then same=$((same + 1)); else other="$other $(basename "$f" .txt)"; fi; done
echo "$N: $same of $(ls "$O" | wc -l) recordings the same as ours, byte for byte"
# o093 to o096 damage one bit of the first entry in a list whose order is random, so there it isn't always the same entry
[ -z "$other" ] || echo "not the same:$other"
[ -x "$HERE/out/judge" ] || { echo "check.sh builds the judge. After that, again.sh judges the new recordings too"; exit; }
cd "$HERE"; mkdir -p engines/base/rec "engines/$N-again/rec" "engines/$N-again/print"; find "engines/$N-again" -type f -delete; cp "$WORK"/ours/base/*.txt engines/base/rec/; cp "$O"/*.txt "engines/$N-again/rec/"
"$S/stakes" list > "engines/$N-again/print/s.list"; "$S/open13" list > "engines/$N-again/print/o.list"
systemd-run --user --scope -q true 2> /dev/null || export IN_SCOPE=1
bash judge.sh "$N-again" | grep "^THE MOST"
