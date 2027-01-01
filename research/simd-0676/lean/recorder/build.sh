#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# build.sh NAME REPO REV : both test programs, with the recorder in them and the engine of a revision -> engines/NAME/{stakes,open13}. Reads REPO only, with `git archive`.
# The program open13 is the newest one of open13/src/main.rs; what was taken is kept in engines/NAME/open13.rs.
# L is the folder above this one, whatever its name; B is where L lies, with open13, vendor, card and key13.txt next to it (or NEXT12, if that is set).
L=$(cd "$(dirname "$0")/.." && pwd); . $L/limits.sh "$@"; set -e; N=$1 REPO=$2 REV=$3; B=${NEXT12:-$(dirname $L)}; R=$L/recorder; D=$L/engines/$N; mkdir -p $D/engine $R/.cargo
exec 9> $R/lock; flock 9
printf '[source.crates-io]\nreplace-with = "vendored-sources"\n[source.vendored-sources]\ndirectory = "%s/vendor"\n' $B > $R/.cargo/config.toml; mkdir -p $D/.cargo; cp $R/.cargo/config.toml $D/.cargo/
# REPO `kept`: the engine that is in engines/NAME/engine already, from an earlier build, with the recorder as it is now
[ $REPO = kept ] || { rm -rf $D/engine/*; git -C $REPO archive $REV $(git -C $REPO ls-tree --name-only $REV rattlesnake card replay/Cargo.lock replay/Cargo.toml) | tar x -C $D/engine; [ -d $D/engine/card ] || cp -r $B/card $D/engine/card; git -C $REPO rev-parse $REV > $D/rev; }
export PATH=$HOME/.cargo/bin:$PATH CARGO_INCREMENTAL=0
[ $(space) -ge 11 ] || { echo "$N: C: has only $(space) GB free, nothing is built"; exit 3; }
for p in ${PROGRAMS:-stakes open13}; do
  T=$D/src/$p; mkdir -p $T/src; [ $p = open13 ] && from=$B/open13/src/main.rs || from=$R/from/$p.rs; cp $from $D/$p.rs; python3 $R/patch.py $p $D/$p.rs $T/src/main.rs; cp $R/rec.rs $T/src/rec.rs; cp $B/key13.txt $T/src/key.in; sed "0,/^name = \"open13\"/s//name = \"$p\"/" $B/open13/Cargo.lock.base > $T/Cargo.lock
  { sed "s/^name = \"open13\"/name = \"$p\"/" $B/open13/Cargo.toml.head; sed -n '/^\[patch.crates-io\]/,$p' $D/engine/replay/Cargo.toml; } | sed -e 's#"\.\./engine/rattlesnake#"../../engine/rattlesnake#g; s#"\.\./rattlesnake#"../../engine/rattlesnake#g' > $T/Cargo.toml
  cd $T; export CARGO_TARGET_DIR=$R/target
  cargo metadata --offline --format-version 1 > /dev/null 2> $D/$p.meta.log || { tail -20 $D/$p.meta.log; exit 1; }
  # stops this build, and nothing else, if C: gets too full
  cargo build --offline -j ${JOBS:-4} > $D/$p.build.log 2>&1 & C=$!; while kill -0 $C 2>/dev/null; do [ $(space) -ge 11 ] || { kill $C; echo "$N: stopped, C: has only $(space) GB free"; exit 3; }; sleep 3; done
  wait $C || { grep -a "^error" -A12 $D/$p.build.log | head -${LINES_:-90}; exit 1; }
  cp $R/target/debug/$p $D/$p
done
rm -rf $R/target; echo "$N: built from $(cat $D/rev), $(space) GB free on C:"
