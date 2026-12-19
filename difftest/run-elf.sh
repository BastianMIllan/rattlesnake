#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Differential test of the ELF loader: damaged copies of every version-0 program on disk, loaded by
# Agave's loader and by our runner's, line by line. A copy whose version field was damaged
# is left out when the runner says so: it loads only version 0.
# Usage: ./run-elf.sh [bytes of mutants per file] [seed]
cd "$(dirname "$0")"
BUDGET=${1:-40000000}
SEED=${2:-1}
. ./crates.sh
P=$(crate_dir solana-program-binaries-4.3.2)/src/programs || exit 1
S=$(crate_dir solana-sbpf-0.32.0)/tests/elfs || exit 1
AGAVE=../agave/target/release/agave-run
RUNNER=../bazel-bin/runner/runner
mkdir -p elfs
FILES=$( (ls $P/*.so; ls $S/*_sbpfv0.so $S/callx_unaligned.so $S/long_section_name.so $S/program_headers_overflow.so) )
total=0; same=0; skipped=0; bad=0; accepted=0
for f in $FILES; do
  size=$(stat -c %s "$f")
  n=$(( BUDGET / size )); [ $n -gt 4000 ] && n=4000; [ $n -lt 100 ] && n=100
  name=$(basename "$f" .so)
  rm -f elfs/m.bin elfs/ma.txt elfs/mo.txt
  python3 elfs.py mutate elfs/m.bin "$SEED" "$n" "$f" || { echo "mutate failed: $f"; exit 1; }
  "$AGAVE" load elfs/m.bin > elfs/ma.txt &
  "$RUNNER" load elfs/m.bin > elfs/mo.txt
  wait
  # Agave's reasons quote the damaged bytes, so they go before the columns are pasted.
  sed "s/ #.*//" elfs/ma.txt > elfs/ma2.txt
  sed "s/ #.*//" elfs/mo.txt > elfs/mo2.txt
  read t s k b a < <(paste -d'|' elfs/ma2.txt elfs/mo2.txt elfs/mo.txt | awk -F'|' -v name="$name" '
    { a = $1; o = $2; t++
      if (a == o) { s++; if (a ~ /^1/) acc++ }
      else if ($3 ~ /unsupported sBPF version/) k++
      else { b++; if (b <= 3) print "DIFF " name " #" NR ": agave `" $1 "` ours `" $2 "`" > "/dev/stderr" } }
    END { print t+0, s+0, k+0, b+0, acc+0 }')
  printf "%-40s %6d copies: %6d same (%d loaded), %5d other version, %d differ\n" "$name" "$t" "$s" "$a" "$k" "$b"
  total=$((total + t)); same=$((same + s)); skipped=$((skipped + k)); bad=$((bad + b)); accepted=$((accepted + a))
done
echo "TOTAL: $total damaged ELFs, $same loaded or refused alike ($accepted of them loaded), $skipped other versions, $bad differ"
