# The engine with all proved functions

> **Experimental.** This folder puts the [checker](../checker), the [interpreter](../steps) and the
> functions [before and behind a run](../entry) into one engine that replays recorded blocks. It is not
> a validator. The engines of both races are older: the [first](../../research/block-race) ran without a
> checker, the one of the [hour](../../research/one-hour) with the checker alone. After the races this
> engine has replayed the raced hour, too, in 80.8 seconds: [Times](#times).
>
> **Nothing in this folder has a proof.** The proofs are in the folders of the functions. What the Rust
> code here has to do for them stands on the page of [the whole run](../whole/README.md#the-twelve-promises).

**Also new since the race:** at the end of every block many vote accounts change. All threads together
now change, hash and store them, in pieces; before, one thread did it. And the engine has ten threads
instead of eight. This work has no proof. It is tested ([Tests](#tests)).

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
15:44:36   0 fang-library         0.38 s  right: 64 bank hashes, 18252 receipts
...
fang-library: programs with its own checked code 28, with the code of Agave's compiler 34, only in the interpreter 347; share of the instructions that programs executed 43.23 %, 25.94 %, 30.83 %
fang-library: the checker was asked about the machine code of a program 34 times, accepted it 34 times and refused it 0 times, in 359 ms on its threads
```

The settings are in [`contestants.txt`](contestants.txt). Three are not those of the engine that raced:
`--threads=10` instead of 8, two more processors for them in `RSX_STREAM_CPUS`, and `RSX_VOTES=315` instead
of 59, which gives the vote accounts to all threads. **Without the settings no code of Fang runs**, and the
program is Agave. They name the processors 0 to 15. The page of the
[replay program](../../research/one-hour/replay) says what they mean and which processors a run needs.

A program gets the machine code of Fang only when it has done some work. Until then, and while its code
is being made beside the replay, Agave's interpreter or Agave's compiler runs it. So short windows have a
smaller share of Fang's code than a whole hour: in that hour as a whole it was 98.9 %.

## Times

On 24 December 2026, after the race, the program that this folder builds replayed the
[raced hour](../../research/one-hour): 59 minutes and 15 seconds of mainnet, 16,367 blocks, 7,770,941
transactions. It ran in turns with the engine that had raced and with Agave 4.5.1, three rounds, on the
same 16 hardware threads of one PC. No program was compiled before the clock.

**This engine needed 80.8 seconds, the engine that raced 87.3, and Agave 4.5.1 with the best setting that
we have found 594.8.** So it was 7.36 times as fast as Agave: the median of 3 rounds, the smallest 7.24,
the largest 7.41. It was 1.08 times as fast as the engine that raced (1.06 to 1.08). Every bank hash and
every recorded result was right.

| | seconds until everything was cleaned | to the last bank hash | times as fast as Agave | half of the blocks | 99 of 100 | processor time | most memory in a run |
|---|---:|---:|---:|---:|---:|---:|---:|
| **This engine** | **80.8** | 79.5 | 7.36 (7.24 to 7.41) | 4.6 ms | 11.4 ms | 915 s | 13.8 GB |
| The engine that raced | 87.3 | 86.7 | 6.81 (6.78 to 6.82) | 5.0 ms | 11.0 ms | 821 s | 12.0 GB |
| Agave 4.5.1, [6 threads that spin](../../research/one-hour/README.md#agave-with-the-best-setting-that-we-have-found) up to 200 us before they sleep | 594.8 | 594.8 | 1 | 30.3 ms | 92.4 ms | 3,802 s | 11.5 GB |

Medians of the three rounds; in brackets the smallest and the largest ratio within a round. Our times are
rounded up, those of Agave are cut off.

The first clock stops when the housekeeping behind the replay is through. By the
[rules of the hour](../../research/one-hour/RULES.md) it is the one that counts if it is more than 1 %
later than the other, and for this engine it was 1.6 % later. By the clock that stops at the last bank
hash this engine was 7.48 times as fast as Agave (7.37 to 7.55).

Fang's machine code did 98.7 % of the work of the programs on the chain, in compute units, the code of
Agave's compiler about 1 %, and interpreters the rest. The checker was asked about 884 or 885 codes in a
run and accepted all.

The rounds, in seconds, by both clocks (0, 1 and 2 in the rows):

| round | Agave 4.5.1 | the engine that raced | this engine | Agave / this engine |
|---|---:|---:|---:|---:|
| 1 | 596.98; 596.98 | 87.44; 86.82 | 80.49; 79.03 | 7.41; 7.55 |
| 2 | 591.97; 591.97 | 87.22; 86.61 | 81.72; 80.30 | 7.24; 7.37 |
| 3 | 594.84; 594.83 | 87.27; 86.57 | 80.76; 79.43 | 7.36; 7.48 |

**An earlier series,** about an hour before, with another build of the same sources: 80.0 seconds, 88.0 for the
engine that raced, 594.4 for Agave, 7.44 times (7.23 to 7.49). To the last bank hash 78.9, 87.3 and
594.4 seconds, 7.54 times (7.35 to 7.60). We had decided before the first run of the new series that its
numbers stand in the table above, whatever they are. Older series over this hour have other times for the
same programs, the engine that raced 84.8 and 88.2 seconds: please compare only times of the same rounds.

**What the proved functions cost.** In three more rounds this engine ran in turns with the same engine
without them, where Rust code does their work. With them it needed 80.3 seconds, without them 79.9; to the
last bank hash 79.1 and 78.7. Within the rounds it took 0.97 to 1.01 times as long. So these rounds show no
difference, and they are too few to exclude one of 1 or 2 %. On one core, over 64 blocks, it needs 0.55 %
more instructions.

**What this does not show:**

- It is one PC, and Linux runs under Windows there (WSL2). It is one recorded hour, and we had raced over it
  before this engine was finished.
- Only the accounts of this hour are there. The blocks lay ready on the disk, and the engine starts on the
  next ones before their turn.
- The slowest hundredth of the blocks did not get faster. 99 of 100 blocks took at most 11.4 ms, and with
  the engine that raced 11.0 ms. This engine also needs more memory and more processor time.
- Emberdancer did not run in these rounds.
- It is not a validator, and nothing here says how fast one would be with it.

[`results/`](results) has every run, also those that do not count, and the rules. To repeat the three
rounds, build the other two programs with `research/one-hour/setup.sh agave fang`, and then:

```sh
CONTESTANTS=fang/library/contestants.txt research/one-hour/replay/race.py research/one-hour/windows/484398596 \
    agave-spin fang fang-library --rounds=3
```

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
| `vote_reward/shared.rs`, `vote_reward/known.rs`, `known_votes.rs`, `replay/src/stream.rs` | The vote accounts at the end of a block, in pieces for all threads |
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

[What was tested](../README.md#what-was-tested) on the page above has the tests of this engine as it was
before the vote accounts were changed by all threads. The library is the same since then, and so is the
Rust code around a run. After the change we ran these:

| What | Compared with | How much | Found |
|---|---|---|---|
| The hour after slot 484198446, by the program that this folder builds | The bank hash of every block and the recorded result of every transaction | 16,384 blocks, 4,630,946 transactions. The checker accepted all 810 codes | No difference |
| The same hour, by another build of the same sources | The same, and at the end a hash over all accounts in the store | 839,559 accounts. The checker accepted all 811 codes | No difference |
| The raced hour, every run of [Times](#times) | The bank hashes and the recorded results | 16,367 blocks, 7,770,941 transactions in each run | No difference |
| Chains of blocks that we made up, with votes, on one to ten threads. In many of them programs read vote accounts while other threads change them | Agave | 229 runs | No difference |
| Random programs | Agave's interpreter | 3.6 million runs, and 7.3 million with ten threads in one process | No difference |

We also planted eleven mistakes in the new work and around it. Eight were noticed in every test or in
most of them. One, a run that is broken off and kept all the same, changed no result in ten tests: its
inputs have changed, so a later look throws it away. Two put other bytes into an old version of a vote
account that a program may still read. The one that leaves them there was noticed in ten of ten tests, the
one that puts the old bytes back after 300 microseconds only in one of nine, and in none of five of
another kind. For that point the code is the argument, and not the test: a piece writes only into new
memory.
