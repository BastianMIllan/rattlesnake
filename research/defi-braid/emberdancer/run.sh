#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# run.sh WINDOW [--files=DIR] [--judge-cpus=LIST] [--slots=N] [--paths=0|1] [--early=0|1] [--warm] : one run of Emberdancer's own replay test over a window,
# started and judged like the programs of ../../one-hour/replay, so that ../race.py can take it as a contestant
#
#   EMBERDANCER_DIR   its source tree, with unit-test/test_replay_multitile built somewhere under build/ (README.md)
#   TRJITT_LIB        libleansvm_jit.so of trjitt
#   --files=DIR       where its file of accounts and its shared memory lie during the run (default: TMPDIR, else ../work)
#   --judge-cpus=LIST processors outside the clock for the thread of the test that compares receipts. Without it that thread is on one of the others
#   --slots=N         only the first N blocks
#   --paths=0|1       its kept paths (default 0)
#   --early=0|1       it runs transactions of the block early and keeps the result if nothing they read has changed (default 1, as in the test)
#   --warm            a control: a run before this one fills a store with the native code of all programs, and the timed run starts with it
#
# The processors on the clock are those that this script may run on (race.py sets them). The settings are those of ../../one-hour/emberdancer/run.sh,
# with a smaller cache for accounts, and with room for a bank per block: these blocks bring no certificates, so no block becomes final while the test runs.
# The blocks are read and unpacked on the clock (--archive), and the accounts of the start lie in its cache (--cached 1).
# It prints what the test printed, and then RESULT {...} and RIGHT ..., or WRONG ... The run is right if the test ended well, compared every receipt of the
# window and found none different, and if the hash over its bank hashes is the one over those of slots.idx.
set -euo pipefail
HERE=$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")" && pwd); ROOT=$(dirname "$HERE"); HOUR=$(cd "${HOUR:-$ROOT/../one-hour}" && pwd)
[ $# -ge 1 ] || { sed -n '/^# run.sh/,/^set /s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"; exit 2; }
die(){ echo "WRONG $*"; exit 1; }
WINDOW=$(realpath "$1"); shift
JUDGE=; SLOTS=; PATHS=0; EARLY=1; WARM=0; FILES=${TMPDIR:-}
for a in "$@"; do
  case $a in
    --files=*) FILES=${a#*=};; --judge-cpus=*) JUDGE=${a#*=};; --slots=*) SLOTS=${a#*=};; --paths=*) PATHS=${a#*=};; --early=*) EARLY=${a#*=};; --warm) WARM=1;;
    *) die "no option $a";;
  esac
done
[ -d "${EMBERDANCER_DIR:-}" ] || die "EMBERDANCER_DIR does not name the source tree of Emberdancer"
[ -f "${TRJITT_LIB:-}" ] || die "TRJITT_LIB does not name libleansvm_jit.so"
EMBERDANCER_DIR=$(realpath "$EMBERDANCER_DIR"); TRJITT_LIB=$(realpath "$TRJITT_LIB")
TEST=$(find "$EMBERDANCER_DIR/build" -path '*/unit-test/test_replay_multitile' -type f | head -1)
[ -x "$TEST" ] || die "no unit-test/test_replay_multitile under $EMBERDANCER_DIR/build"
WORK=${WORK:-$ROOT/work}; mkdir -p "$WORK"; WORK=$(cd "$WORK" && pwd)
FILES=${FILES:-$WORK}; mkdir -p "$FILES"

# The input of the test, once per window (convert.py of ../../one-hour, not on any clock)
PACK=$WORK/emberdancer-$(basename "$WINDOW")-$(sha256sum < "$WINDOW/SHA256SUMS" | cut -c1-12)
if [ ! -f "$PACK/index.bin" ]; then
  [ ! -e "$PACK.part" ] || find "$PACK.part" -delete
  python3 "$HOUR/emberdancer/convert.py" "$WINDOW" "$EMBERDANCER_DIR" "$PACK.part" >&2
  mv "$PACK.part" "$PACK"
fi
ALL=$(($(stat -c %s "$PACK/index.bin") / 96)); SLOTS=${SLOTS:-$ALL}
LIVE=$((SLOTS + 16)); [ "$LIVE" -ge 128 ] || LIVE=128
SHRED=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["shred_version"])' "$WINDOW/window.json")
CPUS=$(python3 -c 'import os; print(",".join(map(str, sorted(os.sched_getaffinity(0)))))')
# Its C code for the usual instructions of SPL Token is on, as over the hour, if the window has that program. Without it the test, run as threads, calls it a fault that the code was never used
TOKEN=$(python3 -c 'import sys; b = open(sys.argv[1], "rb").read(); t = bytes.fromhex("06ddf6e1d765a193d9cbe146ceeb79ac1cb485ed5f5b37913a8cf5857eff00a9"); print(int(any(b[p:p + 32] == t and b[p + 93] for p in range(0, len(b), 104))))' "$WINDOW/accounts.idx")
ARGS=(--pack "$PACK" --receipts "$WINDOW" --archive "$WINDOW" --shred-version "$SHRED" --jit-lib "$TRJITT_LIB" --slots "$SLOTS" --cached 1 --prefault 1
      --live-slots "$LIVE" --execrp 8 --jit-tiles 3 --vm-mode tiered --token-fastpath "$TOKEN" --cpus "$CPUS" --cache-gib 4 --progcache-mib 1024 --jit-code-mib 1024)
[ -z "$JUDGE" ] || ! grep -q -- --judge-cpus "$TEST" || ARGS+=(--judge-cpus "$JUDGE")

# Its set-up wants a network interface with a way out; nothing is sent. Its workspaces lie on a file system in memory with pages of 2 MB.
# Where the kernel allows no name spaces to a user, they lie in /dev/shm and its tiles are threads of one process.
if [ "$(id -u)" = 0 ]; then SPACES=(-m -n); elif unshare -U --map-current-user true 2> /dev/null; then SPACES=(-U --map-current-user --keep-caps -m -n); else SPACES=(); fi
one(){ # DIR OPTION ... : one run of the test
  local dir=$1 rc=0 shm; shift
  mkdir -p "$dir/work"
  if [ ${#SPACES[@]} -gt 0 ]; then
    mkdir -p "$dir/shm"
    unshare "${SPACES[@]}" bash -c '
      { ip link set lo up; ip link add dummy0 type dummy; ip addr add 10.9.9.2/24 dev dummy0; ip link set dummy0 up; ip route add default via 10.9.9.1; } 2> /dev/null
      mount -t tmpfs -o huge=always,size=24g,mode=700 none "$1/shm" && mkdir "$1/shm/.normal" "$1/shm/.huge" "$1/shm/.gigantic"
      ulimit -n 1048576 2> /dev/null || ulimit -n $(ulimit -Hn)
      exec "$2" --shmem-path "$1/shm" --work-dir "$1/work" --log-path "" "${@:3}"' - "$dir" "$TEST" "$@"
  else
    shm=$(mktemp -d /dev/shm/emberdancer.XXXXXX); mkdir "$shm/.normal" "$shm/.huge" "$shm/.gigantic"
    ulimit -n 1048576 2> /dev/null || ulimit -n "$(ulimit -Hn)"
    "$TEST" --threads --sandbox 0 --shmem-path "$shm" --work-dir "$dir/work" --log-path "" "$@" || rc=$?
    find "$shm" -delete
    return $rc
  fi
}
DIR=$(mktemp -d "$FILES/emberdancer.XXXXXX"); trap 'find "$DIR" -delete 2> /dev/null || true' EXIT

if [ "$WARM" = 1 ]; then # several compiler tiles write STORE.0, STORE.1, ...
  STORE=$PACK/native-$(sha256sum < "$TRJITT_LIB" | cut -c1-12)-$SLOTS
  if [ ! -s "$STORE" ] && [ ! -s "$STORE.0" ]; then
    one "$DIR/fill" "${ARGS[@]}" --paths 0 --early "$EARLY" --jit-store "$STORE" --drain 1 > "$DIR/fill.log" 2>&1 || { tail -n 20 "$DIR/fill.log"; die "the run that fills the store did not end well"; }
  fi
  ARGS+=(--jit-store "$STORE")
fi

# The files of the window leave the memory of Linux, as before the other contestants: converting or filling the store has read them again
python3 -c '
import os, sys
for name in os.listdir(sys.argv[1]):
    path = os.path.join(sys.argv[1], name)
    if os.path.isfile(path):
        f = os.open(path, os.O_RDONLY); os.posix_fadvise(f, 0, 0, os.POSIX_FADV_DONTNEED); os.close(f)' "$WINDOW"
RC=0; one "$DIR/run" "${ARGS[@]}" --paths "$PATHS" --early "$EARLY" > "$DIR/log" 2>&1 || RC=$?
cat "$DIR/log"
[ "$RC" = 0 ] || die "the test of Emberdancer ended with status $RC"

python3 - "$DIR/log" "$WINDOW" "$SLOTS" "$TEST" "$TRJITT_LIB" << 'PY'
import hashlib, json, re, struct, sys
from pathlib import Path

log, window, most = Path(sys.argv[1]).read_text(errors='replace'), Path(sys.argv[2]), int(sys.argv[3])
LETTERS = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz'


def base58(b):
    n, s = int.from_bytes(b, 'big'), ''
    while n:
        n, r = divmod(n, 58)
        s = LETTERS[r] + s
    return '1' * (len(b) - len(b.lstrip(b'\0'))) + s


def wrong(text):
    print('WRONG', text)
    sys.exit(1)


# slots.idx: 384 bytes per slot, the first row is the block before the window (../../one-hour/data/FORMAT.md)
rows, hashes, blocks, transactions, units = (window / 'slots.idx').read_bytes(), hashlib.sha256(), 0, 0, 0
for p in range(384, len(rows), 384):
    r = rows[p:p + 384]
    if struct.unpack_from('<I', r, 16)[0] & 1:  # a skipped slot
        continue
    hashes.update(r[224:256])
    transactions += struct.unpack_from('<I', r, 48)[0]
    units += struct.unpack_from('<Q', r, 64)[0]
    blocks += 1
    if blocks == most:
        break

result = re.search(r'result: .*? slots (\d+) txns (\d+) wall_ms [0-9.]+ .*? slot_ms_p50 ([0-9.]+) slot_ms_p99 ([0-9.]+) hashes (\S+)', log)
clock = re.search(r'clock: raw_ms ([0-9.]+) ticks \d+ reading_ms ([0-9.]+)', log)
receipts = re.search(r'receipts: (\d+) of (\d+) compared, (\d+) different, (\d+) messages missed', log)
memory = re.search(r'memory: (\d+) MiB of the workspaces were used', log) or re.search(r'(\d+) MiB of workspaces are in memory(?![\s\S]*MiB of workspaces are in memory)', log)
if not (result and clock and receipts and re.search(r'\bpass\s*$', log, re.M)):
    wrong('the test of Emberdancer did not print its result, its clock, its receipts and "pass"')
if 'falling back to --vm-mode interp' in log:
    wrong('Emberdancer could not load the library of trjitt and ran in its interpreter')
if (int(result[1]), int(result[2])) != (blocks, transactions):
    wrong('%s blocks and %s transactions, the window has %d and %d' % (result[1], result[2], blocks, transactions))
if result[5] != base58(hashes.digest()):
    wrong('the hash over the bank hashes differs: the window has %s, here %s' % (base58(hashes.digest()), result[5]))
compared, of, different, missed = map(int, receipts.groups())
if (compared, of, different, missed) != (transactions, transactions, 0, 0):
    wrong(receipts[0])
sha = lambda p: hashlib.sha256(Path(p).read_bytes()).hexdigest()
print('RESULT ' + json.dumps(dict(
    engine='emberdancer', ms=float(clock[1]), reading_ms=float(clock[2]), blocks=blocks, transactions=transactions, compute_units=units,
    receipts=compared, different=different, missed=missed, judge=dict(receipts=compared, fields='error, fee, units'),
    most_memory_mb=int(memory[1]) if memory else 0, hash_of_bank_hashes=result[5], ms_per_block=dict(half=float(result[3]), of_100=float(result[4])),
    test=sha(sys.argv[4]), library=sha(sys.argv[5])), sort_keys=True))
print('RIGHT %d bank hashes and %d receipts (error, fee, units) are those of the window' % (blocks, compared))
PY
