#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# fang.sh PROGRAM WINDOW RECORD [options] : runs Fang on 8 threads with its settings of research/one-hour (replay/contestants.txt), and writes the results to RECORD.
# With - instead of RECORD it compares every result with the recorded one
set -euo pipefail
ulimit -c 0; ulimit -n 1048576 2> /dev/null || ulimit -n "$(ulimit -Hn)"
ROOT=$(cd "$(dirname "$0")" && pwd); until [ -f "$ROOT/MODULE.bazel" ] || [ "$ROOT" = / ]; do ROOT=$(dirname "$ROOT"); done
read -ra words <<< "$(grep '^fang ' "$ROOT/research/one-hour/replay/contestants.txt")"; vars=()
for w in "${words[@]:2}"; do case $w in --*) ;; *) vars+=("$w");; esac; done
prog=$1 window=$2 rec=("--record=$3"); [ "$3" != - ] || rec=(); shift 3
files=$(mktemp -d "${FILES:-${TMPDIR:-/tmp}}/files.XXXXXX"); trap 'find "${files:?}" -delete' EXIT
env "${vars[@]}" "$prog" "$window" --engine=overlap --threads=8 "--files=$files" "${rec[@]}" "$@"
