#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# recheck.sh: a second look at the theorems. Run `bazel build //fang/checker:checker` first.
#
# AnTT, Rattle's logic, has a small second checker, antt-core. It does not use the code that turns our files into full
# proofs. It has two kernels, and we use both: each has to accept every proof. For the second one, called "proved", the
# authors of AnTT have proved that its rules accept no proof of false without an axiom. They have not published this
# proof, and it does not cover the code around the rules (antt/README.md in Rattle's folder).
#
# BAZEL names another program for Bazel, JOBS the number of threads, and ANTT_CORE an antt-core that is built already.
#
# This script builds antt-core in Rattle's folder. Then antt-core checks what the build has left: the logic, all crates
# that this folder uses, and this folder. The script prints for each main theorem what it rests on. "Native code" is the
# part of antt-core that computes with numbers, characters and strings.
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

# The checked files: those of this folder, the logic, and those of each crate that this folder uses.
if ! crates=$("$bazel" query 'kind("^_library rule", deps(//fang/checker:checker))' 2> "$work/bazel"); then
    tail -n 5 "$work/bazel"
    echo "Bazel could not list the crates that this folder uses."
    exit 1
fi
bin=$(realpath bazel-bin)
own=$bin/fang/checker/checker
folders=("$own.typing.cache" "$own.theorem.cache" "$own.contracts.cache" "$bin/external/rattle+/compiler/backend_logic")
for label in $crates; do
    path=${label/#@rattle\/\//external\/rattle+\/}
    path=${path#//}
    folders+=("$bin/${path/://}.contracts.cache")
done
if [ ! -d "$own.theorem.cache" ] || [ ${#folders[@]} -lt 5 ]; then
    echo "The checked files are missing. Run \`bazel build //fang/checker:checker\` first."
    exit 1
fi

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

# Rattle writes one theorem for each function in src/: it does what its contract says. They lie in several numbered
# files. This finds the one for a function by its name.
names=()
shown=()
function_theorem() {
    local file found=
    for file in "$own.theorem.cache"/Rattle-checker-crate-theorems*.oantt; do
        if grep -aqF "@{$1}" "$file"; then found=$(basename "$file" .oantt); fi
    done
    if [ -z "$found" ]; then
        echo "There is no theorem for the function $1."
        exit 1
    fi
    names+=("the function ${1#*-}")
    shown+=(--show "$found.$1")
}
function_theorem door-accepts_shared
function_theorem door-accepts_program

# The last theorem about this folder: every function in src/ does what its contract says.
last=$(cd "$own.theorem.cache" && ls | grep '^Rattle-checker-crate-link\(\.piece.*\)\?\.oantt$' | sort | tail -n 1)
names+=("all functions in src/")
shown+=(--show "${last%.oantt}.theorem")

theorems=(
    Engine.right_rows WholeRun.whole_run WholeThread.comes_back WholeAnswers.example
    WholeOutcome.as_specified WholeOutcome.only_one SpecGrows.what_once SpecGrows.grows_on
    Roots.sound Names.accepted Door.accepted
    Reading.finds TermsRight.promises HostSteps.step_goes HostSteps.jcc_goes Host.host_right Guest.guest_right
    Memory.load_leads MemoryStores.store_reg_leads RoutinesWhole.routine_right
    Control.jump_ends Control.stop_right Calling.by_call Calling.by_exit Fronts.calls_through SharedRight.right
    Native.natives_run
    Used.keeps Used.cleared Order.in_order Order.read_in_order
)
for name in "${theorems[@]}"; do
    names+=("$name")
    shown+=(--show "Rattle-checker-specs.Lemmas.$name")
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
