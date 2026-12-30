# The signer: Ed25519 (RFC 8032) in SM83 assembly
Entries in bank 16 (that bank must be mapped): Sign $4000, PublicKey $4003, SetSeed $4006 (hl = 32 bytes outside $4000-$7FFF and $D000-$DFFF), SetTestKey $4009,
ForgetKey $400C (the next call makes the key anew; called at power-on, because RAM can survive a short time without power).
In: length u16 at $C000, message in WRAM bank 1. Out in WRAM bank 3: signature $D000 (64 bytes), public key $D040 (32 bytes). SVBK is restored. Uses WRAM banks 3 and 4.
wTick (a word in WRAM0) must be defined outside: address of a routine in ROM0 that is called 30 to 70 times on the way, 0 = none; it has to keep ROM bank 16.
Without SetSeed the public TEST KEY 00 01 .. 1f is used. The first call makes the key (about 2 s), later ones reuse it. Stack: below 24 bytes plus the hook.
Build and test: `./build.sh test` in build/sign.

| file | what |
|---|---|
| sign.asm, invert.inc, signram.inc | written by hand: entries, scalars, points, inversion, SHA-512 driver, memory map |
| gen.py -> field.inc, wram.inc, sha.inc, shasched.inc, shak.inc, const.inc | unrolled code |
| tables.py -> mul.bin (128 KiB), comb.bin (1,248 KiB) | products of two bytes; i * 1024^w * B for i = 1..512, w = 0..25 as y+x, y-x, 2dxy |
| gentab.py -> step.bin (80 KiB), misc.bin (5 KiB) | 8 divsteps at once for the inversion, with a model in Python |
| sm83.c, t.py, arith.py, same.py, bulk.py | own small CPU core for the tests (`../tools/gb` gives the same bytes), the tests |

How it works
- The product of two bytes is read from a table (one ROM bank for each value of the low 3 bits of the first byte). The rows of 32 products run in WRAM bank 4, the second factor is written into the instructions.
- Scalar times base point: 26 signed digits of 10 bits, 25 mixed additions, no doubling, one inversion (safegcd, 74 x 8 divsteps, fixed number).
- Modulo L: Montgomery reduction, R = 2^256.
- The key (scalar, prefix, public key) is made once and stays in WRAM bank 3 until power-off.

Time
- Every run with the same message length takes the same instructions and the same number of cycles, whatever key and message (measured in same.py: 6 lengths, 40 runs each). No branch depends on a secret.
- Table ADDRESSES (ROM bank and place) do depend on secrets: products, multiples of the base point, SHA-512 tables, divsteps. The SM83 has no cache, so time doesn't show it. Somebody who probes the cartridge bus, the power line or the radio emission could learn the key. There is no protection against that, and none against injected faults.
- The length of the message is not secret and shows in the time.

Not done
- The seed and the key stay readable in WRAM; it is a public TEST KEY. No key storage, no random numbers, no PIN.
- Nothing here is proven; it is tested. Not run on real hardware.
