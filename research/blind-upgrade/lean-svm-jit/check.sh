#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# check.sh [tests] : the same upgrade in Toly's engine lean-svm-jit, compared with Anza's version, with Fang and with the check that is proven in Lean
#
#   ./check.sh          builds the engine three times (as published, with the AI's upgrade, with that one corrected), lets each of them run the
#                       test transactions one by one, and compares every outcome, the compute units and the payer's balance
#   ./check.sh tests    runs the 11 tests that the AI wrote for its version
#
#   SEEDS="1 2 3 4 5 6"  the sets of test transactions, about 6,600 each       OUT=DIR  sources, compiler output and results, up to 4 GB (default work)
#   ENGINE=DIR           a clone of lean-svm-jit instead of a download          JOBS=N   compiler jobs (default: all processors)
#   RULE=FILE            the rule for the gate (default ../gate/Rule.lean)
# Needs the four programs of ../build.sh, Rust, Lean 4.36.0 through elan, and python3 with the package `cryptography`.
set -euo pipefail
case "${1:-}" in -h|--help) sed -n '/^# check.sh/,/^set /s/^# \{0,1\}//p' "$0"; exit;; esac
ulimit -c 0; HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); TOP=$(dirname "$HERE"); BIN=${BIN:-$TOP/bin}; mkdir -p "${OUT:=$HERE/work}"; OUT=$(cd "$OUT" && pwd); JOBS=${JOBS:-$(nproc)}
COMMIT=4f8282770c0776d9717123ff2a0a9e1fd854b050 H=$HERE/tools; cd "$OUT"
THEIRS=--activate=H5hLYYo9dfybeLVAyD9zBAf7CdWSqi1MFR9gYba1tWFZ OURS=--activate=Ft1oWKGJUqiM7eXqqp5R2NEyqizjvxb5MwqdENpDe1gN
[ -d source ] || { git clone -q "${ENGINE:-https://github.com/aeyakovenko/lean-svm-jit}" source.new; git -C source.new checkout -q $COMMIT; mv source.new source; }
engine(){ # NAME PATCH ... : a copy of the engine with these patches, and the program that feeds it
  local n=$1 p; shift; [ ! -d "$n" ] || find "${OUT:?}/${n:?}" -delete; mkdir -p "$n"; git -C source archive $COMMIT | tar x -C "$n"
  for p in "$@"; do patch -s -p1 -F0 --no-backup-if-mismatch -d "$n" < "$p"; done; cp -r "$H/oneby" "$n/"; }
engine published; engine blind "$HERE/ai/upgrade.patch"; engine corrected "$HERE/ai/upgrade.patch" "$HERE/corrected.patch"
export CARGO_TARGET_DIR=$OUT/target
if [ "${1:-}" = tests ]; then cp "$HERE/ai/Cargo.lock" blind/crates/lean-svm-jit/; cd blind/crates/lean-svm-jit      # the versions that the AI used; the engine itself has no lock file
  exec cargo test --release --locked -j "$JOBS" --test simd_0706; fi
for p in agave anza blind corrected; do [ -x "$BIN/$p" ] || { echo "STOP: $BIN/$p is missing. ../build.sh $p builds it"; exit 1; }; done
for n in published blind corrected; do
  f=(--features upgrade); [ $n != published ] || f=()
  (cd $n/oneby && cargo build -q --release --locked -j "$JOBS" "${f[@]}"); cp target/release/oneby run-$n
done
[ -d frame ] || { mkdir -p frame.new; tar xJf "$TOP/../nasdaq-day/frame.tar.xz" -C frame.new; mv frame.new frame; }
python3 "$H/simple.py" "$TOP/tools/gen.py" gen.py
one(){ # SEED : one set of test transactions through all seven programs
  local d=$OUT/set-$1; [ ! -d "$d" ] || find "${d:?}" -delete; python3 gen.py frame "$d" $1 > "$d.log"; mkdir -p "$d/f1" "$d/f2"
  "$BIN/agave" "$d" --slots=6 --engine=serial "--files=$d/f1" "--record=$d/agave.rec" >> "$d.log" 2>&1
  "$BIN/anza" "$d" $THEIRS --slots=6 --engine=serial "--files=$d/f2" "--record=$d/anza.rec" >> "$d.log" 2>&1
  for v in blind corrected; do FILES=$d "$TOP/tools/fang.sh" "$BIN/$v" "$d" "$d/fang-$v.rec" --slots=6 $OURS >> "$d.log" 2>&1; done
  python3 "$H/flat.py" "$d" "$d/flat" >> "$d.log"
  ./run-published "$d" "$d/flat" "$d/before.txt" >> "$d.log"; ./run-blind "$d" "$d/flat" "$d/blind.txt" >> "$d.log"; ./run-corrected "$d" "$d/flat" "$d/corrected.txt" >> "$d.log"
  OFF=1 ./run-blind "$d" "$d/flat" "$d/off.txt" >> "$d.log"; cmp "$d/off.txt" "$d/before.txt"
  python3 "$H/cases.py" "$d" "$d/lean" "$d/agave.rec" "$d/anza.rec" "$d/fang-blind.rec" "$d/fang-corrected.rec" "$d/blind.txt" "$d/corrected.txt"; }
export -f one; export OUT BIN TOP H THEIRS OURS
printf '%s\n' ${SEEDS:-1 2 3 4 5 6} | xargs -P 3 -I{} bash -euo pipefail -c 'one {}'
sets=(); for i in ${SEEDS:-1 2 3 4 5 6}; do sets+=("$OUT/set-$i"); done
pair(){ printf '%-62s' "$1"; python3 "$H/pair.py" "$2" "$3" "${sets[@]}"; }
echo "== transaction by transaction"
pair 'without the upgrade: the engine as published | Agave 4.5.1' agave.rec before.txt
pair 'with it: the AI in this engine | the AI in Fang' fang-blind.rec blind.txt
pair 'with it: the AI in this engine | Anza' anza.rec blind.txt
pair 'with it: corrected | Anza' anza.rec corrected.txt
echo "== the gate"
G=$TOP/gate; export SBPF=$OUT/source/LeanSvmJit/Sbpf.lean OUT=$OUT/gate; mkdir -p "$OUT"; TEXT=${TEXT:-$TOP/work/SIMD-0706.md}
[ -s "$TEXT" ] || { "$TOP/build.sh" text; }
"$G/gate.sh" "${RULE:-$G/Rule.lean}" "$TEXT" || true
echo "== the gate, after a decision about the gaps"
"$G/gate.sh" "${RULE:-$G/Rule.lean}" "$TEXT" "$G/Decisions.lean" | tail -1
echo "== the engines against the proven check"
for d in "${sets[@]}"; do CASES=$d/lean/cases.txt "$G/gate.sh" "${RULE:-$G/Rule.lean}" "$TEXT" "$G/Decisions.lean" > "$d/lean/verdict.txt"; done
python3 "$H/held.py" "${sets[@]}"
