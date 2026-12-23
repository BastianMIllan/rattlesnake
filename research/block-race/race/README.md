# How a race runs

The files are older than the name Fang: `rattlesnake` is Fang, and `rattlesnake-engine` is its compiler alone.

| file | what it is |
|---|---|
| `race.py` | runs the contestants in turn and writes one line per run |
| `table.py` | makes the table from these lines; several series can go into one table |
| `facts.py` | the other numbers of our texts, from the same lines: time by part, round by round, other ways to count |
| `names.py` | the short labels in our result lines and what they mean |
| `contestants.txt` | the contestants with their settings, as they were frozen before the race, and at the end the controls |
| `learned/` | the two small files that rattlesnake may use, how they are made, and the script that makes them |

## One run

One run is one process. It reads the blocks, builds the state before the first block, compiles every program that the blocks use, and gets
memory ready (24 MB per block, the same for all). All of this is outside the clock and may use six cores. Then one thread replays block after
block on one core.

The clock of a block starts before the first transaction is parsed and its signatures are checked, and stops when the last transaction is
committed. Then the program compares every receipt with the recorded one, lets Agave compute the bank hash and compares it with the chain. This part
between two blocks is outside the clock and takes 15.9 ms with `agave` and with `rattlesnake`, so no work was moved there (51 ms with `lean-svm-jit`,
because of `RS_WARM`, see below).

- **tx**: parsing, signature checks, loading of accounts, execution, commit.
- **nosig**: tx without the signature checks.
- **vm**: only the time inside programs, from the entry of the outermost program to its end. System calls and calls between programs are inside.

Times come from the time stamp counter and from `CLOCK_MONOTONIC_RAW`, because the normal Linux clock of our machine ran 6 to 10 % fast (field `rate` in every line).

**Work beside the clock.** Agave hashes changed accounts on threads of its own while the transactions run. In a validator it does the same.
This work is written down in every line (`others`) and is not in the times: 1,045 ms for `agave` and 333 ms for `rattlesnake` on the 128 blocks.
We did not change it. It grows with the time that a replay takes, so a faster replay has less of it. With this work added to the clock on both
sides, rattlesnake is 4.15 times as fast as Agave instead of 4.38 (`facts.py`, part 3).

## Does the judge notice mistakes?

The first run of every contestant compares everything. For each transaction it also changes the recorded values one at a time and makes sure that the comparison notices each change: 683,166 changes for the raced window.

`race.py WINDOW CONTESTANT --plant MISTAKE` plants a real mistake and does this first run, which then has to fail. We tried six of them with rattlesnake on the 64 open blocks.

| mistake | |
|---|---|
| the recorded fee of one transaction is another one (`receipt:484198450:5`) | noticed |
| one bit of a signature is wrong in the transaction that the engine gets (`sig:484198460:7`) | noticed, the transaction is refused |
| one bit of a signature is wrong in the block (`entry:484198455:3`) | noticed |
| an account has one lamport less before the first block (`lamport:BAMgx3XPWrXkNUuQiVWUZU6eB2HQZdwz9HNnT4tpo8LG`) | noticed |
| a token account has another amount before the first block (`data:2ufYpuSwj3tHWCyVLx5f1ENAbkS6Qrnsxf8BowTPshAP:64`) | noticed |
| one bit in an address table is wrong (`data:gn8vSokdYZBuDaHcrimCCKTyBUTwpP44UQKxtqEvWz3:376`) | **not noticed** |

402 transactions take an account from the changed place of this table. They got a wrong account, but no result changed, neither with rattlesnake nor with Agave, so the programs do not seem to look at it. The judge
compares results, balances and bank hashes. It does not compare the accounts that a transaction takes from a table, and it cannot notice a mistake that changes no result.

An older, slower loop of the replay program does compare them, and it stops at this mistake. After the race we ran it on all 192 blocks, with Agave and with rattlesnake, both built from this folder. Every account of
all 47,120 transactions was the recorded one: `race/race.py WINDOW agave-old-loop rattlesnake-old-loop --check` ([lines](../results/after-the-race/old-loop.jsonl)).

## Order

In a round every contestant runs once. The order moves on by one contestant every two rounds and is reversed in every second round, so nobody
always runs first or always behind the same neighbour. The ratio is taken inside a round: Agave's time in this round divided by the
contestant's time in this round.

## How our own runs differed from race.py

To save time, two runs were prepared side by side, and a gate let only one of them run its clock. A run that takes long to prepare can therefore be overtaken by the next one: trjitt, which compiles longest, ran last
in five of the ten rounds (order of the lines in `../results/main.jsonl`). While a clock ran, the other processes of our project
(199 to 320 of them) were stopped, and nothing else of the project was built or timed. Windows and programs outside the project went on. Averaged over a whole
run, 0.3 to 12.5 processors of 32 worked for somebody else (`foreign` in every line; this includes the run that was being prepared).

`race.py` runs one process at a time and needs no gate. It stops nobody: close what you can. The scripts we used are in `../original/`.

## Statistics

- **rounds**: the median of the ratios of the rounds, with a 95 % bootstrap interval over the rounds. It says how well this machine repeats
  the result. It says nothing about other blocks or other machines. The headline is this number. The interval comes from 10,000 random draws with a fixed seed, as frozen.
  With ten rounds its ends can take only a few values. Counted over all possible draws, some lower ends move to the next value: 3.86 instead of 3.90 for the headline, 3.30 instead of 3.38 against
  `agave-next`, 1.33 instead of 1.34 for `trjitt`.
- **slots**: the ratio of the sums over all blocks, where a block counts with its median over the rounds. The 95 % interval comes from drawing
  groups of four consecutive blocks (one leader's turn) again and again. It says how much the result depends on which blocks were taken.
- The ratio is not the quotient of the two medians in milliseconds, so the two can differ a little.
- `table.py` rounds once. The frozen one (`../original/table.py`) rounded to three digits and then to two, so in `../results/final.txt` a last digit can be off by one: the 1.3946 of trjitt is 1.40 there.
- No run was dropped. A run that is not right is counted in the column "right", and its contestant gets no figures. If a check fails, `race.py` ends with an error and times nothing.

## The settings in `contestants.txt`

All contestants: `RS_TIGHT=1` replays the transactions of a block one after the other in block order. `RS_CHUNK=16` checks the signatures of 16
transactions and then runs these 16, so that a transaction is still in the caches when it runs. Every transaction is a batch of its own, for all contestants.

| contestant | setting | meaning |
|---|---|---|
| `lean-svm-jit` | `SBPF_JIT_BACKEND=lean-lazy` | functions are compiled when they are called for the first time |
| | `RS_WARM=1` | right before the clock of a block, all its transactions are executed once without effect, so that their code is compiled and in the caches. One large program does not fit into its space and is compiled [again inside the clock](../engines/README.md#the-other-projects). Only this contestant gets it |
| | `LEAN_FILL=64/0/1/1/1` | how our adapter fills the engine's table of memory regions; chosen on open blocks |
| `trjitt` | `TRJITT_OPT_PRESET=full`, `TRJITT_ABI=host` | its strongest preset; `host` was a little faster here than `elf` |
| `agave-parrot`, `agave-parrot-jit` | `PAR_ENGINE`, `PAR_NOOP`, `PAR_BLIND` | after the race: [`../engines/README.md`](../engines/README.md#the-branch-parrotperf) |

rattlesnake's settings are sums of bits. Without them its program runs Agave's own code. Each bit is described at the top of the file named here
(paths inside `engines/rattlesnake/files` or, for changed crates, in the patches).

| setting | meaning | file |
|---|---|---|
| `RS_OPT=2200255` | the compiler: no constant blinding and no random no-ops (1, 2), direct access to the stack (4), compute units charged per block (512) with the exact stopping point when they run out (2097152), only written parts of stack and heap are cleared (128), compiled code on 2 MB pages (32768); the rest are shortcuts of the first code generator (8, 16, 32, 4096, 65536) | `prof.rs` |
| `RS_SHAPE=58755` | which code generator: the second one (32768) for programs of sBPF v0 and v3, its code on pages that are writable or executable and never both (16384), real calls and returns (8192), and smaller parts of it | `prof.rs` |
| `RS_G2=115` | the second code generator: checks are merged inside a block (1) and kept along a path (2), short instruction forms (16), short jumps (32), `memcpy`, `memmove`, `memcmp` and `memset` without leaving the guest code (64) | `jit/g2.rs` |
| `RS_KF=25` | before a program starts, its usual code for this kind of instruction is fetched into the L2 cache: when it is entered (1), before a call between programs (8), and when a transaction is loaded (16) | `prof.rs` |
| `RS_GUESS=1` | a program that is not in the learned files gets the order of its code from a guess that uses its text alone | `prof.rs` |
| `RS_KIND`, `RS_SPLIT` | the two learned files | `learned/` |
| `RS_SETUP=236` | no buffer for call frames of the interpreter (4), memory maps are used again (8), time stamp counter instead of a clock call (32), parameters of a program written in one pass (64), no throw-away memory for the loader (128) | `setup.rs` |
| `RS_SYS=95` | system calls: program addresses with SHA instructions (1), remembered curve checks (2), a Jacobi symbol instead of a square root (4), memory operations (8), calls between programs (16), other small ones (64) | `rsfast.rs` |
| `RSX_SYSC=30` | lookups survive the change of a memory region (2), first write to an account without the interpreter (4), remembered program addresses (8), secp256k1 recovery with the crate `k256` (16) | `sysc.rs` |
| `RSX_CROSS=5679` | a short way into and out of a program (8) and for the usual call between programs (32), the caller's memory region stays when nothing changed (4), log lines around a call in one buffer (1), the place of the instructions sysvar is remembered (2), only the written part of the heap is cleared (512, 4096), one array for the maps of duplicate accounts (1024) | `cross.rs` |
| `RSX_FLAT=63` | one table per block with all its accounts (1), used to fill a transaction (2) and for the commit (4), handed on to the next block (8); quicker tests for duplicate keys (16) and for transactions seen before (32) | `rsflat` |
| `RSX_SIG8=1` | eight Ed25519 signatures at a time with AVX-512 IFMA, each with its own verdict | `sig8` |
| `RSX_PRE=3` | account data (1) and the tables of a program (2) are fetched into the cache before it starts | `flat.rs` |
| `RS_HUGETEXT=1` | the replay program's own machine code moves to 2 MB pages before the clock | `hugetext.rs` |

`rattlesnake-engine` has only the compiler: the changes around it are off, and Agave's own code does that work. Two things outside the programs stay
different: no buffer for call frames of the interpreter (`RS_SETUP=4`), and behind a program only the used part of stack and heap is cleared (128 in
`RS_OPT`). Outside programs and signature checks this contestant needs 988 ms, Agave 1,193 ms and the other engines 1,080 to 1,135 ms. With Agave's
time for that part its result would be 1.60x instead of 1.69x (`facts.py`, part 3). `rattlesnake-engine-plain` is the same compiler without these two
changes. `host-only` is the opposite: Agave's engine with our changes around it.

**What only rattlesnake got.** `RS_HUGETEXT=1` is set for `rattlesnake` and `rattlesnake-nofiles` only. The replay program of the others has the same switch,
and it was off. In a short series after the race (4 rounds, same blocks, `results/after-the-race/pages.txt`) Agave with it was
1.05 times as fast as without [0.93, 1.10], and rattlesnake without it was still 4.12 times as fast as Agave without it [3.37, 4.34].
The compiled sBPF programs of `rattlesnake` and `rattlesnake-engine` lie on 2 MB pages too (32768 in `RS_OPT`). `trjitt` asks Linux for the same and got it for 740 of its 1,143 MB (the last two numbers of `cs` in the line
`f-TRJ` of `results/checks.jsonl`). The compilers of solana-sbpf and lean-svm-jit do not ask. We did not measure what this brings.

**What would not run in a validator.** `RSX_FLAT` has a short way for a transaction that is loaded, executed and committed alone (`flat_batch`). It is taken only
if nobody asks for a callback between execution and commit. Agave's validator does (`execute_batch` in `transaction_execution.rs`), the replay program here does not,
for any contestant. On 16 older blocks an earlier version of rattlesnake was 3.84 times as fast as Agave without this way and without logs [3.66, 4.03], and 4.40 times
with both [4.18, 4.63]; these lines are not in this folder. On the raced blocks we switched off the whole table (`RSX_FLAT=0`), and rattlesnake was 3.46 [3.34, 3.55]
times as fast as Agave (`results/after-the-race/account-table.txt`).

**What rattlesnake leaves out.** Agave's compiler hides constants of a program and mixes random no-ops into the code, as a protection against attacks
that use the compiler. rattlesnake does neither. A program that is neither sBPF v0 nor v3 goes through the first code generator, whose code lies in one
area that is writable and executable at the same time. That is fine for a measurement and not for a validator.
