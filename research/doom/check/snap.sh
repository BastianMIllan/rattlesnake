#!/bin/bash
# snap.sh NAME PICTURES KEYS: copies the cart to check/out first, so that a rebuild in between does not disturb a long run
set -e; B=$(cd "$(dirname "$0")/.." && pwd); D=$B/check/out/$1; mkdir -p $D; for f in text.bin rodata.bin ram.bin cart.json; do cp $B/carts/$1/$f $D/; done
X="prlimit --core=1:1 $B/check/target/release/check"; sha256sum $D/text.bin | cut -c1-16; $X so $D; $X run $D $2 $3 $B/freedoom/freedoom1.wad
