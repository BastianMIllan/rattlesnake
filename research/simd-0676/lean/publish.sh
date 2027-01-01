#!/bin/bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# publish.sh [READING] : puts into every recording of the engine without the feature what the text asks for in this reading (Model.lean), and judges the result.
# It shows that the rules can be followed in every one of these chains, before any engine with the feature is judged.
. "$(dirname "$0")/limits.sh" "$@"; cd "$(dirname "$0")"; export R=${1:-nearest}; T=$(mktemp -d -p out); export T
ls engines/base/rec | xargs -P 4 -I{} sh -c 'timeout 100 out/judge publish $R engines/base/rec/{} > $T/{} 2>&1 || true'
cat $T/* | grep -v '^YES' | cut -c1-400 | head -40
echo "reading $R: $(cat $T/* | grep -c '^YES') of $(ls $T | wc -l) completed recordings follow the rules"; rm -rf $T
