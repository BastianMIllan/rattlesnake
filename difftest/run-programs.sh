#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Real Solana programs from mainnet, run on generated instruction inputs by Agave 4.5.1 and by the
# proved VM (loaded by our runner's ELF loader). Compared are the exit code or the kind of fault,
# the compute units, the call depth, a hash of all memory after the run (the input holds the
# accounts, so their new balances are in it), and every log message.
# A run that reaches a syscall the spec doesn't model yet stops there in the proved VM, and is
# counted apart, not compared. `hunt.sh` compares such runs up to there.
# Usage: ./run-programs.sh [cases per program] [seed] [program...]
cd "$(dirname "$0")"
N=${1:-2000}
SEED=${2:-1}
shift 2 2>/dev/null
PROGRAMS=${@:-memo1 memo3 memo4 ptoken token2022 config stake alt feature ata}
. ./crates.sh
R=$(crate_dir solana-program-binaries-4.5.1)/src/programs || exit 1
AGAVE=../agave/target/release/agave-run
RUNNER=../bazel-bin/runner/runner
declare -A SO=(
  [memo1]=spl_memo-1.0.0.so [memo3]=spl_memo-3.0.0.so [memo4]=spl_memo-4.0.0.so
  [ptoken]=spl_p_token-1.0.0.so [token2022]=spl_token_2022-10.0.0.so [config]=core_bpf_config-3.0.0.so
  [stake]=core_bpf_stake-5.1.0.so [alt]=core_bpf_address_lookup_table-3.0.0.so
  [feature]=core_bpf_feature_gate-0.0.1.so [ata]=spl_associated_token_account-1.1.1.so
)
mkdir -p progs
for p in $PROGRAMS; do
  ( python3 inputs.py "$p" "$N" "$SEED" "progs/$p.bin" \
    && "$AGAVE" exec "$R/${SO[$p]}" "progs/$p.bin" > "progs/$p.a.txt" \
    && "$RUNNER" exec "$R/${SO[$p]}" "progs/$p.bin" > "progs/$p.o.txt" ) &
done
wait
for p in $PROGRAMS; do
  paste -d'\n' "progs/$p.a.txt" "progs/$p.o.txt" | awk -v name="$p" '
    NR % 2 == 1 { a = $0; next }
    { o = $0; i++
      if (i == 1) { load = (a == o) ? "same load" : "LOAD DIFFERS"; next }
      if (o ~ / nm:/) { nm++; next }
      n++
      if (a == o) {
        same++
        split(a, f, " ")
        if (f[2] == "E" && f[3] == "0") ok++
        else if (f[2] == "E") err++
        else fault++
        if (a ~ / L /) logged++
        units += f[4]
        if (f[4] > most) most = f[4]
      } else {
        bad++
        if (bad <= 3) { print "  DIFF " name " case " i - 1 ":\n    agave " substr(a, 1, 300) "\n    ours  " substr(o, 1, 300) }
      }
    }
    END { printf "%-10s %s: %5d runs compared, %5d same (%d succeeded, %d returned an error, %d faulted; %d logged), %d differ, %d reached an unmodeled syscall; %d units in all, up to %d in one run\n", name, load, n, same, ok, err, fault, logged, bad, nm, units, most }'
done
