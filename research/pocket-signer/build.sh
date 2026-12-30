#!/bin/bash
# The pocket signer in one command: signer.gbc out of the sources in src/.
#   ./build.sh          everything: check the proofs, let Lean write the reader's program, make the signer's tables, draw, assemble
#   ./build.sh fast     the same without the proofs (for work on the screens)
#   ./build.sh clean    forget everything that was built, then everything
# Needs Lean 4.36.0 (through elan), Python 3 and gcc. No other package, no network.
set -euo pipefail
cd "$(dirname "$0")"; ROOT=$PWD; W=$ROOT/build
export PATH="$HOME/.elan/bin:$PATH" LEAN_NUM_THREADS=${LEAN_NUM_THREADS:-2}
say() { printf '== %s\n' "$*"; }
[ "${1:-}" = clean ] && rm -rf "$W"
mkdir -p "$W"; cp -rp src/. "$W"/
AXIOMS="$W/axioms.txt"

if [ "${1:-}" != fast ]; then
  say "1 Lean: check every proof (only the axioms propext, Classical.choice, Quot.sound are allowed)"
  if grep -rnE '\b(sorry|admit|native_decide|implemented_by|extern|axiom|unsafe|opaque)\b' "$W"/lean/Reader "$W"/lean/Main.lean; then echo "not allowed in the proofs"; exit 1; fi
  (cd "$W/lean"; ulimit -c 0; lake build Reader.Check 2>&1) > "$AXIOMS" || { cat "$AXIOMS"; exit 1; }
  python3 check/axioms.py "$AXIOMS"
fi
say "2 Lean: write the reader's program (main.code, subs.code, refuse.code)"
(cd "$W/lean"; ulimit -c 0; lake build reader > "$W/reader.log" 2>&1 || { cat "$W/reader.log"; exit 1; }; .lake/build/bin/reader code .)
say "3 signer: tables and unrolled code"
(cd "$W/sign"; python3 tables.py; python3 gentab.py; python3 gen.py)
say "4 screens: font, pictures, demo messages"
(cd "$W/ui"; python3 gfx.py; python3 demos.py)
say "5 emulator"
gcc -O2 -o "$W/tools/gb" "$W/tools/gb.c"
say "6 assemble"
(cd "$W/ui"; python3 ../tools/asm.py main.asm ../sign/sign.asm ../lean/reader.asm -I ../sign -I ../lean -D REALREAD=1 -D REALSIGN=1 -o "$ROOT/signer.gbc" -s "$ROOT/signer.sym")
say "7 look at the finished file"
python3 check/look.py
