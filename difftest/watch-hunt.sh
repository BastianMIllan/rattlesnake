#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Live view of a running hunt: jobs finished, runs compared, differences, and what the CPU is doing.
L=$(dirname "$0")/hunt/log.txt
TOTAL=${1:-128}
start=$(stat -c %Y "$L" 2>/dev/null || date +%s)
while true; do
  clear
  done_jobs=$(grep -c " runs " "$L" 2>/dev/null)
  echo "sBPF bug hunt: Agave interpreter vs Agave JIT vs the proved VM"
  echo "elapsed: $(( $(date +%s) - start ))s    load: $(cut -d' ' -f1-3 /proc/loadavg)    cores: $(nproc)"
  echo
  echo "jobs finished: $done_jobs / $TOTAL"
  awk '/ runs / || / unmodeled / { for (i = 2; i < NF; i += 2) t[$i] += $(i + 1) }
       END { printf "runs compared: %d\n\nJIT vs interpreter:     %d same, %d differ only in memory after running out of budget, %d DIFFER\nproved VM vs interpreter: %d same, %d DIFFER, %d reached an unmodeled syscall (up to it: %d same, %d DIFFER)\n",
             t["runs"], t["jit-same"], t["jit-budget-memory"], t["jit-diff"], t["ours-same"], t["ours-diff"], t["ours-nm"], t["upto-same"], t["upto-diff"] }' "$L" 2>/dev/null
  echo
  echo "running now: $(pgrep -c -f 'agave-run') agave-run, $(pgrep -c -f 'runner/runner') runner, $(pgrep -c -f 'difftest gen') generators"
  grep -q BROKEN "$L" 2>/dev/null && { echo; grep BROKEN "$L" | head -3; }
  echo
  tail -n 4 "$L" 2>/dev/null | cut -c1-150
  if [ "$done_jobs" -ge "$TOTAL" ]; then echo; echo "DONE"; break; fi
  sleep 3
done
