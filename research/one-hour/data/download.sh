#!/usr/bin/env bash
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# download.sh [OUT] : the raced hour as a finished window -> OUT (default ../windows/484398596)
#
# This hour begins right after the snapshot of slot 484398596, and that one stays on its public server for some days only. Without it hour.py cannot make
# the same window again. So a copy of ours lies at the release `one-hour` of this repository, in parts. This loads them, checks each one, unpacks them and
# compares every file of the window with the list in windows/. After a stop the same command goes on. It needs curl and xz, and room for the parts and for
# the window.
#   FROM=URL   another place that has the parts, for example file:///media/disk
#   KEEP=1     keeps the parts, in OUT.parts
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); slot=484398596; parts=$here/windows/$slot.parts
from=${FROM:-https://github.com/BastianMIllan/rattlesnake/releases/download/one-hour}
die() { echo "STOP: $*" >&2; exit 1; }
for p in curl xz tar sha256sum; do command -v $p > /dev/null || die "$p is missing"; done
out=$(realpath -m "${1:-$here/../windows/$slot}")
[ ! -e "$out" ] || die "$out is there already"
mkdir -p "$out.parts"; cd "$out.parts"

good() { echo "$1  $2" | sha256sum -c --status 2> /dev/null; }
while read -r sum name; do
  ! good "$sum" "$name" || continue
  echo "loading $name"
  curl -fL --retry 5 --continue-at - -o "$name" "$from/$name" || die "the transfer broke off, the same command goes on. If it stops at once again: delete $PWD/$name"
  good "$sum" "$name" || die "$PWD/$name is not the file of the list. Delete it and start again"
done < "$parts"

echo "unpacking"
mkdir -p new; sed 's/^[^ ]*  //' "$parts" | xargs cat | xz -dc | tar -xf - -C new
(cd new && sha256sum -c --quiet "$here/windows/$slot.sha256") || die "the window is not the one of the list"
mv new "$out"
if [ "${KEEP:-0}" != 1 ]; then sed 's/^[^ ]*  //' "$parts" | xargs rm; cd /; rmdir "$out.parts"; fi
echo "done: every file of $out is the one of data/windows/$slot.sha256"
