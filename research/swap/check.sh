#!/bin/bash
# ./check.sh         everything: the file, the 30 trades, the life of a pool, the signatures of the trades on the chain, the proof
# ./check.sh trades  the quick one: the 30 trades with our program next to PumpSwap's numbers, and the life of a pool (needs Rust and Node)
# It ends with exit code 0 only when everything that was asked for has been checked and is right.
set -u
cd "$(dirname "$0")"
SHA=7576570955b22f12ad40cf13b63a3c646320ae1f3f687eee35057596c972f0a9
missing=0; for tool in cargo node cc sha256sum; do command -v $tool > /dev/null || { echo "$tool isn't installed"; missing=1; }; done
[ $missing = 0 ] || exit 1
right=(); wrong=()
part() { local name=$1; shift; echo; echo "== $name"; if "$@"; then right+=("$name"); else wrong+=("$name"); fi; }

the_file() {
  echo "$SHA  swap.so" | sha256sum -c - || return 1
  local tmp; tmp=$(mktemp -d) || return 1
  ./build.sh "$tmp" && cmp "$tmp/swap.so" swap.so && cmp "$tmp/swap.lst" swap.lst && (cd program && python3 build.py config | cmp - src/Config.antt) && echo "the sources give the same swap.so and the same swap.lst"
  local result=$?; rm -r "$tmp" program/__pycache__ 2> /dev/null; return $result
}
ready() {
  echo "$SHA  swap.so" | sha256sum -c - || return 1
  echo "the token programs, as they are on the chain:"; node chain.mjs programs || return 1
  echo "building (the first time takes a few minutes)"; cargo build --release --locked --quiet --manifest-path replay/Cargo.toml
}
replay() { "${CARGO_TARGET_DIR:-replay/target}/release/replay" "$1"; }
the_trades() { ready && echo && replay trades; }

[ "${1:-}" = trades ] || part "the file" the_file
part "the 30 trades" the_trades
part "the life of a pool" replay life
if [ "${1:-}" != trades ]; then
  part "the 30 signatures on the chain" node chain.mjs
  part "the proof" proof/check.sh
fi
echo
for x in "${right[@]}"; do echo "right:          $x"; done
for x in "${wrong[@]}"; do echo "NOT RIGHT:      $x"; done
[ ${#wrong[@]} = 0 ]
