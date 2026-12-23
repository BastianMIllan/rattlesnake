#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# recheck.sh: a second look at the three theorems. Run `bazel build //fang/memory:memory` first.
#
# AnTT, Rattle's logic, has a small second checker, antt-core. It does not use the code that turns our files into full
# proofs. We run it with `--kernel proved`: the authors of AnTT have proved that the rules of this kernel accept no proof
# of false without an axiom. They have not published this proof, and it does not cover the code around the rules
# (antt/README.md in Rattle's folder).
#
# BAZEL names another program for Bazel, JOBS the number of threads, and ANTT_CORE an antt-core that is built already.
#
# This script builds antt-core in Rattle's folder. Then antt-core checks what the build has left: the logic, all crates
# that this folder uses, and this folder. The script prints for each theorem what it rests on. "Native code" is the part
# of antt-core that computes with numbers, characters and strings.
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

out=$(mktemp)
trap 'rm -f "$out"' EXIT

# The checked files, each crate behind those that it uses.
if ! crates=$("$bazel" query --order_output=full 'kind("^_library rule", deps(//fang/memory:memory))' 2> "$out"); then
    tail -n 5 "$out"
    echo "Bazel could not list the crates that this folder uses."
    exit 1
fi
bin=$(realpath bazel-bin)
inputs=("$bin/external/rattle+/compiler/backend_logic")
for label in $(tac <<< "$crates"); do
    path=${label/#@rattle\/\//external\/rattle+\/}
    path=${path#//}
    cache=$bin/${path/://}.contracts.cache
    if [ -d "$cache" ]; then inputs+=("$cache"); fi
done
if [ "${inputs[-1]}" != "$bin/fang/memory/memory.contracts.cache" ]; then
    echo "The checked files are missing. Run \`bazel build //fang/memory:memory\` first."
    exit 1
fi

names=(check_right load_right store_right)
shown=()
for name in "${names[@]}"; do shown+=(--show "Rattle-memory-specs.Lemmas.Theorems.$name"); done
# AnTT's library declares two axioms, excluded middle and choice. They may be there. Whether a theorem uses them is printed.
if ! "$core" --kernel proved -j "$jobs" --step-limit 400000000000 --memory-limit 256GiB --arena-nodes 4000000000 \
    --allow-native-ext nat,char,string --allow-axioms Prim.Axiom.lem,Prim.Axiom.ac \
    "${shown[@]}" "${inputs[@]}" > "$out" 2>&1; then
    tail -n 20 "$out" | cut -c 1-400
    echo "NOT PASSED"
    exit 1
fi
grep '^checked: ' "$out"
mapfile -t rests < <(grep '^-- it rests on ' "$out")
good=1
for i in "${!names[@]}"; do
    echo "${names[$i]}: ${rests[$i]#-- }"
    case ${rests[$i]} in *'axioms: none') ;; *) good=0 ;; esac
done
if [ $good = 0 ] || [ "$(tail -n 1 "$out")" != passed ]; then echo "NOT PASSED"; exit 1; fi
echo passed
