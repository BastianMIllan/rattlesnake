#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# recheck.sh: a second look at the theorem about a whole run and at all that it stands on. Run `bazel build //vm:vm //fang/...` first.
#
# AnTT, Rattle's logic, has a small second checker, antt-core. It does not use the code that turns our files into full
# proofs. It has two kernels, and we use both: each has to accept every proof. For the second one, called "proved", the
# authors of AnTT have proved that its rules accept no proof of false without an axiom. They have not published this
# proof, and it does not cover the code around the rules (antt/README.md in Rattle's folder).
#
# BAZEL names another program for Bazel, JOBS the number of threads, and ANTT_CORE an antt-core that is built already.
#
# This script builds antt-core in Rattle's folder. Then antt-core checks what the build has left: the logic, Rattle's
# crates that we use, and seven of ours: vm, tables, steps, checker, handlers, entry and whole. The script prints for each
# main theorem what it rests on. "Native code" is the part of antt-core that computes with numbers, characters and strings.
#
# Exit status 0: antt-core has accepted everything, and no theorem uses an axiom.
set -euo pipefail
cd "$(dirname "$0")/../.."
bazel=${BAZEL:-bazel}
jobs=${JOBS:-$(nproc)}
rattle=$(realpath ../rattle)
core=${ANTT_CORE:-$rattle/rattle/build/cargo/release/antt-core}
if [ ! -x "$core" ]; then
    env -C "$rattle/antt" CARGO_TARGET_DIR="$rattle/rattle/build/cargo" cargo build --release --locked --package antt-core
fi

work=$(mktemp -d)
trap 'rm -r "$work"' EXIT

# The checked files: those of our crates, the logic, and those of each crate that ours use.
if ! crates=$("$bazel" query 'kind("^_library rule", deps(//fang/whole:whole))' 2> "$work/bazel"); then
    tail -n 5 "$work/bazel"
    echo "Bazel could not list the crates that this folder uses."
    exit 1
fi
bin=$(realpath bazel-bin)
ours=(vm fang/tables fang/steps fang/checker fang/handlers fang/entry fang/whole)
folders=()
for path in "${ours[@]}"; do
    for step in typing theorem contracts; do
        folder=$bin/$path/${path##*/}.$step.cache
        if [ ! -d "$folder" ]; then
            echo "The checked files of $path are missing. Run \`bazel build //vm:vm //fang/...\` first."
            exit 1
        fi
        folders+=("$folder")
    done
done
folders+=("$bin/external/rattle+/compiler/backend_logic")
for label in $crates; do
    path=${label/#@rattle\/\//external\/rattle+\/}
    path=${path#//}
    folders+=("$bin/${path/://}.contracts.cache")
done

# One folder with links to all of them. A few names are there once for each crate, with the part of Rattle's library that
# the crate uses. The first one is taken. If another crate needs more than it has, antt-core says so and refuses.
mkdir "$work/all"
declare -A seen
for folder in "${folders[@]}"; do
    for file in "$folder"/*.oantt "$folder"/long/*.oantt; do
        name=${file##*/}
        if [ -e "$file" ] && [ -z "${seen[$name]:-}" ]; then
            seen[$name]=1
            printf '%s\0' "$file"
        fi
    done
done | xargs -0 ln -s -t "$work/all"

names=()
shown=()
theorems=(
    whole:Whole.whole_engine whole:Called.called_engine whole:Called.clear_promise whole:Called.block_stays whole:Called.new_block
    whole:Handlers.first_keeps whole:Handlers.system_keeps whole:Handlers.system_ends whole:Handlers.slow_keeps
    whole:Handlers.slow_ends whole:Handlers.finish_keeps whole:Example.promises whole:Example.example
    entry:Whole.whole_run entry:Clean.empty_again entry:Next.clears entry:Next.finds_zeros
    handlers:Promises.takes_promise handlers:Promises.ran_promise handlers:Promises.reads_promise handlers:Promises.gives_promise
    checker:WholeRun.whole_run checker:Engine.right_rows checker:Order.in_order
)
for x in "${theorems[@]}"; do
    names+=("${x%%:*}, ${x#*:}")
    shown+=(--show "Rattle-${x%%:*}-specs.Lemmas.${x#*:}")
done
# The last theorem about a crate: every function in its src/ does what its contract says.
for path in "${ours[@]}"; do
    crate=${path##*/}
    last=$(cd "$bin/$path/$crate.theorem.cache" && ls | grep "^Rattle-$crate-crate-link\(\.piece.*\)\?\.oantt\$" | sort | tail -n 1)
    names+=("$crate, all functions in src/")
    shown+=(--show "${last%.oantt}.theorem")
done

out=$work/out
# AnTT's library declares two axioms, excluded middle and choice. They may be there. Whether a theorem uses them is printed.
if ! "$core" --kernel both -j "$jobs" --step-limit 400000000000 --memory-limit 256GiB --arena-nodes 4000000000 \
    --allow-native-ext nat,char,string --allow-axioms Prim.Axiom.lem,Prim.Axiom.ac \
    "${shown[@]}" "$work/all" > "$out" 2>&1; then
    tail -n 20 "$out" | cut -c 1-400
    echo "NOT PASSED"
    exit 1
fi
grep '^kernel: ' "$out"
grep '^checked: ' "$out"
mapfile -t rests < <(grep '^-- it rests on ' "$out")
if [ ${#rests[@]} != ${#names[@]} ]; then echo "antt-core has shown ${#rests[@]} theorems, not ${#names[@]}."; echo "NOT PASSED"; exit 1; fi
good=1
for i in "${!names[@]}"; do
    echo "${names[$i]}: ${rests[$i]#-- }"
    case ${rests[$i]} in *'axioms: none') ;; *) good=0 ;; esac
done
if [ $good = 0 ] || [ "$(tail -n 1 "$out")" != passed ]; then echo "NOT PASSED"; exit 1; fi
echo passed
