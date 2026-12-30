#!/bin/bash
# ./build.sh        writes swap.so and swap.lst again, from the sources in program/. It needs Python 3 and AnTT in deps/ (README.md says how to get it), and takes about ten seconds.
# ./build.sh DIR    writes them into another folder
# 1. program/config.json, the numbers and addresses, becomes program/src/Config.antt   2. AnTT checks the program and runs svm-antt's compiler: open, add, remove and paying out the fees
# 3. program/build.py puts buying and selling behind that, instruction by instruction from program/trade.py
set -eu
cd "$(dirname "$0")"; mkdir -p "${1:-.}"; out=$(cd "${1:-.}" && pwd)
deps=${DEPS:-$PWD/deps}; deps=$(cd "$deps" 2> /dev/null && pwd) || { echo "deps/ isn't there: README.md says how to get it"; exit 1; }
antt=${ANTT:-$deps/rattle-src/antt/target/release/antt}; [ -x "$antt" ] || { echo "antt isn't built: README.md says how"; exit 1; }
tmp=$(mktemp -d); trap 'rm -r "$tmp"' EXIT; mkdir "$tmp/cache"; export ANTT_CACHE_DIR=$tmp/cache
cp -r program "$tmp/"; sed "s#\"\.\./deps/#\"$deps/#g" program/antt-project.json > "$tmp/program/antt-project.json"; cd "$tmp/program"
python3 build.py config > src/Config.antt
"$antt" check -j "${JOBS:-4}" src/Checks.antt > "$tmp/check.txt" 2>&1 || { tail -40 "$tmp/check.txt"; exit 1; }
"$antt" nf --whole --step-limit 5000000000 src/Elf.antt swapElf > "$tmp/bytes.txt" 2> "$tmp/errors.txt" || { head -c 2000 "$tmp/errors.txt"; exit 1; }
python3 -c "import sys, re; open(sys.argv[2], 'wb').write(bytes(map(int, re.findall(r'\d+', open(sys.argv[1], encoding='utf8').read()))))" "$tmp/bytes.txt" "$tmp/compiled.so"
python3 build.py join "$tmp/compiled.so" "$tmp/swap"
cp "$tmp/swap.so" "$tmp/swap.lst" "$out/"
