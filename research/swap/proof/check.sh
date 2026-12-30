#!/bin/bash
# proof/check.sh           checks every proof in this folder from nothing, lets the second checker do it again with its own kernel, and compares the bytes that the theorems talk about with ../swap.so
# proof/check.sh theorem   only that folder
# It needs AnTT and svm-antt in deps/ next to this folder, see README.md (or DEPS=/some/other/deps). It starts with an empty cache, so nothing is taken from an earlier run.
# theorems.txt says which theorems have to be there: the folder, the file and the name. JOBS=8 sets how much is done at once.
set -eu
cd "$(dirname "$0")"
deps=${DEPS:-$PWD/../deps}; deps=$(cd "$deps" 2> /dev/null && pwd) || { echo "deps/ isn't there: README.md says how to get it"; exit 1; }
antt=${ANTT:-$deps/rattle-src/antt/target/release/antt}; core=${CORE:-$(dirname "$antt")/antt-core}
[ -x "$antt" ] && [ -x "$core" ] || { echo "antt and antt-core aren't built: README.md says how"; exit 1; }
tmp=$(mktemp -d); trap 'rm -r "$tmp"' EXIT
cp -r ../program "$tmp/program"; mkdir "$tmp/proof"; cp -r */ "$tmp/proof/"
# svm-antt has one definition that can't be opened from outside (`putL` in Runtime/Splice.antt, one line). file/src/Trades.antt has to see it, so a copy of svm-antt is read here with one word more: `unfoldable`. Nothing else in it is changed
mkdir "$tmp/deps" "$tmp/deps/svm-antt"; ln -s "$deps/rattle-src" "$tmp/deps/rattle-src"; cp -r "$deps/svm-antt/src" "$deps"/svm-antt/*.json "$tmp/deps/svm-antt/"
sed -i 's/^pub putL :/unfoldable pub putL :/' "$tmp/deps/svm-antt/src/Runtime/Splice.antt"
[ "$(diff -r "$deps/svm-antt/src" "$tmp/deps/svm-antt/src" | grep -c '^[<>]')" = 2 ] || { echo "svm-antt isn't the version that README.md names"; exit 1; }
for f in "$tmp/program" "$tmp"/proof/*/; do sed -i "s#\"\(\.\./\)*deps/#\"$tmp/deps/#g" "$f/antt-project.json"; done

for part in ${1:-$(cut -d' ' -f1 theorems.txt | uniq)}; do
  export ANTT_CACHE_DIR=$tmp/cache-$part; mkdir "$ANTT_CACHE_DIR"
  (cd "$tmp/proof/$part" && "$antt" check -j "${JOBS:-4}" .) > "$tmp/first.txt" 2>&1 || { tail -40 "$tmp/first.txt"; exit 1; }
  echo "$part: $(grep -h "checked together" "$tmp/first.txt" | tail -1)"
  # antt-core reads what the first checker has written and checks every item again. The theorems are asked for by name, and none of them may rest on an axiom
  name=$(sed 's/.*"name": "\([a-z]*\)".*/\1/' "$part/antt-project.json"); show=(); while read -r p t; do [ "$p" = "$part" ] && show+=(--show "$name.$t"); done < theorems.txt
  "$core" -j "${JOBS:-4}" --allow-native-ext nat --hashes "${show[@]}" "$ANTT_CACHE_DIR" > "$tmp/core.txt" 2>&1 || { grep -v "content hash" "$tmp/core.txt" | tail; exit 1; }
  n=$(grep -c "axioms: none$" "$tmp/core.txt") || true; [ "$n" = $((${#show[@]} / 2)) ] || { echo "only $n theorems without an axiom"; exit 1; }
  echo "  the second checker: $(grep -h "^checked: " "$tmp/core.txt"). $n theorems, none of them rests on an axiom:"
  for ((i = 1; i < ${#show[@]}; i += 2)); do echo "    ${show[i]#"$name".}"; done
  rm -r "$ANTT_CACHE_DIR"
done
python3 compare.py
mkdir "$tmp/built"; DEPS=$deps ANTT=$antt ../build.sh "$tmp/built" > "$tmp/build.txt" || { cat "$tmp/build.txt"; exit 1; }
cmp "$tmp/built/swap.so" ../swap.so && echo "  the compiler's part: built again from ../program, and the whole file is the same"
