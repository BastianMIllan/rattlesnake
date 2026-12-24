#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# mistakes.sh [NAME ...]: do the proofs about a whole run notice a mistake? This script plants twenty-four, one at a time,
# in copies of the crates tables, steps, handlers, entry and whole, and builds them. The build has to refuse every one of
# them. The unchanged copies come first and have to pass. A refused copy shows that these proofs do not pass with the
# mistake. It does not show that the changed claim is false.
#
# Some mistakes are in a function, some in a function and in what is said about it, so that the function still keeps its
# contract, and some in a promise that the theorem asks of the engine or in one that a function gives. For the last three
# kinds a crate above has to notice it, so that one is copied, too. The mistakes for the checker are in ../checker/mistakes.sh.
#
# While copies are built they are in a folder fang/mistake_* of this repository. Then the script deletes it, and also what
# Bazel has made of it, which is up to 100 MB each time. The files of the crates do not change.
# Exit status 0: the unchanged copies have passed, and all mistakes were refused.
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
    if [ -n "$copy" ] && [ -d "bazel-bin/$copy" ]; then chmod -R u+w "bazel-bin/$copy" && rm -r "bazel-bin/$copy"; fi
    copy=
}
trap 'clean; rm -f "$log"' EXIT
trap 'exit 130' INT TERM
cd "$here/../.." || exit 2

# make_copy CRATE ...: the crates, in one new folder. Where one of them uses another one of them, it uses the copy.
make_copy() {
    local crate other part
    copy=$(mktemp -d fang/mistake_XXXXXX) || exit 2
    for crate in "$@"; do
        mkdir "$copy/$crate" || exit 2
        for part in BUILD.bazel src specs lemmas proofs; do
            if [ -e "fang/$crate/$part" ]; then cp -r "fang/$crate/$part" "$copy/$crate" || exit 2; fi
        done
        for other in "$@"; do sed -i "s#\"//fang/$other\"#\"//$copy/$other\"#" "$copy/$crate/BUILD.bazel" || exit 2; done
    done
}

# plant NAME MEANING CRATES FILE FROM TO [FILE FROM TO]: builds copies in which FILE has the text TO in place of FROM.
# CRATES: the crates that are copied, each behind those that it uses. The last one is built, and with it all of them.
plant() {
    local name=$1 meaning=$2 crates=$3 file from to text rest place changes=()
    shift 3
    known+="$name "
    if [ "$names" != "  " ] && [ "${names/ $name /}" = "$names" ]; then return; fi
    # shellcheck disable=SC2086
    make_copy $crates
    while [ $# -gt 0 ]; do
        file=$1 from=$2 to=$3
        shift 3
        text=$(<"$copy/$file")
        rest=${text//"$from"/}
        if [ $((${#text} - ${#rest})) -ne ${#from} ]; then
            echo "WRONG    $name: \`$from\` has to be in $file exactly once"
            bad=1
            clean
            return
        fi
        printf '%s\n' "${text/"$from"/"$to"}" > "$copy/$file"
        changes+=("$file: \`$from\` is now \`$to\`")
    done
    if "$bazel" build "//$copy/${crates##* }" > "$log" 2>&1; then
        echo "WRONG    $name: NOT REFUSED"
        bad=1
    else
        # Where the first error is. A build that fails without one says nothing about the proof.
        place=$(grep -A 3 '^error' "$log" | grep -m 1 -o "$(basename "$copy")/[A-Za-z/]*\.\(antt\|rt\):[0-9]*")
        if [ -n "$place" ]; then
            echo "refused  $name, at ${place#*/}"
        else
            echo "WRONG    $name: the build failed for another reason"
            tail -n 20 "$log"
            bad=1
        fi
    fi
    echo "         $meaning"
    printf '         %s\n' "${changes[@]}"
    clean
}

for crates in tables "steps handlers entry whole"; do
    # shellcheck disable=SC2086
    make_copy $crates
    if ! "$bazel" build "//$copy/${crates##* }" > "$log" 2>&1; then
        echo "WRONG    the unchanged copies do not pass"
        tail -n 40 "$log"
        exit 1
    fi
    clean
done
echo "passes   the unchanged copies"

# The interpreter behind the machine code
plant one_call_more 'The interpreter allows one open call more than the chain.' steps \
    steps/src/one.rt 'if m.depth == 64 {' 'if m.depth == 65 {'
plant one_unit_more 'The interpreter goes on for one instruction when all units are used.' steps \
    steps/src/one.rt 'if budget <= m.used {' 'if budget < m.used {'
plant one_byte_behind 'An access may end one byte behind a region.' steps \
    steps/src/memory.rt 'n <= len - (a - r.start)' 'n <= len - (a - r.start) + 1'
plant any_frame 'The interpreter goes back into the machine code though r10 is not that of the frame.' steps \
    steps/src/run.rt 'if !whole && m.used < budget && m.regs[10] == tenth {' 'if !whole && m.used < budget {'
plant called_again 'The interpreter is not told that a system call has been done, and may do it again.' 'handlers whole' \
    handlers/specs/Handler.antt 'next.behind ≡ 1' 'next.behind ≡ next.behind'
plant other_rights 'The interpreter may be told that a region can be written which cannot.' 'handlers whole' \
    handlers/specs/Handler.antt '(area areas k).writable ≡ (region mem k).writable' '(area areas k).writable ≡ (area areas k).writable'
# The tables
plant one_region_more 'One region more than there are rows is accepted.' tables \
    tables/src/fill.rt 'if 615 < given.len() {' 'if 616 < given.len() {'
plant old_rows 'Rows of the program before stay behind those of this one.' tables \
    tables/src/fill.rt 'give_up(kept, rows, last, counts.rows.max(r), words[33]);' 'give_up(kept, rows, last, r, words[33]);'
plant heap_behind 'The heap is opened for a store that ends one byte behind it.' tables \
    tables/src/heap.rt '|| len - at < bytes {' '|| len - at + 1 < bytes {'
plant closed_row 'A store that ends behind a closed region gets the copy of this region.' tables \
    tables/src/first.rt ' || row.loads[0] - at < bytes {' ' {'
# In front of a run and behind it
plant result_of_r1 'The result of a program is read from the word of r1: wrong in the code and in its definition.' entry \
    entry/src/outcome.rt 'value: words[0],' 'value: words[1],' \
    entry/specs/Entry.antt 'value = get_or words 0 0;' 'value = get_or words 1 0;'
plant too_many_units 'A program may have 2^31 units, which the counter shows as less than none: wrong in the code and in its definition.' entry \
    entry/src/prepare.rt 'call.units < 1 << 31' 'call.units <= 1 << 31' \
    entry/specs/Entry.antt 'pub budget : c.units < 2 ^ 31' 'pub budget : c.units ≤ 2 ^ 31'
plant heap_end 'Nobody looks how far the code writes to the heap without a check: wrong in the code and in its definition.' entry \
    entry/src/prepare.rt '(unchecked.max(call.heap.min(len)).max(1) + 63)' '(call.heap.min(len).max(1) + 63)' \
    entry/specs/Entry.antt 'pub heap : p.heap_end ≤ low b.rows' 'pub heap : low b.rows ≤ low b.rows'
plant other_heap 'Only the place of the stack is compared, not that of the heap: wrong in the code and in its definition.' entry \
    entry/src/outcome.rt 'if words[33].wrapping_add(1 << 33) == stack && words[34] == heap.host {' 'if words[33].wrapping_add(1 << 33) == stack {' \
    entry/specs/Entry.antt 'eqb (stack_of words) (area c.areas.now 1).host && eqb (get_or words 34 0) (area c.areas.now 2).host' \
    'eqb (stack_of words) (area c.areas.now 1).host'
plant last_byte 'The last byte that others have written to the stack is not named: wrong in the code and in its definition.' entry \
    entry/src/written.rt '((stack.min(STACK) + FRAME - 1) / FRAME)' '((stack.min(STACK) + FRAME - 2) / FRAME)' \
    entry/specs/Entry.antt '(j : ℕ) → j < stack → stack_of old + j < get_or old 22 0' '(j : ℕ) → j + 1 < stack → stack_of old + j < get_or old 22 0'
plant front_cleared '`clear` promises to leave the end of the heap as it was.' 'entry whole' \
    entry/src/clear.rt 'ensures heap { Zeroed end.now.low end.now.high heap.old heap.new }' 'ensures heap { Zeroed end.now.low (length heap.old) heap.old heap.new }'
plant prepared_never '`prepare` promises something only when it answers false.' 'entry whole' \
    entry/src/prepare.rt 'result ≡ true → Prepared' 'result ≡ false → Prepared'
# What the theorem asks of the engine
plant open_tables 'The code may have the right to write the parts of the state block that belong to Rust.' entry \
    entry/specs/Statement.antt 'OfRust m.block a → m.writable a ≡ false' 'OfRust m.block a → m.writable a ≡ m.writable a'
plant open_code 'The process may have the right to write the machine code.' whole \
    whole/specs/Statement.antt 'pub rights : Rights e.program e.map e.text place mem c.areas.now' 'pub rights : e.text ≡ e.text'
plant any_regions "Agave's mapping may have other regions than \`prepare\` was given." whole \
    whole/specs/Statement.antt 'pub regions : Regions e.program place mem c.areas.now cpu.bytes' 'pub regions : mem ≡ mem'
plant unpaid 'The units of a system call are not taken from the counter.' whole \
    whole/specs/Handlers.antt 'e.budget - result.used' 'e.budget - u.used'
plant old_place 'The engine goes on with the old place of an account that it has copied.' whole \
    whole/specs/Handlers.antt 'rest.Knows new u.mem u.log after.bytes' 'rest.Knows place u.mem u.log after.bytes'
plant last_unwritten 'The marks leave out the last byte of the stack that the interpreter has written.' whole \
    whole/specs/Handlers.antt 'from Prim.Native.Nat use ℕ, ◌%◌, ◌*◌, ◌-◌' 'from Prim.Native.Nat use ℕ, ◌%◌, ◌*◌, ◌+◌, ◌-◌' \
    whole/specs/Handlers.antt 'low_of areas 1 ≤ m.stack' 'low_of areas 1 ≤ m.stack + 1'
plant one_unit_less 'The specification has one unit less than the engine.' whole \
    whole/specs/Statement.antt 'from Prim.Native.Nat use ℕ, ◌%◌, ◌<◌, ◌^◌' 'from Prim.Native.Nat use ℕ, ◌%◌, ◌<◌, ◌^◌, ◌+◌' \
    whole/specs/Statement.antt 'pub units : e.budget ≡ c.units' 'pub units : e.budget + 1 ≡ c.units'

for name in "$@"; do
    if [ "${known/ $name /}" = "$known" ]; then
        echo "WRONG    $name: there is no mistake with this name"
        bad=1
    fi
done
if [ $bad -eq 0 ]; then echo "All mistakes were refused."; else echo "NOT ALL AS IT SHOULD BE."; fi
exit $bad
