#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# engine.sh NAME REPO REV : builds both test programs with the engine of this revision, records all chains, judges them next to the recordings of the engine
# without the feature (engines/base), and attacks those that follow the rules. REPO is only read. The result is in engines/NAME/summary.txt and attacks.txt.
. "$(dirname "$0")/limits.sh" "$@"; cd "$(dirname "$0")"; set -e
bash recorder/build.sh "$1" "$2" "$3"; bash recorder/record.sh "$1"
[ "$1" = base ] && exit
bash judge.sh "$1"
# in the reading that accepts the most
R=$(sed -n "s/^  the nearest of them: \([0-9]*\):.*/\1/p" engines/$1/summary.txt); bash attacks.sh $R engines/$1/rec > engines/$1/attacks.txt || true; echo "attacks in reading $R: $(tail -1 engines/$1/attacks.txt)"
