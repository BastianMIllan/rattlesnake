#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# freeze.sh "REASON" : adds the sha256 of every file that decides something, with the time and the reason, to FROZEN.txt, and commits it here. Nothing is pushed.
cd "$(dirname "$0")"; set -e; [ -n "$1" ] || { echo "a reason, please"; exit 1; }; [ -d .git ] || git init -q -b main
{ echo "== $(date '+%Y-%m-%d %H:%M:%S %z') : $1"; sha256sum Rule.lean Layout.lean Judge.lean Theorems.lean Inspect.lean Format.lean Model.lean Attacks.lean Main.lean lean-toolchain *.sh *.py recorder/rec.rs recorder/patch.py recorder/build.sh recorder/record.sh recorder/from/*.rs ${NEXT12:-..}/open13/src/main.rs; echo; } >> FROZEN.txt
git add -A; P=${NAMES:-~/rattle-fast/git/push-simd}; git -c user.name="$(git -C $P log -1 --format=%an)" -c user.email="$(git -C $P log -1 --format=%ae)" commit -q -m "$1"; git log -1 --format='%H %ci %s'
