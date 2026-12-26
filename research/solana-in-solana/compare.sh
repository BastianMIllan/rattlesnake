#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# compare.sh [N] [SEED]: the same runs on Agave 4.5.1, and in our VM as a Solana program (rattlesnake.so) on the engine of Agave 4.5.1.
# Each run prints one line: the result or the fault, the compute units, the place, the open calls, a hash of all memory, and the log.
# The two lines have to be the same.
#
#   1. ten programs that ship with Agave, N inputs each       difftest/inputs.py
#   2. every kind of access at the ends of every region       difftest/edges.py
#   3. generated programs, 200 of each version, N/50 inputs   difftest/programs.py
#
# The VM gets the whole stack of 64 calls and the whole heap here, and hands them back, so that every byte is compared. That is more
# memory than a real transaction gets. `host small` stays within a transaction's limits.
cd "$(dirname "$0")" || exit 1
export N=${1:-5000} SEED=${2:-1} HERE=$PWD D=../../difftest WORK=${WORK:-work}
export AGAVE=${AGAVE:-../../agave/target/release/agave-run} HOST=${HOST:-host/target/release/host} VM=${VM:-rattlesnake.so}
cd $D && . ./crates.sh && R=$(crate_dir solana-program-binaries-4.5.1)/src/programs && cd "$HERE" || exit 1
mkdir -p "$WORK"
both() { # NAME PROGRAM.so CASES
  "$AGAVE" exec "$2" "$3" 2> /dev/null | tail -n +2 > "$WORK/$1.a" && "$HOST" cases "$VM" "$2" "$3" > "$WORK/$1.o" 2> "$WORK/$1.units" || echo "$1 broke off: $(head -c 200 "$WORK/$1.units")"
  paste -d'\n' "$WORK/$1.a" "$WORK/$1.o" | awk -v name="$1" '
    NR % 2 { a = $0; next }
    { o = $0; if (o ~ / nm:/) { nm++; next } n++ }
    a == o { split(a, f, " "); if (f[2] == "F") fault++; else if (f[3] == "0") ok++; else err++; next }
    { if (++bad <= 2) print "DIFFERENT " name " run " NR / 2 "\n  Agave " substr(a, 1, 250) "\n  ours  " substr(o, 1, 250) }
    END { print "RUNS", name, n + 0, bad + 0, ok + 0, err + 0, fault + 0, nm + 0 }'
  rm -f "$3"
}
real() { python3 $D/inputs.py "$1" "$N" "$SEED" "$WORK/$1.bin" && both "$1" "$2" "$WORK/$1.bin"; }
ends() { python3 $D/edges.py "$1" "$WORK/ends$1.so" "$WORK/ends$1.bin" && both "ends$1" "$WORK/ends$1.so" "$WORK/ends$1.bin"; }
made() { python3 $D/programs.py "$1" "$2" $((N / 50)) "$WORK/made$1-$2.so" "$WORK/made$1-$2.bin" && both "made$1-$2" "$WORK/made$1-$2.so" "$WORK/made$1-$2.bin"; }
export -f both real ends made
{
  echo "ends 0"; echo "ends 3"
  echo "real memo1 $R/spl_memo-1.0.0.so"; echo "real memo3 $R/spl_memo-3.0.0.so"; echo "real memo4 $R/spl_memo-4.0.0.so"
  echo "real ptoken $R/spl_p_token-1.0.0.so"; echo "real token2022 $R/spl_token_2022-10.0.0.so"; echo "real config $R/core_bpf_config-3.0.0.so"
  echo "real stake $R/core_bpf_stake-5.1.0.so"; echo "real alt $R/core_bpf_address_lookup_table-3.0.0.so"
  echo "real feature $R/core_bpf_feature_gate-0.0.1.so"; echo "real ata $R/spl_associated_token_account-1.1.1.so"
  for ((s = SEED * 1000; s < SEED * 1000 + 200; s++)); do echo "made 0 $s"; echo "made 3 $s"; done
} | xargs -P "${JOBS:-16}" -I{} bash -c '{}' > "$WORK/all.txt"
grep -v '^RUNS' "$WORK/all.txt"
awk '
  function show(name, k) { return sprintf("%-31s %7d runs, %d different (%d ended with 0, %d with an error, %d stopped by a fault). Left out: %d that call something our VM does not have", name, n[k], b[k], o[k], e[k], f[k], m[k]) }
  function add(k) { n[k] += $3; b[k] += $4; o[k] += $5; e[k] += $6; f[k] += $7; m[k] += $8 }
  /^RUNS/ {
    k = $2
    if (k ~ /^made/) k = "generated programs, version " substr(k, 5, 1)
    if (k ~ /^ends/) k = "ends of all regions, version " substr(k, 5, 1)
    names[k]; add(k); add("all")
  }
  END { for (k in names) print show(k, k) | "sort"; close("sort"); print show("ALL", "all"); exit b["all"] > 0 }' "$WORK/all.txt"
