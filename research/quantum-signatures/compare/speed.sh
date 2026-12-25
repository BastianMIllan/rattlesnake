#!/bin/bash
# How long does one check take? Times every path of paths.txt, and RustCrypto's library built with
# the settings of Agave's releases: once with keccak 0.2.2, the version in the lock file of Agave's
# pull request 131, and once with keccak 0.2.4.
#
#   ./speed.sh [PROCESSOR] [ROUNDS]      default: processor 2, best of 5 rounds. Takes about a minute.
#
# Run build.sh and compare.sh before. Nothing else should be running, least of all on PROCESSOR and
# on the other half of its core.
set -euo pipefail
cd "$(dirname "$0")"
target=${CARGO_TARGET_DIR:-$PWD/target}
unset CARGO_TARGET_DIR
export RUSTFLAGS=-Ctarget-cpu=x86-64-v2 # as in Agave's .cargo/config.toml
cargo build --quiet --locked --profile release-with-lto --target-dir "$target/agave" -p r-rustcrypto
cp "$target/agave/release-with-lto/r-rustcrypto" bin/rustcrypto-agave
(cd r-rustcrypto-keccak024 && cargo build --quiet --locked --profile release-with-lto --target-dir "$target/keccak024")
cp "$target/keccak024/release-with-lto/r-rustcrypto-keccak024" bin/rustcrypto-agave-keccak024

list=$(mktemp)
trap 'rm -f "$list"' EXIT
{
  echo "rustcrypto-agave||bin/rustcrypto-agave"
  echo "rustcrypto-agave-keccak024||bin/rustcrypto-agave-keccak024"
  while IFS='|' read -r name env program; do
    case $name in "#"*) continue ;; esac
    if [ -x "${program#judge:}" ]; then echo "$name|$env|$program"; fi
  done < paths.txt
} > "$list"
python3 -I speed.py "$list" "${1:-2}" "${2:-5}"
