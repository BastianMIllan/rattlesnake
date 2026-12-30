#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# sources.sh FOLDER [published] : puts the sources of the two programs of this experiment together in FOLDER
#
#   FOLDER/agave/replay   the replay program of research/one-hour with engine/replay.patch. Cargo adds Agave 4.5.1 to it as it is published
#   FOLDER/fang           the same program and the crates of Fang: made as in research/one-hour/engine/build.sh, then engine/replay.patch and engine/engine.patch
#   FOLDER/card           the crate card/ of this folder, in the place where Fang's Cargo.toml looks for it
#
# With `published` the two patches of this folder are left out. tools/make-patch.sh compares with that.
# It takes a second or two. The published crates come from crates.io, or from cargo's cache if they are there; OFFLINE=1 allows only the cache.
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd); ROOT=$(cd "$HERE/../.." && pwd); HOUR=$ROOT/research/one-hour; ENGINE=$HOUR/engine
[ $# -ge 1 ] || { sed -n '/^# sources.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit 2; }
mkdir -p "$1"; TO=$(cd "$1" && pwd); PUBLISHED=${2:-}
use(){ patch -s -p1 -F0 --no-backup-if-mismatch -d "$1" < "$2"; }
fresh(){ [ ! -d "$1" ] || find "$1" -delete; mkdir -p "$1"; }

# the replay program: as in the hour, with the two switches of its controls (they do nothing unless they are set)
A=$TO/agave; fresh "$A/replay"; cp -r "$HOUR/replay/src" "$HOUR/replay/build.rs" "$HOUR/replay/Cargo.toml" "$HOUR/replay/Cargo.lock" "$A/replay/"
use "$A" "$HOUR/replay/controls.patch"
[ "$PUBLISHED" = published ] || use "$A" "$HERE/engine/replay.patch"

# Fang: the published crates, the patches of research/block-race, fang/engine and research/one-hour/engine
F=$TO/fang; T=$F/rattlesnake; R=$F/replay; mkdir -p "$F"; [ ! -d "$T" ] || find "$T" -delete
WORK=$F BIN=$F/bin BUILD=0 OFFLINE=${OFFLINE:-0} "$ROOT/research/block-race/setup.sh" agave rattlesnake
J=$T/patch/sbpf-ceil/src/jit; mkdir -p "$J/agave"
cp "$F/agave/patch/sbpf/src/jit.rs" "$J/agave.rs"; cp "$F/agave/patch/sbpf/src/x86.rs" "$J/agave/x86.rs"
use "$T" "$ROOT/fang/engine/engine.patch"
use "$T" "$ENGINE/engine.patch"
fresh "$R/src"; cp "$HOUR/replay/build.rs" "$ENGINE/Cargo.lock" "$R/"; cp "$HOUR"/replay/src/*.rs "$ENGINE"/src/*.rs "$T"/bank/src/{checker,hugetext}.rs "$R/src/"
{ sed -e "/^# the dependencies of Fang are put here/r /dev/stdin" "$HOUR/replay/Cargo.toml" < <(sed '/^\[patch/,$d' "$ENGINE/Cargo.toml.part")
  echo; sed -n '/^\[patch/,$p' "$ENGINE/Cargo.toml.part"; } > "$R/Cargo.toml"
use "$F" "$HOUR/replay/controls.patch"
if [ "$PUBLISHED" != published ]; then
  use "$F" "$HERE/engine/replay.patch"; use "$F" "$HERE/engine/engine.patch"
  fresh "$TO/card"; cp -r "$HERE/card/." "$TO/card/"
fi
