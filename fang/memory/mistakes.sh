#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# mistakes.sh [NAME ...]: does the proof notice a mistake? This script plants ten, one at a time, in a copy of this
# folder and builds the copy. The build has to refuse every one of them. The unchanged copy comes first and has to pass.
# A refused copy shows that this proof does not pass with the mistake. It does not show that the changed claim is false.
#
# While a copy is built it is a folder fang/mistake_* of this repository. The files of this folder do not change.
# Exit status 0: the unchanged copy has passed, and all mistakes were refused.
set -u
here=$(cd "$(dirname "$0")" && pwd)
bazel=${BAZEL:-bazel}
names=" $* "
known=" "
copy=
bad=0
log=$(mktemp)
clean() {
    if [ -n "$copy" ]; then rm -r "$copy"; fi
    copy=
}
trap 'clean; rm -f "$log"' EXIT
trap 'exit 130' INT TERM
cd "$here/../.." || exit 2

make_copy() {
    copy=$(mktemp -d fang/mistake_XXXXXX) || exit 2
    cp -r "$here"/{BUILD.bazel,src,specs,lemmas,proofs} "$copy" || exit 2
}

# plant NAME FILE FROM TO MEANING: builds a copy that has the text TO in place of FROM.
plant() {
    local name=$1 file=$2 from=$3 to=$4 meaning=$5 text rest place
    known+="$name "
    if [ "$names" != "  " ] && [ "${names/ $name /}" = "$names" ]; then return; fi
    make_copy
    text=$(<"$copy/$file")
    rest=${text//"$from"/}
    if [ $((${#text} - ${#rest})) -ne ${#from} ]; then
        echo "WRONG    $name: \`$from\` has to be in $file exactly once"
        bad=1
        clean
        return
    fi
    printf '%s\n' "${text/"$from"/"$to"}" > "$copy/$file"
    if "$bazel" build "//$copy:memory" > "$log" 2>&1; then
        echo "WRONG    $name: NOT REFUSED"
        bad=1
    else
        # Where the first error is. A build that fails without one says nothing about the proof.
        place=$(grep -A 3 '^error' "$log" | grep -m 1 -o "$(basename "$copy")/[a-z]*/[A-Za-z]*\.antt:[0-9]*")
        if [ -n "$place" ]; then
            echo "refused  $name, at ${place#*/}"
        else
            echo "WRONG    $name: the build failed for another reason"
            tail -n 20 "$log"
            bad=1
        fi
    fi
    echo "         $meaning"
    echo "         $file: \`$from\` is now \`$to\`"
    clean
}

make_copy
if "$bazel" build "//$copy:memory" > "$log" 2>&1; then
    echo "passes   the unchanged copy"
else
    echo "WRONG    the unchanged copy does not pass"
    tail -n 40 "$log"
    exit 1
fi
clean

# The machine code
plant one_byte_behind specs/Code.antt 'jump_over X.Cond.Ae' 'jump_over X.Cond.A' \
    'The jump lets the first byte behind a region pass.'
plant signed_compare specs/Code.antt 'jump_over X.Cond.Ae' 'jump_over X.Cond.Ge' \
    'The jump takes the distance for a signed number: addresses below a region pass.'
plant low_half specs/Code.antt 'X.AluOp.Cmp X.Width.W64 (reg 11)' 'X.AluOp.Cmp X.Width.W32 (reg 11)' \
    'The check compares only 32 bits: an address 4 GiB behind a region passes.'
plant last_byte specs/Code.antt '0 (count - 1))' '0 (count - 2))' \
    'A check of many bytes does not look at the last one.'
plant wrong_limit specs/Code.antt '(eqb count 8) 2 0)' '(eqb count 8) 1 0)' \
    'A check of eight bytes uses the limit for four.'
plant wide_load specs/Code.antt 'op (X.Op.Mov X.Size.S32 (reg to)' 'op (X.Op.Mov X.Size.S64 (reg to)' \
    'A load of four bytes reads eight.'
# What the tables have to fulfil
plant loose_limit specs/Memory.antt 'get_or [ 0, 3, 7 ] class 0' 'get_or [ 0, 3, 3 ] class 0' \
    'The limit for eight bytes may be four too high.'
plant read_only_row specs/Memory.antt '(writes ≡ true → ' '(writes ≡ false → ' \
    'A row may allow stores into a region that is read-only.'
plant tables_in_reach specs/Memory.antt 'own (homes j + k) ≡ false' 'own (homes j + k) ≡ own (homes j + k)' \
    'The tables may lie in a region that the program can write.'
# What the example says
plant past_the_end lemmas/Example.antt \
    'load_too_long : Ends false (2 ^ 32 + 17) λ last. rip last ≡ code_at + 105' \
    'load_too_long : Ends false (2 ^ 32 + 17) λ last. rip last ≡ code_at + 45' \
    'A load of eight bytes that ends one byte behind its region is said to get past the check.'

for name in "$@"; do
    if [ "${known/ $name /}" = "$known" ]; then
        echo "WRONG    $name: there is no mistake with this name"
        bad=1
    fi
done
if [ $bad -eq 0 ]; then echo "All mistakes were refused."; else echo "NOT ALL AS IT SHOULD BE."; fi
exit $bad
