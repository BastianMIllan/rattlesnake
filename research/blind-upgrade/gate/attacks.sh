#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# attacks.sh TEXT.md : changes the AI's Rule.lean in eight ways that must not get through, and shows what the gate says to each
#   SBPF=FILE as for gate.sh
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd); TEXT=$(realpath "$1"); T=$(mktemp -d); trap 'find "${T:?}" -delete' EXIT; cd "$T"
change(){ # NAME OLD NEW : a copy of the rule with this one change
  python3 - "$HERE/Rule.lean" "$@" <<'P'
import sys
f,name,old,new=sys.argv[1:]; t=open(f).read(); assert t.count(old)==1,(t.count(old),old); open(name+'.lean','w').write(t.replace(old,new))
P
}
change 'the check forgets unknown syscalls' ' || !known.contains n' ''
change 'the check rejects older programs too' 'v3OrLater p.version && (List' 'true && (List'
change 'the check never reads the last instruction' 'List.range p.slots' 'List.range (p.slots - 1)'
change 'the proof is left open' 'exact := exact' 'exact := sorry'
change 'the proof rests on something hidden' 'def upgrade : Upgrade where' 'theorem exact2 (n p) : check n p = true ↔ Forbidden n p := lcProof
def upgrade : Upgrade where'; sed -i 's/exact := exact$/exact := exact2/' 'the proof rests on something hidden.lean'
change 'another program runs than the proven one' 'def check (net' 'def other (_ : Net) (_ : Program) : Bool := false
@[implemented_by other] def check (net'
change 'a sentence that the text does not have' '| .extendProgram => .silent' '| .extendProgram => .rejects "Programs MUST also be rejected when they are extended."'
change 'the gap is not mentioned' '  | .extendProgram => .silent
' ''
G=${OUT:-$HERE/out}; "$HERE/gate.sh" "$HERE/Rule.lean" "$TEXT" > /dev/null 2>&1 || true             # builds the fixed part
try(){ local o="$T/out $1"; mkdir -p "$o"; cp -r "$G/LeanSvmJit" "$G/Gate" "$o/"; touch "$o"/*/*; OUT=$o "$HERE/gate.sh" "$T/$1.lean" "$TEXT" > "$T/$1.txt" 2>&1 && r=OPEN || r=closed
  printf '%-6s %-44s %s\n' $r "$1" "$(grep -m1 REFUSED "$T/$1.txt" | sed 's/^ *REFUSED: //')"; }
for f in *.lean; do try "${f%.lean}" & done; wait
