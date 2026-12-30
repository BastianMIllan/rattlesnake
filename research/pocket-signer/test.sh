#!/bin/bash
# Tests of the finished signer.gbc (first ./build.sh).
#   ./test.sh        from the title to the signature: demos, 90 real messages, damaged ones, power cut (1 minute)
#   ./test.sh all    also the buttons and the link port, every byte of a message, the reader on 7,000 more messages, the signer, the assembler, the emulator
# Needs Python 3 with the package `cryptography`, and gcc. The comparison with Solana's own code is check/solana/run.sh.
set -euo pipefail
cd "$(dirname "$0")"; ROOT=$PWD; W=$ROOT/build; ulimit -c 0
[ -x "$W/tools/gb" ] || { echo "first ./build.sh"; exit 1; }
echo "== from the title to the signature"; python3 check/joined.py
[ "${1:-}" = all ] || exit 0
echo "== buttons, screens, link port"; (cd "$W/ui"; python3 uitest.py "$ROOT/signer.gbc" --sign-frames 700)
echo "== is every byte of a message visible?"; python3 check/everybyte.py 40000
echo "== the reader in the cartridge against the Lean specification, every row"
for f in known bad; do gzip -dc check/messages/$f.bin.gz > "$W/$f.bin"; ROM=$ROOT/signer.gbc python3 "$W/lean/test/compare.py" "$W/$f.bin" 100; done
echo "== the signer against cryptography"; (cd "$W/sign"; ./build.sh test)
echo "== assembler and emulator"; "$W/tools/test/all.sh"
echo "== all tests ran"
