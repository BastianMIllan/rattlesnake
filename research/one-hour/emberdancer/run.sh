#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# run.sh TEST PACK WINDOW LIBRARY [hour] [OPTION VALUE ...] : one run of Emberdancer's own replay test with the settings of our tables, in name spaces of its own:
# no administrator rights, no network. It needs 16 hardware threads, 18 GB of memory (hour: 30 GB) and a kernel that allows an unprivileged `unshare`.
#   TEST     its program unit-test/test_replay_multitile, built with measure.patch          PACK      what convert.py has written
#   WINDOW   the window itself: receipts.bin, and blocks.bin with --archive 1               LIBRARY   libleansvm_jit.so of trjitt
#   hour     for thousands of blocks: the cache of accounts that its author sets for a validator, room for 6 million accounts and for the native code of all programs
# An option given here takes the place of the one below. The line "clock:" has the time, "receipts:" the comparison with the chain, "pass" comes at the end.
#   --slots N              blocks (default: all of the pack)
#   --archive 0|1          1 (default): the blocks are read and unpacked while the clock runs, as in the other program; 0: before it (convert.py --shreds)
#   --cached 0|1           1 (default): the accounts of the start are in its cache, as its author has it; 0: in its file, as in the other program
#   --paths 0|1            kept paths
#   --prefault 0|1         1 (default): all its memory is taken before the clock, as a validator does it
#   --jit-store FILE       keeps compiled programs from one run to the next (the first run fills it; --drain 1 waits until everything is compiled)
# TMPDIR: where its file of accounts and its shared memory lie.
set -euo pipefail
[ $# -ge 4 ] || { sed -n '4,18s/^# \?//p' "$0"; exit 2; }
export TEST=$(realpath "$1"); PACK=$(realpath "$2"); WINDOW=$(realpath "$3"); LIBRARY=$(realpath "$4"); shift 4

# Eight execution tiles and three compiler tiles, as its author runs it. --cpus: this test, replay, accdb, execrp ..., jit ...
declare -A OPTION=([--slots]=$(($(stat -c %s "$PACK/index.bin") / 96)) [--archive]=1 [--cached]=1 [--paths]=0 [--prefault]=1 [--execrp]=8 [--jit-tiles]=3 [--vm-mode]=tiered
                   [--token-fastpath]=1 [--cpus]=15,0,1,2,4,6,8,10,12,14,3,13,11,9 [--cache-gib]=7 [--progcache-mib]=1024 [--jit-code-mib]=1024)
if [ "${1:-}" = hour ]; then
  shift
  OPTION+=([--max-accounts]=6000000 [--cache-gib]=11 [--progcache-mib]=4096 [--jit-code-mib]=4096 [--txncache-mib]=512 [--live-slots]=128)
fi
while [ $# -ge 2 ]; do OPTION[$1]=$2; shift 2; done
[ $# = 0 ] || { echo "an option without a value: $1"; exit 2; }
if [ "${OPTION[--archive]}" = 1 ]; then
  OPTION[--archive]=$WINDOW; OPTION[--shred-version]=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["shred_version"])' "$WINDOW/window.json")
else
  unset 'OPTION[--archive]'
fi
ARGS=(--pack "$PACK" --receipts "$WINDOW" --jit-lib "$LIBRARY")
for k in "${!OPTION[@]}"; do ARGS+=("$k" "${OPTION[$k]}"); done

export DIR=$(mktemp -d "${TMPDIR:-/tmp}/ember.XXXXXX"); mkdir "$DIR/shm" "$DIR/work"
trap 'rm -r "$DIR"' EXIT
# Its set-up wants a network interface with a way out; nothing is sent. Its workspaces lie on a file system in memory with pages of 2 MB.
unshare -U --map-current-user --keep-caps -m -n bash -c '
  { ip link set lo up; ip link add dummy0 type dummy; ip addr add 10.9.9.2/24 dev dummy0; ip link set dummy0 up; ip route add default via 10.9.9.1; } 2> /dev/null
  mount -t tmpfs -o huge=always,size=30g,mode=700 none "$DIR/shm" && mkdir "$DIR/shm/.normal" "$DIR/shm/.huge" "$DIR/shm/.gigantic"
  ulimit -n 1048576 2> /dev/null || ulimit -n $(ulimit -Hn)
  exec "$TEST" --shmem-path "$DIR/shm" --work-dir "$DIR/work" --log-path "" "$@"' - "${ARGS[@]}"
