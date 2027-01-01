#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# causes.sh : how many differences come from each of the five places where the AIs chose something else than Anza. The program `choices` has Anza's choices as switches. Each row leaves one of
# them out, and only what comes from this one stays different. Needs the programs agave and choices, takes the settings of check.sh
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
row(){ printf '%-78s ' "$3"; CHOICES=$1 KINDS=$2 ./check.sh all choices | grep "^$2 " | sed 's/^[a-z]* *//'; }
row 31 invoke "0670, all four as Anza"
row 30 invoke "0670, a program of the oldest loader may make the call"
row 29 invoke "0670, the 946 units are charged before the instruction is read"
row 27 invoke "0670, the list of accounts may lie in the input area"
row 23 invoke "0670, a key that the caller has overwritten doesn't matter"
row 16 invoke "0670, all four as the AI"
row 31 loader "0685, with the log line"
row 15 loader "0685, without it"
