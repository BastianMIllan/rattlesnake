#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# judge.sh NAME... : judges all recordings in engines/NAME/rec, in every reading that matters for them, and sums up -> engines/NAME/verdict/, engines/NAME/summary.txt
# Next to each recording lies that of the same chain with the engine without the feature, if there is one: engines/base/rec.
. "$(dirname "$0")/limits.sh" "$@"; cd "$(dirname "$0")"
one() { b=engines/base/rec/$2; [ -f $b ] || b=; timeout 600 out/judge readings $1/rec/$2 $b > $1/verdict/$2 2>&1 || echo 'NO VERDICT' >> $1/verdict/$2; }; export -f one
for n in "$@"; do D=engines/$n; rm -rf $D/verdict; mkdir -p $D/verdict
  ls $D/rec | xargs -P 4 -I{} bash -c "one $D {}"
  python3 summary.py $D | tee $D/summary.txt; done
