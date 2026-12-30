#!/bin/sh
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# Makes kernel.ptx out of kernel.c, and the program for the tests out of probe.c. Needs clang (18 or newer) with the target nvptx64, and nothing from NVIDIA.
set -e
cd "$(dirname "$0")"
to_ptx() {
    printf '// Copyright 2026 The rattlesnake Authors\n// SPDX-License-Identifier: Apache-2.0\n// Made from %s by make.sh\n' "$1" > "$2"
    clang --target=nvptx64-nvidia-cuda -march=sm_75 -O3 -ffreestanding -Wall -Werror -S -o - "$1" >> "$2"
}
to_ptx kernel.c kernel.ptx
to_ptx probe.c ../check/probe.ptx
