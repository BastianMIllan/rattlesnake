# The engine with all proved functions

> **Experimental.** This folder puts the [checker](../checker), the [interpreter](../steps) and the
> functions [before and behind a run](../entry) into one engine that replays recorded blocks. It is not
> a validator. The engines of both races are older: the [first](../../research/block-race) ran without a
> checker, the one of the [hour](../../research/one-hour) with the checker alone.
>
> **Nothing in this folder has a proof.** The proofs are in the folders of the functions. What the Rust
> code here has to do for them stands on the page of [the whole run](../whole/README.md#the-twelve-promises).

## The library

[`src/lib.rt`](src/lib.rt) gives nineteen functions of four crates their names in C. It hands the
arguments on and does nothing else.

| Name in C | The proved function | When the engine calls it |
|---|---|---|
| `check_shared`, `check_program` | `accepts_shared`, `accepts_program` in [`checker/`](../checker) | Machine code was written, and has not run yet |
| `block_start` | `start` in [`tables/`](../tables) | A new state block, once |
| `block_prepare` | `prepare` in [`entry/`](../entry) | In front of each run, last |
| `block_written` | `written` in [`entry/`](../entry) | Agave's code or the interpreter has written to the stack or the heap |
| `block_moved`, `block_refill` | `moved`, `fill` in [`tables/`](../tables) | A system call has changed one region, or several |
| `block_grow` | `heap_grow` in [`tables/`](../tables) | A store has found no row: is it in the heap? |
| `block_closed`, `block_opened` | `first_find`, `first_done` in [`tables/`](../tables) | A store has found no row: does it go to a shared account? |
| `take_over`, `run_on`, `open_calls`, `hand_back` | The functions of the same names in [`steps/`](../steps) | The machine code meets something that it does not do itself |
| `rows_ascend`, `areas_ascend` | The same | They look whether a list may be searched by halves |
| `block_outcome` | `outcome` in [`entry/`](../entry) | Behind each run |
| `block_clear` | `clear` in [`entry/`](../entry) | Behind each run on the usual way into a program |
| `block_finish` | `outcome` and `clear` | This engine does not call it |

[`steps/LINK.md`](../steps/LINK.md) and [`entry/LINK.md`](../entry/LINK.md) have the structures that both
sides read, and the rules for whoever calls these functions.

## Build it

You need Rattle next to this repository, built as step 1 of [Building](../../README.md#building) says,
and the programs that [`setup.sh`](../../research/block-race/setup.sh) of the first race names. Then:

```sh
fang/library/build.sh
```

This makes `research/one-hour/bin/fang-library`. The script takes the crates of Agave 4.5.1 and
solana-sbpf 0.27.0 as they are published, and puts four patches on them: that of the first race, that of
[`engine/`](../engine), that of the [hour](../../research/one-hour/engine), and
[`engine.patch`](engine.patch) of this folder. Rust compiles the engine, and Bazel puts the code of the
library into the finished program. `JOBS=N` sets the number of compiler jobs, `OFFLINE=1` forbids
downloads. The other programs of the races and their folders stay as they are.

On an AMD Ryzen 9 7950X3D with `JOBS=4`, and with Rattle and the crates of `fang/` built before, it took
just under four minutes. The sources and what the compiler makes of them take 1.5 GB in
`research/one-hour/work`.

**This build checks no proof.** `bazel build //fang/entry:entry //fang/steps:steps` checks those of the
functions, and `bazel build //fang/whole:whole` all of them.

## Replay blocks

The replay program is that of the hour, with the same rules: every bank hash has to be the one of the
chain, and every transaction has to have its recorded result, or the run does not count.
[`data/`](../../research/one-hour/data) has the blocks: `download.sh` loads those of the race, and its
page says how to make others.

```sh
research/one-hour/data/download.sh             # the raced hour, 2.4 GB; 5.9 GB when it is unpacked
CONTESTANTS=fang/library/contestants.txt research/one-hour/replay/race.py research/one-hour/windows/484398596 \
    fang-library --rounds=1 --slots=64 --out=research/one-hour/results/library.jsonl
```

This replays the first 64 slots once. Without `--slots=64` it is the whole hour. The output says whether
the run was right, and what the engine did with the programs. For the first 64 slots of another hour,
the one after slot 484198446, these lines were:

```
02:49:04   0 fang-library         0.75 s  right: 64 bank hashes, 18252 receipts
...
fang-library: programs with its own checked code 16, with the code of Agave's compiler 31, only in the interpreter 361; share of the instructions that programs executed 34.83 %, 30.44 %, 34.72 %
fang-library: the checker was asked about the machine code of a program 26 times, accepted it 26 times and refused it 0 times, in 324 ms on its threads
```

The settings are those of the engine that raced, and [`contestants.txt`](contestants.txt) has them.
**Without them no code of Fang runs**, and the program is Agave. They name the processors 0 to 15. The
page of the [replay program](../../research/one-hour/replay) says what they mean and which processors a
run needs.

A program gets the machine code of Fang only when it has done some work. Until then, and while its code
is being made beside the replay, Agave's interpreter or Agave's compiler runs it. So short windows have a
smaller share of Fang's code than a whole hour: in that hour as a whole it was 99.1 %.

## Settings for tests

These are for tests and measurements. With the first four, the theorem about whole runs does not speak of
every run:

| | |
|---|---|
| `RS_CHECKED=0` | Nothing is checked. The program says so at its end. `2` is the setting of the race: the checker decides |
| `RS_WHOLE=N` | Every Nth run is interpreted from its first instruction to its end |
| `RS_HOLES=N` | The machine code does not know a quarter of the regions, so it leaves at every access to them. `N` picks them |
| `RS_INTERPRETER=1` | A second interpreter, in ordinary Rust and without a proof, takes the place of the proved one |
| `RS_MISTAKE=KIND:N` | Plants mistakes. `byte`, `call`, `row` and `hint` change what the checker reads, and it has to notice them. With `stop` the machine code leaves instead of a quarter of its calls and returns |
| `RS_REFUSE=N` | Refuses every Nth program without a look at it, to test the way to Agave's compiler |
| `RS_SAME=1` | Compares at the end all code that was checked with what it was then |

The page of [`engine/`](../engine/README.md#see-it-refuse-a-mistake) shows what the checker does with
planted mistakes.

## What the patch changes

`build.sh` writes the complete sources to `research/one-hour/work/fang-library`.
[`changes.txt`](changes.txt) lists every file that `engine.patch` changes, with the number of lines.

| Part | |
|---|---|
| `jit/g2.rs`, `jit/g2/block.rs`, `link/` | The state block is filled and read by the library. `block.rs` begins with the twelve promises and says for each of them where it is kept |
| `jit/g2/interpret.rs` | What the interpreter leaves to Rust: system calls, and stores that need a place of their own |
| `jit/g2/plain.rs` | A second interpreter in ordinary Rust, as a second opinion for tests |
| `solana-program-runtime`, `solana-transaction-context` | The proved clearing; which bytes and which regions a system call has changed |
| Everything else | Changes to the engine of the hour that have nothing to do with the proofs: how votes, certificates and rewards are looked at in advance, and locks that threads waited for. Uploads of programs that copy less (`RSX_UPLOAD`) and housekeeping on several threads (`RSX_HOUSE`) are off with these settings. The [known faults](../../research/one-hour/engine/README.md#known-faults) of the raced engine are repaired |

Around a run stand 430 lines of Rust, without comments and blank lines: the function `run`, the calls of
the library, the four functions that the machine code calls, and `interpret.rs`. In the engine of the
hour there were 327, and 565 lines of Agave's interpreter behind the machine code.

## Known faults

- **Programs of the first loader** end up in Agave's interpreter with these settings, and not in the code
  of its compiler. That costs time and changes no result.
- **A thread that ends leaves memory behind:** 1.6 MB, and 135 MB of addresses. The replay starts its
  threads once, so it does not grow.
- **A block with two faults** may be refused under the name of the other one. Agave names the first.

## Tests

[What was tested](../README.md#what-was-tested) on the page above has the tests of this engine, and what
they found. They ran on the same sources but for comments and output for tests. The sources here were
built again from this folder, without network. The program replayed 208 blocks of mainnet, 51,830
transactions, with every bank hash and every recorded result, and the checker accepted all 110 codes that
it was asked about.
