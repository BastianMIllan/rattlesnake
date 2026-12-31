#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# fang.sh PROGRAM WINDOW RECORD [options] : runs Fang on 8 threads with its settings of research/one-hour (replay/contestants.txt), and writes the results to RECORD
set -euo pipefail
ulimit -c 0; ulimit -n 1048576 2> /dev/null || ulimit -n "$(ulimit -Hn)"
read -ra words <<< "$(grep '^fang ' "$(dirname "$0")/../../one-hour/replay/contestants.txt")"; vars=()
for w in "${words[@]:2}"; do case $w in --*) ;; *) vars+=("$w");; esac; done
prog=$1 window=$2 rec=$3; shift 3
files=$(mktemp -d "${FILES:-${TMPDIR:-/tmp}}/files.XXXXXX"); trap 'find "${files:?}" -delete' EXIT
env "${vars[@]}" "$prog" "$window" --engine=overlap --threads=8 "--files=$files" "--record=$rec" "$@"
