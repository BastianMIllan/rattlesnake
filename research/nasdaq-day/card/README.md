# Signatures on a graphics card

This crate checks the signatures of a block on a graphics card of Nvidia. It follows the rule of Agave 4.5.1 (`Signature::verify` in solana-signature 3.6.0), which is the rule of `verify_strict` in ed25519-dalek. Agave's source says that a later version will use another rule (SIMD-0376), and then this has to change too. Fang calls it when it's built with the feature `card` and started with `RSX_CARD=1`.

- **Nothing is linked.** The crate looks for the driver's library when it runs. Without a card or a driver it gives an error, and Fang checks on the processor.
- **The program for the card is plain C** ([`kernel/kernel.c`](kernel/kernel.c)). Clang turns it into `kernel/kernel.ptx`, and the driver makes that into code for the card that's there. No tool of Nvidia is needed. The finished file lies here too, so you only need clang if you change something.
- **Every start begins with a test.** The card has to answer 148 known signatures, 44 right ones and 104 wrong ones. If one answer differs, the card isn't used.
- **A refusal is checked again on the processor**, and only the processor can refuse a block. A signature that the card calls right isn't checked again.
- **If the card fails, the processor takes over** and checks everything that has no answer yet. That's when the driver reports an error, when a batch has no answer after two seconds, or when a call of the driver doesn't come back for three.

It has no proof. These are its tests:

```
cd research/nasdaq-day/card
cargo test --release                              # how the crate is used, with the known signatures
kernel/make.sh                                    # makes kernel.ptx again, and probe.ptx for `parts` and `walk`. Needs clang 18
cd check
cargo build --release
target/release/check parts                        # the arithmetic, each piece alone, compared with big numbers on the processor
target/release/check walk                         # the points of the curve, for keys and numbers that no real signature has
target/release/check edges                        # signatures at the edges of the rule
target/release/check blocks FOLDER 0 60           # every signature of the blocks 0 to 59
target/release/check broken FOLDER 0 60 3         # the same with one bit changed in each, three rounds
target/release/check speed FOLDER 60 1 4          # how long 1 and 4 blocks take, and how many signatures a second go through
```

`FOLDER` has the blocks: `/dev/shm/nasdaq-day/small` after `./day.sh small make agave fill`, or an hour from [`one-hour/data`](../../one-hour/data). `check` compares with the check of Fang on the processor, which needs AVX-512, and `edges` also with ed25519-dalek itself. The last line has to say `0 wrong`.

## A card that breaks

[`check/faulty.c`](check/faulty.c) stands between the engine and the driver and lets something go wrong: no driver, no memory left, an answer that never comes, a program that stops halfway, a card that says "right" to everything. Its opening lines list all of them. The replay has to come to the right result every time, only later:

```
cd research/nasdaq-day
cc -O2 -shared -fPIC -o bin/faulty.so card/check/faulty.c -ldl
CARD=silent:2 LD_PRELOAD=$PWD/bin/faulty.so ROUNDS=1 ./day.sh small fang report     # from the second batch on it never answers
CARD=part:2 LD_PRELOAD=$PWD/bin/faulty.so ROUNDS=1 ./day.sh small fang report       # from the second batch on its program stops halfway
```

`report` then says that the processor did a part of the signatures.
