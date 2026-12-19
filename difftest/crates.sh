# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0

# Where Cargo unpacked a crate's sources: `crate_dir NAME-VERSION`. `cargo fetch` in agave/ and
# in difftest/ unpacks every crate that the scripts read: solana-program-binaries for the prebuilt
# programs, and four releases of solana-sbpf for their test ELFs.
crate_dir() {
  local d
  for d in "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/"$1"; do
    [ -d "$d" ] && { echo "$d"; return 0; }
  done
  echo "crate $1 not found: run \`cargo fetch\` in agave/ and in difftest/" >&2
  return 1
}
