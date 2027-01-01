#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# build.sh NAME [VERSION] : makes the sources of one engine and checks that every file is the one that the AI committed
#
#   NAME     claude-a, claude-b or deepseek
#   VERSION  base (what the AI started from), first (built from the text alone), round2, round3 ... or last. Default: last
#
#   ./build.sh all                     makes and checks all versions of all three
#   ./build.sh list                    the versions and their commits
#   ./build.sh test NAME VERSION [..]  makes the sources and runs the AI's own tests. What follows goes to `cargo test`
#   ./build.sh text                    downloads the official texts that the AIs got, and checks that they are the same ones
#
#   WORK=DIR  where the sources go: WORK/NAME-VERSION/fang, and next to it the crate `card` that they need (default work). Each call writes them anew
#   OFFLINE=1 no network, only crates that cargo has already           JOBS=N  compiler jobs for `test` (default: all processors)
#   RESEARCH=DIR  the folder with nasdaq-day and blind-upgrade (default: the folder `research` around this one)
#
# The check: versions.txt has one SHA-256 for each version. It's taken over a sorted list with the mode, the SHA-256 and the path of every file of the commit.
# The same list is made from the new sources (WORK/NAME-VERSION.files).
#
# Needs bash, git, patch, curl, python3, and for `test` a C compiler, make, perl and Rust 1.100.1. Nothing is compiled without `test`.
set -euo pipefail
case "${1:-}" in -h|--help|'') sed -n '/^# build.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); export LC_ALL=C OFFLINE=${OFFLINE:-0} CARGO_HOME=${CARGO_HOME:-$HOME/.cargo}; export PATH="$CARGO_HOME/bin:$PATH"
die(){ printf 'STOP: %s\n' "$*" >&2; exit 1; }
if [ -z "${RESEARCH:-}" ]; then RESEARCH=$HERE; until [ -x "$RESEARCH/nasdaq-day/tools/sources.sh" ] || [ "$RESEARCH" = / ]; do RESEARCH=$(dirname "$RESEARCH"); done; fi
mkdir -p "${WORK:=$HERE/work}"; WORK=$(cd "$WORK" && pwd)
fresh(){ [ ! -d "${1:?}" ] || find "${1:?}" -delete; mkdir -p "$1"; }
# change FOLDER PATCH : git reads the patches, because some of them have programs in them. The folder is treated as no part of a repository
change(){ (cd "$1" && env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE GIT_CEILING_DIRECTORIES="$(dirname "$PWD")" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git apply --whitespace=nowarn "$2") || die "$2 doesn't fit"; }
# crate NAME LOCKFILE DIR : a published crate of version 4.5.1 in the new folder DIR, checked against the checksum in the lock file
crate(){
  local f=$1-4.5.1.crate sum p
  sum=$(awk -v n="name = \"$1\"" '$0==n {on=1} on && /^checksum/ {gsub(/"/,"",$3); print $3; exit}' "$2"); [ -n "$sum" ] || die "$1 has no checksum in $2"
  p=$(ls "$CARGO_HOME"/registry/cache/*/"$f" 2> /dev/null | head -1 || true)
  if [ -z "$p" ]; then
    [ "$OFFLINE" != 1 ] || die "$f is not in cargo's cache and OFFLINE=1"
    mkdir -p "$WORK/crates"; p=$WORK/crates/$f; [ -f "$p" ] || { curl -fsSL --retry 3 -o "$p.part" "https://static.crates.io/crates/$1/$f"; mv "$p.part" "$p"; }
  fi
  echo "$sum  $p" | sha256sum -c --quiet || die "$f has another checksum"
  mkdir -p "$3"; tar xzf "$p" --strip-components=1 -C "$3"
}
files(){ # FOLDER : the list that the hash is taken over
  python3 - "$1" <<'P'
import hashlib, os, sys
root, lines = sys.argv[1], []
for folder, folders, names in os.walk(root):
    for name in names + [f for f in folders if os.path.islink(os.path.join(folder, f))]:
        path = os.path.join(folder, name)
        if os.path.islink(path): mode, data = '120000', os.readlink(path).encode()
        else: mode, data = '100755' if os.stat(path).st_mode & 0o100 else '100644', open(path, 'rb').read()
        lines.append('%s %s %s\n' % (mode, hashlib.sha256(data).hexdigest(), os.path.relpath(path, root)))
sys.stdout.write(''.join(sorted(lines)))
P
}
versions(){ awk -v n="$1" '$1==n {print $2}' "$HERE/versions.txt"; }
public(){ # the engine of research/nasdaq-day, with the switch --activate of research/blind-upgrade, and two published crates that the upgrades change
  [ -x "$RESEARCH/nasdaq-day/tools/sources.sh" ] || die "there is no folder nasdaq-day around this one. RESEARCH=DIR says where it is"
  local p=$WORK/public n; fresh "$p"; "$RESEARCH/nasdaq-day/tools/sources.sh" "$p" > "$p.log" 2>&1 || { tail -5 "$p.log"; die "nasdaq-day/tools/sources.sh stopped"; }
  patch -s -p1 -F0 --no-backup-if-mismatch -d "$p/fang" < "$RESEARCH/blind-upgrade/engine/activate.patch"
  for n in agave-feature-set solana-svm-feature-set; do crate $n "$p/agave/replay/Cargo.lock" "$p/fang/rattlesnake/patch/$n"; done
  change "$p/fang" "$HERE/base.patch"
}
engine(){ # NAME VERSION
  local t=$WORK/$1-$2 v want got; grep -q "^$1 $2 " "$HERE/versions.txt" || die "there is no version $2 of $1. ./build.sh list shows all"
  fresh "$t"; mkdir "$t/fang"; cp -r "$WORK/public/card" "$t/"; cp -r "$WORK/public/fang/"{.gitignore,rattlesnake,replay} "$t/fang/"
  case $1 in claude-*) change "$t/fang" "$HERE/base-claude.patch"; change "$t/fang" "$HERE/base-claude-tests.patch";; esac
  for v in $(versions "$1"); do [ $v = base ] || change "$t/fang" "$HERE/$1/$v.patch"; [ $v != "$2" ] || break; done
  files "$t/fang" > "$t.files"; got=$(sha256sum < "$t.files" | cut -d' ' -f1); want=$(awk -v n="$1" -v v="$2" '$1==n && $2==v {print $5}' "$HERE/versions.txt")
  [ "$got" = "$want" ] || die "$1 $2 is not the commit: $got instead of $want. The list is in $t.files"
  echo "$1 $2: $(wc -l < "$t.files") files, every one as in commit $(awk -v n="$1" -v v="$2" '$1==n && $2==v {print substr($3,1,7)}' "$HERE/versions.txt")"
  if [ "$2" = "$(versions "$1" | tail -1)" ]; then diff -r "$HERE/$1/tests" "$t/fang/stakes-tests" || die "$1/tests is not the folder stakes-tests of its last version"; fi
}
pick(){ [ -n "$(versions "$1")" ] || die "there is no engine $1. ./build.sh list shows all"; [ "$2" = last ] && versions "$1" | tail -1 || echo "$2"; }

case $1 in
  list) grep -v '^#' "$HERE/versions.txt" | awk '{printf "%-9s %-7s %s\n",$1,$2,$3}';;
  text)
    url=${TEXTS:-https://raw.githubusercontent.com/solana-foundation/solana-improvement-documents/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals}
    mkdir -p "$WORK/text"; while read -r _ f; do curl -fsSL --retry 3 -o "$WORK/text/$f" "$url/$f"; done < "$HERE/text.sha256"; (cd "$WORK/text" && sha256sum -c "$HERE/text.sha256");;
  all) public; for n in claude-a claude-b deepseek; do for v in $(versions $n); do engine $n $v; done; done;;
  test) [ $# -ge 2 ] || die "test NAME VERSION"; v=$(pick "$2" "${3:-last}"); n=$2; shift 2; [ $# = 0 ] || shift; [ $v != base ] || die "there are no tests before the first version"
    public; engine "$n" "$v"; if [ "$(rustc -V | cut -d' ' -f2)" != 1.100.1 ] && command -v rustup > /dev/null; then export RUSTUP_TOOLCHAIN=1.100.1; fi
    net=(); [ "$OFFLINE" != 1 ] || net=(--offline)
    cd "$WORK/$n-$v/fang/stakes-tests"; cargo test --locked "${net[@]}" -j "${JOBS:-$(nproc)}" --target-dir "$WORK/target/$n" "$@";;
  *) v=$(pick "$1" "${2:-last}"); public; engine "$1" "$v"; echo "the sources are in $WORK/$1-$v/fang";;
esac
