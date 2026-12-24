# The block race: Fang, Agave and three other engines

> **Experimental. The engine that raced here has no proof.** The [proof of Fang](../../fang) is newer: a checker, itself proved, reads the machine code of each program before it runs, and proved functions do the work around a run. It needs a newer engine than the one in this folder. [`fang/engine`](../../fang/engine) has the checker, [`fang/library`](../../fang/library) has all proved parts. On the raced blocks the first of the two was as fast with the checker as without it ([table](results/after-the-race/with-checker.txt)). Fang is a prototype in Rust, made of changes to
> Agave and solana-sbpf.
> Do not run it in a validator.

Fang is the new engine of rattlesnake: a compiler from sBPF to x86-64 machine code, and new code for the work around the programs. On 22 December 2026 we replayed 128 consecutive Solana
mainnet blocks with it and with four other engines, one after the other on one processor core, inside the same program made of Agave 4.5.1. Rules, code and settings were frozen before we
replayed these blocks for the first time. This folder has all of it: the rules, the code, the raw results, and what you need to repeat the race.
The results page is [rattlesnake.codes/race](https://rattlesnake.codes/race).

The files are older than the name. In them `rattlesnake` is Fang, and `rattlesnake-engine` is its compiler alone.

## Result

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../.github/block-race-dark.svg">
  <img src="../../.github/block-race-light.svg" width="860" alt="Seconds for the transactions of 128 mainnet blocks on one core. Agave 4.5.1: 6.66. solana-sbpf 0.32.0: 5.59. lean-svm-jit (lazy mode, our adapter): 5.37. trjitt: 4.77. Fang, compiler only: 3.91. Fang: 1.51. All programs were compiled before the clock, with the same small memory allocator for all. With Agave's allocator and signature checks in both and without our account table Fang was 2.2 times as fast as Agave. Fang raced without a proof.">
</picture>

128 blocks (slots 484198511 to 484198638), 28,868 transactions, 1.36 billion compute units. AMD Ryzen 9 7950X3D under WSL2, one core, all programs compiled before the
clock starts (lean-svm-jit compiles [also inside it](engines/README.md#the-other-projects)), the same small memory allocator for everybody (not the one that Agave ships with, [see below](#the-same-comparison-under-other-conditions)). Medians of 10 rounds. In brackets the
95 % interval over the rounds: how well this machine repeats the result on these blocks.

| engine | transactions | times as fast as Agave | without signature checks | inside programs |
|---|---:|---:|---:|---:|
| Agave 4.5.1 (solana-sbpf 0.27.0) | 6,655 ms | 1 | 5,682 ms | 4,470 ms |
| Agave with solana-sbpf 0.32.0 | 5,586 ms | 1.20 [1.14, 1.23] | 4,612 ms, 1.25x | 3,469 ms, 1.30x |
| lean-svm-jit (lazy mode, our adapter) | 5,369 ms | 1.24 [1.21, 1.29] | 4,407 ms, 1.29x | 3,321 ms, 1.34x |
| trjitt | 4,768 ms | 1.39 [1.34, 1.46] | 3,826 ms, 1.49x | 2,729 ms, 1.65x |
| Fang, compiler only | 3,912 ms | 1.69 [1.61, 1.73] | 2,958 ms, 1.90x | 1,962 ms, 2.26x |
| Fang, compiler only, without learned files | 4,099 ms | 1.61 [1.56, 1.66] | 3,127 ms, 1.82x | 2,105 ms, 2.13x |
| **Fang** | **1,512 ms** | **4.38 [3.90, 4.54]** | 1,287 ms, 4.42x | 868 ms, 5.20x |
| Fang, without learned files | 1,613 ms | 4.12 [3.89, 4.34] | 1,384 ms, 4.10x | 974 ms, 4.61x |

Against Agave with the newer solana-sbpf 0.32.0 Fang is 3.75 times as fast [3.38, 3.84], and its compiler alone 1.42 times [1.36, 1.48] ([table](results/main-against-agave-next.txt)).

**Emberdancer** is a replay engine in C, built on Firedancer by the author of trjitt. It cannot run inside this program, so after the race it replayed the same blocks in its own harness, in turns with
Fang and Agave (5 rounds):

| separate series | transactions | times as fast as Agave | without signature checks | inside programs |
|---|---:|---:|---:|---:|
| Agave 4.5.1 | 6,975 ms | 1 | 5,995 ms | 4,732 ms |
| Emberdancer, in its own harness | 2,147 ms | 3.24 [3.05, 3.36] | 1,728 ms | 1,200 ms |
| Fang | 1,664 ms | 4.12 [3.77, 4.75] | 1,425 ms | 965 ms |

Fang was 1.29 times as fast as Emberdancer [1.21, 1.42]. Emberdancer was faster than Fang's compiler alone. Its fastest mode is missing here, because it needs functions that the trjitt version in this
race (`07b430f`) does not have. They have been public since 22 December 2026. [`emberdancer/`](emberdancer/README.md) has the test, the one change we made to its table of checked programs, and the limits.
Everything here ran on one processor core and without a GPU. Emberdancer can hand signature checks and hashing to a GPU.

**parrot** is the second compiler of Anza's solana-sbpf. It copies finished pieces of machine code and patches them. After the race we ran it from Anza's experimental branch
[`parrot/perf`](https://github.com/anza-xyz/sbpf/tree/parrot/perf) (commit `927ed7e`), inside the same program and on the same 128 blocks. With parrot for every program and without random no-ops the branch was
0.96 times as fast as Agave [0.91, 1.03] (10 rounds in two separate series, [table](results/after-the-race/parrot-both-series.txt)). Its own normal JIT, without no-ops and without the hiding of constants, was 1.02 times
as fast as Agave [0.98, 1.13] (5 rounds, [table](results/after-the-race/parrot-and-its-jit.txt)). The branch is older than solana-sbpf 0.32.0, which was 1.21 times as fast as Agave [1.05, 1.32] in the first of these
series ([table](results/after-the-race/parrot.txt)), and it lacks two later speed-ups. The time for compiling, which parrot is built to reduce, is outside the clock of this race. [More](engines/README.md#the-branch-parrotperf).

Much of the 4.38 comes from outside the compiler. With jemalloc, the memory allocator that Agave ships with, in both programs it is 3.74 [3.35, 3.97]. With Agave's own signature checks in both it is 2.84 [2.55, 2.98] and 2.92 [2.62, 3.17]
(two series). Without our account table, which Agave's validator does not use without a patch, it is 3.46 [3.34, 3.55]. **With all three at once it is 2.17 [1.53, 2.40].** We measured these after the race on the same blocks
([more](#the-same-comparison-under-other-conditions)).

- **Fang, compiler only** replaces the engine inside Agave and leaves the rest to Agave, with two exceptions: it drops a buffer that only the interpreter needs, and behind a program it clears only the
  part of stack and heap that was used, where Agave clears all of both. Without these exceptions it was 1.60 [1.54, 1.93] times as fast as Agave, and in the same series trjitt 1.29 [1.16, 1.50] (5
  rounds after the race, [table](results/after-the-race/compiler-alone.txt)). It is the row to compare with the other engines in this table.
- **Fang** also replaces the work around the programs: signature checks, loading of accounts, calls between programs, system calls. Most of that has nothing to do
  with a compiler, and Agave could adopt it.
- **learned files**: two files (410 kB, packed) with facts about programs, made from 16 older blocks. They change the order and the shape of the machine code, never
  a result. Every memory access is still checked, by a joined check or by its own. [What is in them](race/learned/README.md).
- **Every run was right.** After each block the program compares every transaction with the recorded one (status, fee, compute units, logs, inner instructions, return data,
  balance of the fee payer) and the bank hash with the chain: 47,120 transactions and 192 bank hashes in every run. One extra run per contestant also compared the balances of
  all accounts before and after each transaction. 12,558 of the transactions had failed on the chain, and they failed here in the same way.

## The two claims we wrote down before the race

1. *"rattlesnake (engine only) is faster than every rival engine on 'programs' and 'without signatures': the whole interval is above 1."* **It holds for the engines that ran
   inside the same program.** The closest one is trjitt: 1.39 times inside programs [1.31, 1.45] and 1.30 times without signatures [1.23, 1.36] ([table](results/main-against-trjitt.txt)). It does not hold against
   Emberdancer, a replay engine with trjitt inside: in its series it needed 1,200 ms inside programs, and our compiler alone, inside Agave, 2,061 ms ([table](results/after-the-race/emberdancer.txt)).
2. *"rattlesnake is at least 4 times faster than Agave on 'transactions'."* **The median says yes, the interval does not.** The median is 4.38, but the interval starts at 3.90.

## The same comparison under other conditions

Clock "transactions", times as fast as Agave under the same condition. Each line says what was changed against the race. The last one changes three things at once. In that last series something from outside slowed
two runs of one round, one of Fang and one of its compiler, and the lower ends come from there (the other four rounds: 2.10 to 2.40 and 1.53 to 1.74). No run was left out.

| condition | blocks, rounds | Fang | compiler only |
|---|---|---:|---:|
| the race | 128, 10 | 4.38 [3.90, 4.54] | 1.69 [1.61, 1.73] |
| nothing recorded: no logs and inner instructions, as in a validator that only votes | 128, 5 | 4.51 [3.89, 4.66] | 1.70 [1.65, 1.76] |
| a second virtual processor of the same machine | 128, 3 | 4.27 [4.22, 4.45] | 1.61 [1.55, 1.71] |
| the 64 blocks before them, used for development, before the freeze | 64, 10 | 4.14 [3.97, 4.46] | 1.66 [1.52, 1.69] |
| all programs built with full link-time optimisation (after the race) | 128, 5 | 4.39 [4.19, 5.17] | 1.70 [1.63, 2.22] |
| the same, and the program file of Agave (not the compiled sBPF programs) on 2 MB pages like ours (after the race) | 128, 5 | 4.44 [4.15, 4.80] | 1.72 [1.60, 2.06] |
| the compiler alone, and nothing changed around it: the buffer for the call frames of the interpreter is there, and all of stack and heap is cleared (after the race) | 128, 5 | – | 1.60 [1.54, 1.93] |
| jemalloc in both, on the 64 development blocks, before the freeze | 64, 5 | 3.55 [3.52, 3.93] | not measured |
| the same, with the memory of jemalloc touched before the clock (after the race) | 64, 5 | 4.19 [4.14, 4.31] | not measured |
| **Agave's own memory allocator, jemalloc, in both** (after the race) | 128, 5 | **3.74 [3.35, 3.97]** | see the last line |
| **Agave's own signature checks in both** (after the race, two series) | 128, 5 and 5 | **2.84 [2.55, 2.98]** and **2.92 [2.62, 3.17]** | not affected |
| **without our account table**, which Agave's validator does not use without a patch (after the race) | 128, 5 | **3.46 [3.34, 3.55]** | not affected |
| **all three in bold at once** (after the race) | 128, 5 | **2.17 [1.53, 2.40]** | 1.62 [0.81, 1.74] |

**The signature checks.** Ours check eight signatures at a time and need a processor with AVX-512 IFMA; without it Agave's are used, and then the result on our machine is the line with 2.84 and 2.92. Without the time for
signatures on both sides it is 4.42 (table at the top). A validator checks signatures on other cores.

**The memory allocator.** All contestants of the race use a small allocator that has its memory ready before the clock. Agave ships with jemalloc. Here jemalloc takes fresh memory from Linux while the
clock runs. That costs both sides about the same time, 0.2 seconds on the 64 blocks, so the ratio falls. With its memory touched beforehand, as in a program that has been running for a while, most of the
difference is gone. We do not know which of the two is closer to a validator. (The rules say 3.65 where the table says 3.55. That is the ratio of the sums over all blocks; this page uses the median of
the rounds everywhere.)

Counted in other ways, from the same runs ([`results/main-facts.txt`](results/main-facts.txt)):

- With the time in which Agave hashes accounts on other cores while the clock runs, on both sides: 4.15.
- With the compiling before the first block, on both sides: about 1.74 (rough). The run is short: 128 blocks are 28 seconds of the chain, and a validator compiles a program once.

## What it does not show

- **It is not a validator.** One thread replays block after block. The account database holds only the accounts that these blocks use (about 45,000), all in memory. Not in the clock: network,
  consensus, reading from disk, compiling, hashing at the end of a block.
- **One of our short cuts would not run in a validator.** Agave's validator puts a callback between execution and commit, and then our short way for the accounts of a transaction (`flat_batch` in
  `engines/rattlesnake/files/solana-runtime/src/bank/flat.rs`) steps aside. Without the whole account table behind it Fang was 3.46 [3.34, 3.55] times as fast as Agave ([table](results/after-the-race/account-table.txt)).
- **One number can differ from Agave, in a case that mainnet does not allow.** A bank counts the bytes of its accounts. If a nonce account pays a fee with its whole balance, our short way does not count its bytes as Agave does. Agave accepts such a payment only where no minimum balance is asked for. We found this after the race.
- **It is one stretch of 28 seconds, on one machine**, right behind the 64 blocks that we used to test the harness. Every run plays those 64 first.
- **Protection is missing.** Agave hides constants and inserts random no-ops in the compiled code. Ours does neither. (In an earlier test on 16 older blocks Agave with both switched off was not measurably
  faster: 1.01 times as fast [0.98, 1.04], 6 rounds, both built with full link-time optimisation. These lines are not in this folder.) Ours looks up the learned files with a hash that is easy to forge.
- **Compiling is slower**: it takes two to four times as long as in Agave. A program that is deployed inside a block would be compiled inside the clock; none was in these blocks. In an earlier test one deployment took
  about 45 ms with Fang and 12 ms with Agave (these lines are not in this folder).
- **A block holds only valid signatures**, so the race does not show that our signature checks refuse what Agave refuses. A separate test with 330,140 sound and damaged signatures found no difference; it is
  not in this folder.
- **Firedancer is not here.** It cannot run inside this program, and we have not measured it.
- **Two of the others raced with proofs.** lean-svm-jit and trjitt come with machine-checked proofs for large parts of their code generation. Fang had none when it raced. Its [proof](../../fang) came later, and we have not compared what the three proofs cover.
- **It says little about the other engines elsewhere.** lean-svm-jit runs on an adapter that we wrote, because it was a little faster here than the one of its authors. In 96 of the 128 blocks
  its programs ran 1.70 times as fast as Agave's, in the other 32 together only 0.89 times. In its lazy mode the raced version has room for 4 MiB of machine code per program, and compiles again, also inside the clock, when a program needs
  more. In a test on the 64 open blocks with more room, its programs were faster than Agave's in every block ([more](engines/README.md#the-other-projects)). With our adapter its eager mode did not give the right
  bank hashes, so it ran in its lazy mode.
  trjitt runs with its strongest preset, on its author's interface for solana-sbpf 0.23, which we moved to 0.27.0 (163 lines). The author has since published one
  for 0.27.0 (`adapters/agave-4.5-sbpf-0.27` in the trjitt repository). It is not measured here.
  Both projects report more in their own tests.
- **Single runs vary.** No run was left out. Our two slowest gave 3.4 and 2.9, Agave's slowest gave us 5.2. In our slowest run (`round` 5 in the lines, which count from 0) there were 2,046 page faults inside the clock instead of 30. We do not
  know where they came from, nor why the others differ. [`results/`](results/README.md) has every run.

## What went differently than the rules say

[`RULES.md`](RULES.md) is unchanged since the freeze. These points came out differently:

- Three more closed sets were planned. The account states of two were deleted on the public server while we read them, the blocks of the third were not published in time. So there is one closed set.
- The blocks of the race were on our disk 80 minutes before the freeze, and their transactions had been counted. They were not replayed: the freeze was at 08:33:04, the first replay ended at 08:33:49.
- "All other processes are stopped" was true for the processes of our project. Windows and other programs went on.
- Emberdancer was announced as one more contestant. It cannot run inside Agave's replay program and was not ready for the race. It ran after it, in its own harness ([`emberdancer/`](emberdancer/README.md)).
  Our first series with it used a setting that made it hash whole programs again and again, so we repaired that and ran it once more. Firedancer cannot run inside Agave's replay program either, and we have not measured it.
- The rules say of the compiler alone: "our engine, nothing else changed". Two changes outside the programs were on: no buffer for the call frames of the interpreter (`RS_SETUP=4`), and behind a
  program only the used part of stack and heap was cleared (128 in `RS_OPT`). Until December 22 this page named only the first one.
- The rules do not say that our program's own code lies on 2 MB pages and Agave's does not. We measured it after the race: see the table above and [`race/README.md`](race/README.md). Nor do they say
  that our compiled sBPF programs lie on such pages. trjitt asks for them too, solana-sbpf and lean-svm-jit do not. We measured it after the race, with the compiler alone and nothing else changed:
  1.60 [1.54, 1.93] times as fast as Agave with such pages, 1.62 [1.44, 1.81] without them ([table](results/after-the-race/compiler-alone.txt)).
- Four of the announced controls are partial or missing. Agave without its code hardening ran only on the 16 older blocks (see above), not on these. jemalloc was measured for Agave, Fang and Fang's compiler, not for the
  other engines. The control on the half of the processor with the larger cache was not possible, because Windows decides which core is used; the line "a second virtual processor" is not that control. Agave's own engine with
  our changes around it ran only on the 64 open blocks: 1.57 times as fast as Agave [1.52, 1.60] ([table](results/before-the-freeze/open-blocks.txt)).

## Run it yourself

You need Linux on an x86-64 processor with AVX-512 (F, VL, DQ, BW, IFMA), AVX2 and SHA-NI, eight cores, and 64 GB of memory to be safe (one run takes up to 10 GB). [`setup.sh`](setup.sh) lists the programs it needs.

```
./setup.sh                          # 1. published crates + our patches -> five programs in bin/
blocks/fetch.sh newest              # 2. 192 new blocks and the accounts they use, about 130 GB of traffic
race/race.py blocks/SLOT            # 3. checks every contestant once, then 10 rounds, about an hour
race/table.py results/mine.jsonl    # 4. the table; with from=SLOT+65 it leaves out the first 64 blocks, like our table
```

SLOT is the folder that step 2 has made. The raced blocks themselves can no longer be fetched from public servers once the snapshot behind them is deleted; [`blocks/README.md`](blocks/README.md) says what to do.
Without Lean on your machine `setup.sh` leaves out trjitt and builds the rest. Other hardware gives other numbers.

**What we tested of this.** Steps 1, 3 and 4 ran from a copy of this folder: all contestants of the race, one round on the 64 open blocks, every result right. With `agave` and `rattlesnake`, built from this folder, `race.py` also
ran four timed rounds on the raced blocks, on a busier machine: Fang was 4.04 times as fast as Agave [3.31, 4.32] ([table](results/after-the-race/repeat.txt)). Step 1 was built without a network (`OFFLINE=1`), and its downloads
were tested in an empty folder with an empty cargo cache: every file was equal to the one of the race. `agave-parrot` was built from a copy of this folder too, so far only without a network, and was right on the raced blocks
(`race.py --check`). A complete run of `blocks/fetch.sh` from a fresh clone, for the window of the race, took 1 h 46 min on December 22, and every file was that of the race. The collector that it starts is the one that fetched the raced blocks, [with one changed check](blocks/README.md#how-a-window-is-checked)
and the new addresses of the snapshot server's lists.

Parts of it: `./setup.sh agave rattlesnake` builds only these two, `./setup.sh agave-parrot` builds Agave with the branch `parrot/perf`, `race/race.py blocks/SLOT --check` only checks the results, `race/table.py results/main.jsonl from=484198511` makes our table from our raw lines.

## Is this the raced code?

- `setup.sh` takes the published crates, applies the patches and compares every file with the list of the raced source tree. It stops at the first difference.
- [`FINGERPRINTS.txt`](FINGERPRINTS.txt) has the SHA-256 of all programs, settings and scripts, written before the first replay of the closed blocks. It says
  which files were raced. It proves neither this nor the date, because nobody outside had it before.
- **The same programs.** Built under the folder names of the day, the sources that `RACED=1 ./setup.sh` writes give all five raced programs again, byte for byte. (In `lean-svm-jit` one line that names a folder was put
  back for this, see [`engines/README.md`](engines/README.md).) For `agave` and `rattlesnake` this was repeated on the same machine from a fresh copy of the folder, with the same result. Nobody else can repeat it, because it needs
  the names of our folders: in any other folder the program file differs, because cargo writes names of folders and marks made from them into it. The library of trjitt, which is written in Lean, was not built again.
- **The same results.** `agave` and `rattlesnake`, built from this folder in an empty directory without a network, replayed the raced blocks with `race/race.py --check`. Every receipt, every balance and every
  bank hash was right, and the account files were equal to those of the race. The other three contestants and the two controls with jemalloc, built the same way, were right on the 64 open blocks.
- **The same machine code.** The raced rattlesnake and the one built from this folder wrote down the machine code that they made for the raced blocks (`RS_DUMP=DIR`, both compiled with one thread): 561 programs, 703 MB. The only differences are
  the targets of 87,364 calls to small shared pieces, one piece for each system call. These pieces lie in the order of Agave's table of system calls, which is random at every start. Each piece of the one stands for
  exactly one piece of the other.
- **Code that was off.** The replay program still holds older code for single programs. It is switched off for every contestant ([`replay/README.md`](replay/README.md) names the files).

## What is here

| | |
|---|---|
| [`RULES.md`](RULES.md), [`FINGERPRINTS.txt`](FINGERPRINTS.txt) | the rules and the fingerprints as they were frozen. The rules call the second file `FREEZE.txt` |
| [`setup.sh`](setup.sh) | builds every contestant |
| [`engines/`](engines/README.md) | patches and new files of each contestant |
| [`replay/`](replay) | the replay program that all of them share, and its judge (`src/judge.rs`) |
| [`race/`](race/README.md) | order, clocks, statistics, settings, learned files |
| [`blocks/`](blocks/README.md) | the collector, and the list of the raced files |
| [`results/`](results/README.md) | every run of the race and of the controls, and the tables |
| [`emberdancer/`](emberdancer/README.md) | the same blocks in Emberdancer's own harness |
| [`original/`](original/README.md) | the scripts that ran the race on our machine, for reading |

## Licence

Our files are under Apache-2.0, like this repository. The raced source files have no header that says so, because their SHA-256 is fixed in the lists. The patches change crates of Agave and solana-sbpf,
the adapter in aeyakovenko/sbpf, trjitt and Emberdancer (all Apache-2.0). No source file of anybody else is copied here: `setup.sh` fetches the published crates, the branch `parrot/perf`, lean-svm-jit and trjitt, and Emberdancer is
fetched by hand ([`emberdancer/`](emberdancer/README.md)). All of them keep their own licences. Three routines of our signature code follow curve25519-dalek
(BSD-3-Clause, [licence](engines/rattlesnake/LICENSE-curve25519-dalek)), and the Jacobi symbol follows libsecp256k1 (MIT, [licence](engines/rattlesnake/LICENSE-libsecp256k1)). Details: [`engines/README.md`](engines/README.md).
