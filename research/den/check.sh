#!/bin/bash
# check.sh: checks every proof, lets the second checker do it again, writes den.so from the source, and compares it with the one in this folder.
# It needs AnTT and svm-antt in deps/, see README.md. It starts with an empty cache, so nothing is taken from an earlier run.
set -eu
cd "$(dirname "$0")"
antt=${ANTT:-$PWD/deps/rattle-src/antt/target/release/antt}; core=$(dirname "$antt")/antt-core
tmp=$(mktemp -d); trap 'rm -r "$tmp"' EXIT
mkdir "$tmp/empty"; export ANTT_CACHE_DIR=$tmp/empty

echo "the program and the proofs:"
(cd program && "$antt" check --no-cache .) > "$tmp/program.txt" 2>&1 || { cat "$tmp/program.txt"; exit 1; }
(cd proof && "$antt" check .) > "$tmp/proof.txt" 2>&1 || { cat "$tmp/proof.txt"; exit 1; }
grep -h "checked together" "$tmp/program.txt" "$tmp/proof.txt"

# antt-core reads what the first checker has written and checks every item again, with the other kernel. It has to know the theorems by name,
# and none of them may rest on an axiom. These are the ones in README.md, and two about the numbers and the signatures.
echo "the second checker:"
show=()
for t in All.{den-does,den-out,den-keeps,den-pays,all-paid} Trace.{den-trace,no-other-way,no-sixth} Live.{sell-live,move-live} \
  Live2.{open-live,buy-live,creator-live,rewards-live,pool-live} File.file-{runs,does,out,keeps,trace,no-other-way,no-sixth,always-pays,from-the-start} \
  File.file-{opens,buys,sells,pays-creator,pays-rewards,moves,makes-pool,stays-inside} Numbers.numbers Seeds.den-seeds; do show+=(--show "denproof.$t"); done
if [ -x "$core" ]; then
  "$core" -j 4 --allow-native-ext nat --hashes "${show[@]}" "$tmp/empty" > "$tmp/core.txt" 2>&1 || { grep -v "content hash" "$tmp/core.txt" | tail; exit 1; }
  n=$(grep -c "axioms: none$" "$tmp/core.txt"); [ "$n" = $((${#show[@]} / 2)) ] || { echo "only $n theorems without an axiom"; exit 1; }
  echo "$(grep -h "^checked: " "$tmp/core.txt"), $n theorems, none of them rests on an axiom: $(tail -1 "$tmp/core.txt")"
else echo "antt-core isn't built, so this is left out"; fi

echo "the file:"
"$antt" nf --whole --no-cache --step-limit 5000000000 --memory-limit 16GiB program/src/Elf.antt denElf > "$tmp/den.txt" 2> "$tmp/notes.txt" || { cat "$tmp/notes.txt"; exit 1; }
python3 - "$tmp/den.txt" den.so <<'PY'
import hashlib, re, sys
made = bytes(map(int, re.findall(r'\d+', open(sys.argv[1]).read())))
here = open(sys.argv[2], 'rb').read()
print(len(made), 'bytes, SHA-256', hashlib.sha256(made).hexdigest())
print('the same as den.so' if made == here else 'DIFFERENT from den.so')
sys.exit(made != here)
PY
