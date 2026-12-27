# DOOM as a Solana program

**[Play it in your browser](https://rattlesnake.codes/doom)**

This is the real code of DOOM, 48,150 lines of C, compiled with Solana's own compiler to one program file: [`doom.so`](doom.so), 705,384 bytes. Solana's loader and verifier accept it. Our VM runs it in the browser, 35 pictures a second.

## How a game fits into a Solana program

A Solana program has no screen, no keyboard, no files and no memory that stays. Accounts are the only thing that stays, so the whole game lives in one.

| | |
|---|---|
| The program | 705,384 bytes, 76,564 instructions, no system calls |
| The account with the game: monsters, doors, health, every pixel | 10,022,912 bytes, Solana allows 10,485,760 |
| The levels, from the free Freedoom project | 28,795,076 bytes in three more accounts, read-only |
| One picture | one call of the program: it reads the keys, moves the world 1/35 of a second, paints 320 x 200 pixels and ends |
| Instructions for a picture | 1,670,134 on average over the first 3,000 pictures of title and demo, 99 % of them below 2,687,811 |
| Start of the game | 11,306,684 instructions |

The program gets two things from outside, the number of the tic and the keys. So the same keys always give the same game, down to the last byte.

## Compared with Solana's engine

A random player played 10,000 pictures on our VM and on both engines of Solana, the interpreter and the JIT compiler (solana-sbpf 0.32.0). After every picture we compared how the call ended, the number of instructions, and 10,295,400 bytes of memory.

| 10,000 pictures | Instructions |
|---|---|
| Our VM | 11,894,255,406 |
| Solana's JIT compiler | 11,894,255,406 |
| Solana's interpreter | 11,894,255,406 |

There was no difference. [`results/compare.txt`](results/compare.txt) is the output. Our video was made with a build from an hour earlier. It needed 11,958,705,360 instructions for the same keys, and there was no difference either.

On a computer with eight or more threads the page does the same while you play: Solana's interpreter runs next to our VM, and the green number counts the pictures where both agree.

We also compared the game with the unchanged engine on a PC (doomgeneric). Over 15,798 tics of title and demo and 2,056 tics of the first level, every picture was the same.

## What is proved, and what is not

- **Proved in Rattle:** the source of our VM, [`vm/src/lib.rt`](../../vm/src/lib.rt). For every program and every memory its result is the one that our [specification](../../vm/specs) of Solana's sBPF gives. So the proof was there before we thought of DOOM, and it covers every instruction of it.
- **Tested, not proved:** the way from this source through Rust to the browser.
- **Not proved:** DOOM itself. It has its old bugs, and our VM runs them the way they were written. The page and Solana's compiler aren't proved either.
- **It doesn't run on the Solana network.** A transaction there may use 1,400,000 compute units, and most pictures need more. That is what we work on next.

## Check it yourself

You need Linux on x86-64, Rust, and Solana's platform tools v1.57. The level file is `freedoom1.wad` from [Freedoom 0.13.0](https://github.com/freedoom/freedoom/releases/tag/v0.13.0), SHA-256 `7323bcc168c5a45ff10749b339960e98314740a734c30d4b9f3337001f9e703d`.

```
cd research/doom

# from the C sources to carts/doom, in about a second
port/build.sh

# our VM as Rust, made from the proved source
mkdir -p ../solana-in-solana/vm/src
python3 ../solana-in-solana/strip.py ../../vm/src/lib.rt ../solana-in-solana/vm/src/lib.rs

# doom.so again, and what Solana's loader and verifier say about it
(cd check && cargo build --release)
check/target/release/check so carts/doom
cmp carts/doom/game.so doom.so

# the comparison, about a minute
check/target/release/check run carts/doom 10000 check/keys/doom-10000.keys freedoom1.wad

# the page, on http://127.0.0.1:8793
(cd page && cargo build --release --target wasm32-unknown-unknown)
(cd check/web && cargo build --release --target wasm32-unknown-unknown)
node web/pack.mjs doom freedoom1.wad
cp check/web/target/wasm32-unknown-unknown/release/web.wasm web/public/check.wasm
node web/server.mjs
```

`doom.so` has the SHA-256 `4da8229c844c87b5f74d871d8d6a3cb5824c43b6ec26680c13624d28f5445790`.

## What is where

| | |
|---|---|
| [`port/`](port) | DOOM for Solana. [`CHANGES.md`](port/CHANGES.md) lists every change to the original code, [`platform.c`](port/platform.c) is everything between the game and the VM |
| [`host/`](host), [`page/`](page), [`play/`](play) | our VM with the game's accounts, for a PC and for the browser |
| [`check/`](check) | the comparison with Solana's engine |
| [`web/`](web) | the page |

## Licenses

DOOM's code is by id Software, and we use the [doomgeneric](https://github.com/ozkl/doomgeneric) version. Everything in `port/`, and `doom.so`, is under the [GPL-2.0](LICENSE). The files in `host/`, `page/`, `play/`, `check/` and `web/` are ours and under the Apache License 2.0 like the rest of this repository, and `check/web/sbpf` is solana-sbpf by Anza with our changes, under the Apache License 2.0. The levels, monsters and sounds on the page are from [Freedoom](https://freedoom.github.io), which has a free BSD license.

We are an independent project and not affiliated with id Software, Solana or Anthropic. DOOM is a trademark of its owner.
