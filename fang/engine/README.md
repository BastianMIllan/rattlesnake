# Fang with the checker

> **Experimental.** This folder puts the proved [checker](../checker) into a running engine. The engine
> replays recorded blocks. It is not a validator. It is also not the engine of the
> [first race](../../research/block-race), on one core: that one is an older version, and it ran
> without the checker. The engine of the race over an [hour](../../research/one-hour), on several
> cores, is made from the one in this folder and ran with the checker.
>
> The engine in [`library/`](../library) is a newer one. There, functions with proofs also do the work
> before and behind a run, and a proved interpreter does what the machine code leaves over. Here all of
> this is Rust code.

The engine is a patch on published code. `build.sh` takes the crates of Agave 4.5.1 and solana-sbpf
0.27.0, puts the patches of the race and then [`engine.patch`](engine.patch) on them, and links the
checker into the program. The result is `fang-checked`, a program that replays blocks.

## When a program is loaded

1. **Compile.** Fang's compiler writes the machine code and its tables to the place where they will be
   used.
2. **Check.** The checker reads them there, next to the program. The routines that all programs share
   are checked before the first program.
3. **Use the code.** If the answer is 0, the code may run. Before its first run the pages are sealed:
   the code can be read and executed, the tables can be read, and neither can be written any more.
4. **Or do without it.** With any other answer the code never runs. Agave's own compiler makes the code
   of this program, and if it cannot, Agave's interpreter runs the program. If the shared routines are
   refused, this holds for every program.

Fang writes code for versions 0 and 3 of sBPF. Programs of other versions go to Agave's compiler at
once. Some runs ask for a second version of the code of their program. It is checked in the same way.

## Build it

You need Rattle next to this repository, built as step 1 of [Building](../../README.md#building) says,
and the programs that [`setup.sh`](../../research/block-race/setup.sh) of the race names. Then:

```sh
fang/engine/build.sh
```

This makes `research/block-race/bin/fang-checked`. On an AMD Ryzen 9 7950X3D with `JOBS=6`, and with
Rattle and the checker built before, it takes about two minutes, 6 GB of memory, and 1.1 GB on the disk
in `research/block-race/work-checked`. About 75 MB of crates come from crates.io, except those that
cargo has already. `OFFLINE=1` forbids downloads.

**This build checks no proof.** `bazel build //fang/checker:checker` checks the proofs of the same files.

## Replay blocks

[`blocks/`](../../research/block-race/blocks) says how to get real blocks, and
[the race](../../research/block-race#run-it-yourself) which processor and how much memory a replay
needs. SLOT is the folder with the blocks.

```sh
fang/engine/replay.py research/block-race/blocks/SLOT
```

This replays the blocks once, compares every result with the recorded one, and says what the checker
did. For the 192 blocks of the race:

```
right: 47120 transactions, 192 bank hashes, and the written accounts are those of agave
checked: 573 codes, 573 accepted, 0 refused; 6.5 s of processor time, the longest check 184 ms
made by Agave's compiler: the code of 7 programs; run by the interpreter: 0
```

For times there is `race.py` of the race. It compares Agave, the engine with the checker, and the same
engine without it:

```sh
research/block-race/setup.sh agave
research/block-race/race/race.py research/block-race/blocks/SLOT agave rattlesnake-with-checker rattlesnake-without-checker
```

On the 128 blocks of the race the transactions took 1.53 seconds with the checker and 1.50 seconds
without it, in the median of
[five rounds](../../research/block-race/results/after-the-race/with-checker.txt). Single rounds differ
by more than that. All programs are compiled and checked before this clock starts.

The numbers on this page come from the first published version of the checker, at commit `5407868`. The
version in this folder has accepted all 406 codes of the first 64 of these blocks, and all 281 of the 16
blocks that Fang was tuned on. All results were right.

## See it refuse a mistake

```sh
fang/engine/replay.py research/block-race/blocks/SLOT RS_MISTAKE=byte:1
```

Now one byte is changed in the machine code of every program, behind the compiler and in front of the
checker. Where the checker refuses the code, Agave's compiler takes over, and the blocks are still right:

```
right: 47120 transactions, 192 bank hashes, and the written accounts are those of agave
  3a3bec2f0b33767f usual: ACCEPTED; planted: byte 0xb0dcb0 0d -> 17 block 541831 code 0xb0dca4 ..
  3d724003127cb854 usual: ACCEPTED; planted: byte 0x2ca7d 00 -> ff block 23666 code 0x2ca71 ..
  5267184b66a2696b usual: ACCEPTED; planted: byte 0xd795 f8 -> f9 block 52323 code 0xd789 ..
  8e01787ed36fbfa8 usual: refused, reason 9 (code); planted: byte 0x54ec4 4e -> 51 block 75997 code 0x54e7c ..
  .. 569 more
checked: 573 codes, 3 accepted, 570 refused; 3.3 s of processor time, the longest check 211 ms
made by Agave's compiler: the code of 577 programs; run by the interpreter: 0
```

Three codes were accepted, because they are still right. In the first one the changed byte belongs to a
guess that the code checks afterwards. In the second one it belongs to a constant that nobody reads. In
the third one it makes a memory check a little stricter than it has to be. In the 16 other blocks all 281
codes with a changed byte were refused.

`byte:2`, `byte:3` and so on change other bytes. `call:1` changes where a call leads, `row:1` a number in
a table, and `hint:1` a number that only helps the checker to find its way.

## Switches

| | |
|---|---|
| `RS_CHECKED=2` | The checker decides. This is the default. With `0` nothing is checked: for measurements only, and the program says so |
| `RS_HUGETEXT=2` | Moves the machine code of `fang-checked` itself, the checker's included, to pages of 2 MB, and closes them for writing. With `1`, the setting of the race, they stay writable, so use `2` wherever the checker counts. `0` moves nothing and is safe too |
| `RS_MISTAKE=KIND:N` | Plants mistakes, as above |
| `RS_REFUSE=N` | Refuses every Nth code without a look at it, to test the way to Agave's compiler |
| `RS_SAME=1` | Compares at the end everything that was checked with what it was then, and looks for pages that can still be written |

`replay.py` sets the first two, and so does `race.py` for the engine with the checker. The others are
[those of the race](../../research/block-race/race/README.md#the-settings-in-contestantstxt), and a few
for tests, which the comments in the patch describe.

## What the patch changes

`build.sh` writes the complete sources to `research/block-race/work-checked/rattlesnake`. There `bank/` is
the replay program, `link/` is new, and all other files of this table are in `patch/sbpf-ceil/src`.

| File | |
|---|---|
| `jit/g2.rs`, `jit/g2/mem.rs` | The compiler, and the machine code for `memcpy`, `memmove`, `memset` and `memcmp`, in a form that the checker can follow |
| `jit/g2/common.rs` | New: the routines that all programs share |
| `jit/g2/checked.rs`, `link/` | New: the calls of the checker, the planted mistakes, and the layout of what the checker gets |
| `jit/agave.rs`, `jit/agave/x86.rs` | New: Agave's own compiler, two files of solana-sbpf with small changes, for code that was refused |
| `prof.rs`, `program.rs`, `memory_management.rs` | Memory for code and tables, sealed before the first run |
| `elf.rs`, `verifier.rs`, `ebpf.rs`, `aligned_memory.rs` | Programs are loaded faster |
| `jit.rs`, `vm.rs`, `bank/` | The connections between these parts, and the link to the checker |

## What is not proved

**In one point this engine does not do what the theorem of this release asks of the Rust code.** When a
function in Rust has written to the stack or the heap of a program, it has to say so in the tables
(`clean` in [`Theorem.antt`](../checker/specs/Theorem.antt)). Here it says so in Agave's memory mapping,
and behind the run Rust clears what the mapping or the tables name. The theorem of the first published
checker, at commit `5407868`, does not ask for this, and it is the one that fits to this engine. It does
not say what a run leaves behind in the stack and the heap.

The theorem is about the machine code of the programs. It takes the Rust code around it for granted:

- **The four handlers** that the machine code calls: one does a system call, one gets a region ready for
  the first write, and two hand over to Agave's interpreter.
- **The tables that Rust writes**: the memory regions of a program, before a run and behind a handler,
  and the list of the system calls.
- **Agave's interpreter**, wherever the machine code leaves a program to it.
- **The code that calls the checker**, obeys its answer and seals the pages.
- **The boundary between Rust and Rattle**: the two functions in [`src/lib.rt`](src/lib.rt), and a layout
  that is written down in both languages. The proof is about the source of the checker, and Rattle's
  compiler says during this build that no theorem covers the machine code that it makes here.

[What Rust has to do](../checker/README.md#what-rust-has-to-do) and
[What nobody proves](../checker/README.md#what-nobody-proves) have the exact lists. Signature checks, the
loading of accounts, system calls, and programs that run on Agave's compiler or interpreter have tests
and no proof.
