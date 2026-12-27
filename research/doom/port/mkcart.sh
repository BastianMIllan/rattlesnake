#!/bin/bash
# mkcart.sh NAME file.o... : links the objects and writes carts/NAME/{game.elf,text.bin,rodata.bin,ram.bin,cart.json}
set -e; H=$(cd "$(dirname "$0")" && pwd); P=${PLATFORM_TOOLS:-$HOME/.cache/solana/v1.57/platform-tools}/llvm/bin; N=$1; shift; O=$H/../carts/$N; mkdir -p $O
$P/ld.lld -z notext -T $H/map.ld "$@" -o $O/game.elf
for s in rodata text data; do $P/llvm-objcopy -O binary --only-section=.$s $O/game.elf $O/$s.bin; done; mv $O/data.bin $O/ram.bin
$P/llvm-readelf -s -W $O/game.elf > $H/obj/$N.syms; E=$($P/llvm-readelf -s -W $O/game.elf | awk '$8=="_end"{print $2}'); L=$(( (0x$E - 0x400000060 + 4095) / 4096 * 4096 ))
echo "{\"name\":\"$N\",\"entry\":0,\"ram_len\":$L,\"text_sha256\":\"$(sha256sum $O/text.bin | cut -d' ' -f1)\"}" > $O/cart.json; cat $O/cart.json; ls -l $O | awk 'NR>1{print $5,$9}' | tr '\n' ' '; echo
