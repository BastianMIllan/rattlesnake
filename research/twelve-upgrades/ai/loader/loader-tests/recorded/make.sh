#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# Makes before.txt: the records of all scenarios by the engine as it was before the three upgrades. The engine comes from git, the scenarios from here.
#
#     recorded/make.sh EMPTY_FOLDER     (below the folder that has the vendored crates in its .cargo/config.toml)
set -euo pipefail
before=4a878fe363a026d8e65e55fac6f87a9bf181aa51
here=$(cd "$(dirname "$0")/.." && pwd)
to=$1
jobs=${JOBS:-8}
test ! -e "$to"
git clone -q "$here/.." "$to"
git -C "$to" checkout -q $before
test ! -e "$to/loader-tests"
# the old engine does not know the features
! grep -rq "loader_v3_unbound_instruction_data" "$to/rattlesnake"
mkdir "$to/loader-tests"
cp -r "$here"/{Cargo.toml,Cargo.lock,src,programs} "$to/loader-tests/"
cd "$to/loader-tests"
cargo build --offline --locked -j "$jobs" --bin ways
for i in $(seq 0 $((jobs - 1))); do
    ./target/debug/ways Stock "$i/$jobs" 0 7 > "part.$i" &
done
wait
for i in $(seq 0 $((jobs - 1))); do
    grep -q "^engine" "part.$i"
done
cat part.* | grep -v "^engine" | sort > all
# with the keys active it does the same as without them: this engine really does not know them
cmp <(awk -F'\t' '$2 == 0 {print $1 "\t" $3}' all) <(awk -F'\t' '$2 == 7 {print $1 "\t" $3}' all)
{
    echo "# made by recorded/make.sh with the engine of commit $before: scenario, hash of its record"
    awk -F'\t' '$2 == 0 {print $1 "\t" $3}' all
} > "$here/recorded/before.txt"
