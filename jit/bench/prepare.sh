#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# Extract both arms from Git. Run from the repository root. No checkout changes.
set -euo pipefail
base=0343b14ca54277b92c35b461f3877838800447bb
toolchain=3237c1496bb7566637d2bacf51c67d8c984d4e56
rev=$(git rev-parse --verify 'HEAD^{commit}')
if [[ -n $(git rev-parse --show-prefix) ]] || ! git cat-file -e "$rev:jit/bench/compare.py"; then
    echo "Run from the root of a research/j3 clone containing the paired harness." >&2
    exit 1
fi
if ! git merge-base --is-ancestor "$base" "$rev"; then
    echo "Fetch the original J3 history first. A shallow clone may omit it." >&2
    exit 1
fi
if [[ $(git -C ../rattle rev-parse HEAD) != "$toolchain" ]]; then
    echo "Expected a sibling Rattle checkout at $toolchain." >&2
    exit 1
fi
out=$(mktemp -d)
out=$(cd "$out" && pwd -P)
ln -s "$(cd ../rattle && pwd -P)" "$out/rattle"
for arm in original indexed; do
    mkdir "$out/$arm"
    git archive "$rev" | tar -x -C "$out/$arm"
done
git archive "$base" jit/specs/Native.antt jit/proofs/Run.antt | tar -x -C "$out/original"
cmp "$out/original/jit/bench/src/main.rt" "$out/indexed/jit/bench/src/main.rt"
for file in jit/specs/Native.antt jit/proofs/Run.antt; do
    if cmp -s "$out/original/$file" "$out/indexed/$file"; then
        echo "Expected $file to differ between the two arms." >&2
        exit 1
    fi
done
printf 'Source %s\nOriginal lookup %s\nRattle %s\n' "$rev" "$base" "$toolchain" >&2
printf '%s\n' "$out"
