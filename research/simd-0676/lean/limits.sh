# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# To be read first by every script here, with its arguments: . limits.sh "$@"
# A limit of exactly 1 byte keeps the kernel from writing crash dumps through WSL to C: (0 does not).
prlimit --core=1:1 --pid $$
# The whole script, with all that it starts, gets 10 GB of memory and no more.
[ -n "$IN_SCOPE" ] || exec env IN_SCOPE=1 systemd-run --user --scope -q -p MemoryMax=10G -p MemorySwapMax=0 bash "$0" "$@"
space() { df -BG --output=avail /mnt/c | tail -1 | tr -dc 0-9; }; export -f space
