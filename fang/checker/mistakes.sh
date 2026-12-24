#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# mistakes.sh [NAME ...]: does the proof notice a mistake? This script plants 28, one at a time, in a copy of this
# folder and builds the copy. The build has to refuse every one of them. The unchanged copy comes first and has to pass.
# A refused copy shows that this proof does not pass with the mistake. It does not show that the changed claim is false.
#
# Most mistakes are in the code of the checker or in a definition. Some change both in the same way, so that the code
# still does what its definition says. Then the theorems about the processor and the program have to notice it.
#
# While a copy is built it is a folder fang/mistake_* of this repository. Then the script deletes it, and also what Bazel
# has made of it, which is up to 300 MB for each copy. The files of this folder do not change.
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
    if [ -n "$copy" ] && [ -d "bazel-bin/$copy" ]; then chmod -R u+w "bazel-bin/$copy" && rm -r "bazel-bin/$copy"; fi
    copy=
}
trap 'clean; rm -f "$log"' EXIT
trap 'exit 130' INT TERM
cd "$here/../.." || exit 2

make_copy() {
    copy=$(mktemp -d fang/mistake_XXXXXX) || exit 2
    cp -r "$here"/{BUILD.bazel,src,specs,lemmas,proofs} "$copy" || exit 2
}

# plant NAME MEANING FILE FROM TO [FILE FROM TO]: builds a copy that has the text TO in place of FROM.
plant() {
    local name=$1 meaning=$2 file from to text rest place changes=()
    shift 2
    known+="$name "
    if [ "$names" != "  " ] && [ "${names/ $name /}" = "$names" ]; then return; fi
    make_copy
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
    if "$bazel" build "//$copy:checker" > "$log" 2>&1; then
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

make_copy
if "$bazel" build "//$copy:checker" > "$log" 2>&1; then
    echo "passes   the unchanged copy"
else
    echo "WRONG    the unchanged copy does not pass"
    tail -n 40 "$log"
    exit 1
fi
clean

# The bytes, and the table of values
plant any_bytes 'The bytes of an instruction are not compared with the code.' \
    src/read.rt '!same_bytes(&own, code, p, count)' 'false'
plant low_half 'The low 32 bits of a number are the number itself: wrong in the code and in its definition.' \
    src/terms.rt 'if a.plus == 0 && (c == LOW_HALF && self.node(a.node).op.is_short())' 'if a.plus == 0 && c == LOW_HALF' \
    specs/Terms.antt 'eqb a.plus 0 && (eqb c low_half && is_short (node t a.node).op)' 'eqb a.plus 0 && eqb c low_half'
# Arithmetic
plant div_swapped '`div` leaves the quotient in rdx and the remainder in rax.' \
    specs/Host.antt '(set_host (set_host h 0 q.1) 2 r.1)' '(set_host (set_host h 0 r.1) 2 q.1)'
plant any_register 'Every instruction may write rbp, which counts the compute units.' \
    src/host.rt '(r != 4 && (r != 5 && r != 7))' '(r != 4 && r != 7)'
# Memory
plant frame_end 'An access may end one byte behind the stack frame: wrong in the code and in its definition.' \
    src/memory.rt '<= 1 << 64 { Some' '<= (1 << 64) + 1 { Some' \
    specs/Memory.antt 'leb (c + n) (2 ^ 64)' 'leb (c + n) (2 ^ 64 + 1)'
plant read_only 'After a check for a load, a store may follow: wrong in the code and in its definition.' \
    src/memory.rt ' && (!stores || f.b.node == 1)' '' \
    specs/Memory.antt '
          && (not stores || eqb (node t by).b.node 1)' ''
plant store_limit 'A shared check compares stores with the limits for loads: wrong in the code and in its definition.' \
    src/routines.rt 'let first = if stores { 40 } else { 16 };' 'let first = 16;' \
    lemmas/RoutinesCode.antt 'limit stores n = cond stores 40 16 + 8 * kind n' 'limit stores n = 16 + 8 * kind n'
# Jumps and compute units
plant signed_jump 'A jump of the program that compares numbers with a sign fits a jump that ignores the sign.' \
    specs/Claims.antt 'code Jslt = X.Cond.L' 'code Jslt = X.Cond.B'
plant one_unit 'Where the machine code is left, it may have counted one unit too many.' \
    src/control.rt 'w.h.paid == w.g.ran + x.owed' 'w.h.paid == w.g.ran + x.owed + 1'
plant zero_divisor 'The checker mixes up the two ways behind the test for a division by zero.' \
    src/control.rt '(Cond::E, Flags::Compared(wide, a, b))' '(Cond::Ne, Flags::Compared(wide, a, b))'
plant no_step 'The machine code may go in a circle without a step of the program.' \
    src/control.rt '        _ => g.ran > 0,' '        _ => true,'
# Calls, and the way into the code and out of it
plant call_target 'A call leads to the instruction in front of the right one.' \
    src/calls.rt 'let next = pc as u64 + 1;' 'let next = pc as u64;'
plant other_limit 'The depth of calls is compared with another number: wrong in the code and in its definition.' \
    src/fronts.rt 'const LIMIT: u32 = 0xffff_ff30;' 'const LIMIT: u32 = 0xffff_ff38;' \
    specs/Fronts.antt 'in_block (2 ^ 32 - 208)' 'in_block (2 ^ 32 - 200)'
plant refused_goes_on 'When Rust ends a run, the machine code goes on: wrong in the code and in its definition.' \
    src/shared.rt 'cc: Cond::Ne' 'cc: Cond::E' \
    specs/Shared.antt 'Jcc X.Cond.Ne (Near d)' 'Jcc X.Cond.E (Near d)'
plant any_function 'A system call may lead to any function.' \
    src/shared.rt 'piece(&code[p..p + 15], place, x.function, sysr)' 'true'
plant copies_65 'A copy of 65 bytes moves the first 32 and the last 32: wrong in the code, in its definition and in a lemma.' \
    src/natives.rt '0x83, 0xf9, 0x40, 0x77, 0x1f' '0x83, 0xf9, 0x41, 0x77, 0x1f' \
    src/natives.rt '0x83, 0xf9,
    0x40, 0x77, 0x1f' '0x83, 0xf9,
    0x41, 0x77, 0x1f' \
    specs/Native.antt '(3, real (AluImm Cmp false (InReg 1) 64))' '(3, real (AluImm Cmp false (InReg 1) 65))' \
    lemmas/CopiesMove.antt 'if_above 1 64 q 157 188' 'if_above 1 65 q 157 188'
# What a run leaves behind in the stack and the heap
plant first_byte 'Of a store to the heap without a check only the first byte has to lie in the open part: wrong in the code and in
         its definition.' \
    src/memory.rt '(!stores || end <= heap_end as u128)' '(!stores || (c as u128) < heap_end as u128)' \
    specs/Memory.antt '(not stores || leb (c + n) heap_end)' '(not stores || leb (c + 1) heap_end)'
plant frame_not_noted 'The machine code opens a deeper frame and does not note it: wrong in the code and in its definition.' \
    src/fronts.rt '        Inst::Store { size: Size::Eight, dst: cell(DEEPEST), src: 15 },
' '' \
    specs/Fronts.antt 'Store Eight (cell_at (2 ^ 32 - 128)) 15,
' ''
plant two_frames 'One of the limits for stores goes up by two frames: wrong in the code and in its definition.' \
    src/fronts.rt 'dst: in_block(STORES), value: FRAME' 'dst: in_block(STORES), value: 2 * FRAME' \
    specs/Fronts.antt 'AluImm Add true (in_block (2 ^ 32 - 39832)) 4096' 'AluImm Add true (in_block (2 ^ 32 - 39832)) 8192'
plant limit_above 'The limits for stores to the stack may lie one byte higher.' \
    specs/Theorem.antt '+ span i ≤ suc (word bytes (cell m.block 32))' '+ span i ≤ suc (suc (word bytes (cell m.block 32)))'
plant heap_open 'Every byte of the heap may be written, whatever the state block names.' \
    specs/Theorem.antt '→ (j < heap_low m bytes) ⊎ (heap_high m bytes ≤ j)' '→ (j < heap_low m bytes) ⊎ (heap_low m bytes ≤ j)'
plant not_told 'A handler that ends the run need not name what it has written.' \
    specs/Used.antt '    → Loaded e
    → Noting e
' '    → Loaded e
    → Loaded e
'
plant byte_less 'The part of the stack that is named ends one byte lower.' \
    specs/Used.antt 'StackPart m bytes j = stack_at m bytes + j < word' 'StackPart m bytes j = stack_at m bytes + j + 1 < word'
plant others_change 'While Rust clears the named part, all other bytes of the stack and the heap may change.' \
    specs/Used.antt 'KeptOrZero before after a = (after a ≡ before a) ⊎ (after a ≡ 0)' \
    'KeptOrZero before after a = (after a ≡ before a) ⊎ (after a ≡ after a)'
# The whole program, and what the theorems say about it
plant last_return 'The code behind the last call of the program is not checked.' \
    src/check.rt 'while j < job.returns.len()' 'while j + 1 < job.returns.len()'
plant any_answer 'accepts_program promises right runs whatever it returns.' \
    src/door.rt '{ result ≡ 0 → Accepted shared.now program.now × Right shared.now program.now }' \
    '{ Accepted shared.now program.now × Right shared.now program.now }'
plant wrong_lemma 'A lemma says that a call through a register leaves r10 alone and may change r12. It is the other way round.' \
    lemmas/FrontsThrough.antt 'pub same : (n : ℕ) → n < 16 → n ≢ 10 → n ≢ 11 → gpr now n ≡ gpr cpu n' \
    'pub same : (n : ℕ) → n < 16 → n ≢ 12 → n ≢ 11 → gpr now n ≡ gpr cpu n'
plant large_budget 'The theorem allows budgets up to 2^32, twice as many units as the sign of the counter can show.' \
    specs/Engine.antt 'pub budget_small : e.budget < 2 ^ 31' 'pub budget_small : e.budget < 2 ^ 32'

for name in "$@"; do
    if [ "${known/ $name /}" = "$known" ]; then
        echo "WRONG    $name: there is no mistake with this name"
        bad=1
    fi
done
if [ $bad -eq 0 ]; then echo "All mistakes were refused."; else echo "NOT ALL AS IT SHOULD BE."; fi
exit $bad
