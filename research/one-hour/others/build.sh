#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# build.sh [NAME ...] : makes bin/NAME, the replay program of this folder with another engine for programs in Agave 4.5.1. `../setup.sh others` calls it for all but trjitt-newest.
#
#   agave-next     solana-sbpf 0.32.0
#   trjitt         trjitt as the compiler of solana-sbpf 0.27.0
#   trjitt-newest  the same at a later commit, with its own patch for solana-program-runtime
#   fang-compiler  the compiler of Fang with its checker. Needs Bazel and Rattle, as `../setup.sh fang` does
#
#   WORK, BIN, JOBS, OFFLINE   as in ../setup.sh
#
# The crates come in two layers: as the first race made them (research/block-race/setup.sh fetches the published crates and the sources of the engines, and patches
# them), and NAME/engine.patch, which takes out the clocks of that race and makes the adapters ready for several threads. Everything else is Agave as published. The engines themselves are as
# their authors published them.
# trjitt is a newer commit than in the first race: its repository now has a crate for Agave 4.5, and trjitt/engine.patch is on top of that one. Its library is
# compiled in about an hour by the Lean version and the command that its author names. TRJITT_LIB=FILE (TRJITT_NEWEST_LIB=FILE) takes a finished one,
# for example from trjitt/library.sh, which made ours with an older Lean. A file out of a finished package needs its folder `runtime` beside it, in bin/ too.
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); HOUR=$(cd "$HERE/.." && pwd); RACE=$(cd "$HOUR/../block-race" && pwd)
WORK=${WORK:-$HOUR/work}; BIN=${BIN:-$HOUR/bin}; mkdir -p "$WORK/others" "$BIN"; WORK=$(cd "$WORK" && pwd); BIN=$(cd "$BIN" && pwd)
export JOBS=${JOBS:-$(nproc)} OFFLINE=${OFFLINE:-0}; net=(); [ "$OFFLINE" != 1 ] || net=(--offline)
O=$WORK/others
TRJITT=73c23df6b181e5213de9ce34626a5f50e01831eb; TRJITT_NEWEST=7316c4ffee18234163436469e363c97b0652a11a
stop(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }

trjitt(){ # NAME COMMIT : its repository, and out of it the crate that takes the place of solana-sbpf 0.27.0
  local s="$O/src/trjitt-newer" p="$O/$1/patch" c
  if [ ! -d "$s/.git" ]; then
    [ "$OFFLINE" != 1 ] || stop "OFFLINE=1 and $s is missing: put a clone of https://github.com/emberian/trjitt there"
    git clone --quiet https://github.com/emberian/trjitt "$s"
  fi
  [ "$(git -C "$s" rev-parse HEAD)" = $2 ] || git -C "$s" checkout --quiet $2
  [ ! -d "$O/$1" ] || find "$O/$1" -delete
  mkdir -p "$p/sbpf"; git -C "$s" archive $2:adapters/agave-4.5-sbpf-0.27 | tar -x -C "$p/sbpf"
  [ $1 != trjitt ] || return 0
  # Agave clears the stack and the heap of a program after every run. With the patch from its repository it clears only what trjitt says was written
  c=$(ls "${CARGO_HOME:-$HOME/.cargo}"/registry/cache/*/solana-program-runtime-4.5.1.crate 2> /dev/null | head -1 || true)
  echo "7a196c69c6c2e5e66e39324973de5fc3b7aa58a1393d6c82d06866d4a7b72804  ${c:-none}" | sha256sum -c --status - 2> /dev/null || stop "cargo has no solana-program-runtime 4.5.1 yet. ../setup.sh agave fetches it"
  mkdir "$p/program-runtime"; tar -xzf "$c" -C "$p/program-runtime" --strip-components=1
  git -C "$s" show $2:adapters/agave-4.5-program-runtime.patch | patch -s -p1 -F0 --no-backup-if-mismatch -d "$p/program-runtime"
}
library(){ # FILE [FINISHED ONE] : bin/FILE. The file lean-toolchain in its repository names the version of Lean, and `lake` fetches that version
  local s="$O/src/trjitt-newer"
  if [ -n "${2:-}" ]; then cp "$2" "$BIN/$1"; return; fi
  [ ! -f "$BIN/$1" ] || return 0
  [ "$OFFLINE" != 1 ] && command -v lake > /dev/null || { echo "NOTE: no network or no Lean (https://github.com/leanprover/elan): bin/trjitt also needs bin/$1"; return 0; }
  (cd "$s" && lake --no-ansi -R -Klto build libleansvm_jit); cp "$s/.lake/build/lib/libleansvm_jit.so" "$BIN/$1"
}

[ $# -gt 0 ] || { set -- agave-next trjitt; ! command -v "${BAZEL:-bazel}" > /dev/null || set -- "$@" fang-compiler; }
for name; do
  [ -d "$HERE/$name" ] || { echo "STOP: no engine called $name" >&2; exit 1; }
  if [ "$name" = fang-compiler ]; then WORK=$WORK BIN=$BIN "$HOUR/engine/build.sh" compiler; continue; fi
  if [ "$name" = trjitt ]; then trjitt trjitt $TRJITT; elif [ "$name" = trjitt-newest ]; then trjitt trjitt-newest $TRJITT_NEWEST; else
    # `complete` is the mark of the first race that its sources are there; without it they are written again, because the patch below has changed them
    rm -f "$O/$name/complete"
    WORK=$O BIN=$O/bin BUILD=0 "$RACE/setup.sh" "$name"
  fi
  patch -s -p1 -F0 --no-backup-if-mismatch -d "$O/$name" < "$HERE/$name/engine.patch"; rm -f "$O/$name/complete"
  R=$O/$name/replay; mkdir -p "$R/src"
  cp "$HOUR/replay/build.rs" "$R/"; cp "$HOUR"/replay/src/*.rs "$R/src/"; cat "$HOUR/replay/Cargo.toml" "$HERE/$name/Cargo.toml.part" > "$R/Cargo.toml"; cp "$HERE/$name/Cargo.lock" "$R/"
  echo "== $name"
  (cd "$R" && cargo build --profile fat --locked "${net[@]}" -j "$JOBS" --target-dir "$WORK/target/others")
  cp "$WORK/target/others/fat/replay-hour" "$BIN/$name.new"; mv "$BIN/$name.new" "$BIN/$name"
  [ "$name" != trjitt ] || library libleansvm_jit.so "${TRJITT_LIB:-}"
  [ "$name" != trjitt-newest ] || library libleansvm_jit-newest.so "${TRJITT_NEWEST_LIB:-}"
done
