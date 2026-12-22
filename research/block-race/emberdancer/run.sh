#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# run.sh DATA repaired|off [option of drive.py ...] : one replay of a converted window with the raced settings, without network
#   LIB=FILE      libfd_exec_sol_compat.so built with measure.patch (default: next to this script)
#   TRJITT=FILE   libleansvm_jit.so of trjitt (default: ../bin/libleansvm_jit.so, made by ../setup.sh trjitt)
#   STORE=FILE    keeps the compiled programs for the next run (default: DATA/store.bin); the first run fills it and is slow
#   CPUS=LIST     the first one runs the blocks, the others compile (default: 2,4,6,8)
# The compiled code lies on 2 MB pages, as in the validator. That needs a private tmpfs with huge=always, mounted without root; if the kernel refuses it, the script stops.
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd); stop(){ echo "STOP: $*" >&2; exit 1; }
[ $# -ge 2 ] && [ -d "$1" ] || { sed -n '/^# run.sh/,/^set /s/^# \{0,1\}//p' "$0" >&2; exit 1; }
DATA=$(cd "$1" && pwd); MODE=$2; shift 2
LIB=${LIB:-$HERE/libfd_exec_sol_compat.so}; TRJITT=${TRJITT:-$HERE/../bin/libleansvm_jit.so}; STORE=${STORE:-$DATA/store.bin}; CPUS=${CPUS:-2,4,6,8}
[ -f "$DATA/meta.json" ] || stop "$DATA is not a converted window, convert.py makes one"
[ -f "$LIB" ] || stop "$LIB is missing, see \"Run it\" in README.md"
[ -f "$TRJITT" ] || stop "$TRJITT is missing, ../setup.sh trjitt makes it. Without it Emberdancer would interpret every program"
LIB=$(realpath "$LIB"); TRJITT=$(realpath "$TRJITT")
case $MODE in
  repaired) SET="EMBERDANCER_TOKEN_FASTPATH=1 EMBERDANCER_TOKEN_MEMO_BY_KIND=1 EMBERDANCER_CONVEYOR=0";;
  off)      SET="EMBERDANCER_TOKEN_FASTPATH=0";;
  *) echo "repaired or off?" >&2; exit 1;;
esac
T=$(mktemp -d); trap 'rm -r "$T"' EXIT; mkdir "$T/huge"; cc -O2 -shared -fPIC -o "$T/hugecode.so" "$HERE/hugecode.c"
export T HERE DATA LIB
unshare -rnm bash -c 'mount -t tmpfs -o huge=always,size=6g none "$T/huge" && exec env LD_PRELOAD="$T/hugecode.so" HUGE_CODE_DIR="$T/huge" "$@"' - \
  taskset -c "$CPUS" python3 -B "$HERE/drive.py" "$DATA" so="$LIB" warm=window pda=keep $SET EMBERDANCER_RAW_TICKS=1 EMBERDANCER_VM_REPORT=1 EMBERDANCER_SIGVERIFY=1 \
  EMBERDANCER_TRJITT_LIB="$TRJITT" EMBERDANCER_JIT_POLICY=full EMBERDANCER_JIT_STORE="$STORE" EMBERDANCER_JIT_WORKERS=1 EMBERDANCER_JIT_CPUS="${CPUS#*,}" EMBERDANCER_EXEC_WORKERS=1 "$@"
