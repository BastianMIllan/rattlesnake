#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# make-patch.sh TREE : writes engine/replay.patch, engine/engine.patch and engine/changes.txt again, from a changed copy of Fang's sources
#
# TREE is a folder like work/fang after ./build.sh, with rattlesnake/ and replay/ in it. Change something there, build and test it, and then call this.
# It makes the published sources in a temporary folder (TMPDIR), compares TREE with them, and tries the new patches on a fresh copy: that has to give TREE again.
# These things in TREE are not taken over, and it says so when they are there: the profiler (sample.rs) and `strip = false`, which only serves the profiler.
set -euo pipefail
export LC_ALL=C
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd); [ $# = 1 ] || { sed -n '/^# make-patch.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit 2; }
TREE=$(cd "$1" && pwd); [ -f "$TREE/replay/src/stream.rs" ] && [ -d "$TREE/rattlesnake/patch" ] || { echo "STOP: $TREE has no replay/ and rattlesnake/ of Fang" >&2; exit 1; }
T=$(mktemp -d); trap 'find "$T" -delete' EXIT
die(){ echo "STOP: $*" >&2; exit 1; }

OFFLINE=${OFFLINE:-1} "$HERE/tools/sources.sh" "$T/old" published > /dev/null
A=$T/old/fang; B=$T/new; mkdir "$B"
# what cargo and an editor leave in a folder is no part of the source
(cd "$TREE" && tar -cf - --exclude=target --exclude='*.rs.orig' --exclude='*.rej' --exclude='*.bak' rattlesnake/patch rattlesnake/link replay/src replay/build.rs replay/Cargo.toml replay/Cargo.lock) | tar -xf - -C "$B"

# only for measurements while it was made
cmp -s "$A/replay/src/sample.rs" "$B/replay/src/sample.rs" || { echo "not taken over: the change of replay/src/sample.rs"; cp "$A/replay/src/sample.rs" "$B/replay/src/"; }
if grep -qx 'strip = false' "$B/replay/Cargo.toml"; then echo "not taken over: strip = false in replay/Cargo.toml"; sed -i '/^strip = false$/d' "$B/replay/Cargo.toml"; fi
# the engine must check every signature: no switch may turn that off
! grep -rn 'NOSIG' "$B/replay" "$B/rattlesnake" || die "a switch that leaves out signatures"

# the files that are the same for stock Agave and for Fang go into a patch of their own
COMMON="src/books.rs src/judge.rs src/main.rs src/reader.rs src/window.rs"
diffs(){ # OLD NEW : a patch without the times of the files
  (cd "$T" && diff -ruN --no-dereference "$1" "$2" || [ $? = 1 ]) | sed -E -e '/^diff -ruN /d' -e 's/^((---|\+\+\+) [^\t]*)\t.*$/\1/'
}
mkdir -p "$T/a/replay/src" "$T/b/replay/src"
for f in $COMMON; do [ ! -f "$A/replay/$f" ] || cp "$A/replay/$f" "$T/a/replay/$f"; cp "$B/replay/$f" "$T/b/replay/$f"; cmp -s "$A/replay/$f" "$T/old/agave/replay/$f" || [ ! -f "$A/replay/$f" ] || die "$f is not the same for both programs"; done
{ cat <<'H'
Copyright 2026 The rattlesnake Authors
SPDX-License-Identifier: Apache-2.0

What the replay program of research/one-hour learns for this experiment, the same for stock Agave and for Fang: blocks that are packed with a dictionary,
blocks whose receipts nobody has recorded (then the transactions are counted, and compared are the bank hash and the compute units of every block), and the
comparison with books.txt.
tools/sources.sh applies it on top of research/one-hour/replay/controls.patch.

H
  diffs a b; } > "$T/replay.patch"
rm -r "$T/a" "$T/b"; mkdir "$T/a" "$T/b"
cp -r "$A/rattlesnake" "$A/replay" "$T/a/"; cp -r "$B/rattlesnake" "$B/replay" "$T/b/"
rm -rf "$T/a/rattlesnake/bank" "$T"/{a,b}/rattlesnake/patch/sbpf "$T/a/rattlesnake/complete"      # patch/sbpf is a link to sbpf-ceil, the same on both sides
for f in $COMMON; do rm -f "$T/a/replay/$f" "$T/b/replay/$f"; done
{ cat <<'H'
Copyright 2026 The rattlesnake Authors
SPDX-License-Identifier: Apache-2.0

From the engine that replayed the hour (research/one-hour/engine) to the one that ran the day. tools/sources.sh applies it after replay.patch.
changes.txt lists the files, README.md says what they do.

H
  diffs a b; } > "$T/engine.patch"
! grep '^Binary files' "$T/replay.patch" "$T/engine.patch" || die "a binary file differs"
! grep -nE '^\+.*\b(TEST|DEBUG|XXX)\b' "$T/replay.patch" "$T/engine.patch" || die "that looks like a line for a test, which does not belong into the patch"

# on a fresh copy they have to give the same files
for p in replay engine; do patch -s -p1 -F0 --no-backup-if-mismatch -d "$A" < "$T/$p.patch"; done
patch -s -p1 -F0 --no-backup-if-mismatch -d "$T/old/agave" < "$T/replay.patch"
for d in rattlesnake/patch rattlesnake/link replay; do diff -r --no-dereference "$A/$d" "$B/$d" || die "the patches do not give the same files"; done

for p in replay engine; do cp "$T/$p.patch" "$HERE/engine/$p.patch"; done
python3 - "$HERE/engine/replay.patch" "$HERE/engine/engine.patch" > "$HERE/engine/changes.txt" <<'Y'
import sys
for patch in sys.argv[1:]:
    rows = []
    for l in open(patch, encoding='utf-8'):
        if l.startswith('--- '):
            pass
        elif l.startswith('+++ '):
            rows.append([l[4:].strip().split('/', 1)[1], 0, 0, False]); first = True
        elif l.startswith('@@') and rows:
            rows[-1][3] |= first and l.startswith('@@ -0,0 '); first = False
        elif rows and l[0] in '+-':
            rows[-1][1 if l[0] == '+' else 2] += 1
    print(patch.rsplit('/', 1)[1]); print('%7s %7s  file' % ('added', 'removed'))
    for name, added, removed, new in rows:
        print('%7d %7d  %s%s' % (added, removed, name, ' (new)' if new else ''))
    print('%7d %7d  %d files\n' % (sum(r[1] for r in rows), sum(r[2] for r in rows), len(rows)))
Y
grep -A99 -h ' files$' "$HERE/engine/changes.txt" | grep files; wc -c "$HERE"/engine/*.patch | head -2
