# The final race: rules fixed before the closed blocks are opened

Written 22 December 2026, 06:15 (UTC-6). Nothing has been replayed or timed on the closed blocks at this point; they are not even complete on disk.

## Question
How long does Agave 4.5.1 need for the transactions of real Solana mainnet blocks with different program engines, when every engine gives exactly the result that the chain recorded?

## Blocks
| set | slots behind | blocks | use |
|---|---|---|---|
| D0 | 483398301 | 16 | development: our engine was built and tuned on it |
| D1 | 484198446 | 64 | development: harness, settings, mistakes are found here |
| C1 | 483598343 | 64 | **closed**: opened once, after the freeze |
| C2 | 483798391 | 64 | **closed**: opened once, after the freeze |

Sources: public snapshots and the public block archive. Two sources have to agree on every receipt before a set is used.

## Contestants
All run in the same replay program (Agave 4.5.1 crates) with the same compiler, build profile, allocator, core and block data. Only the engine differs.
1. `agave`: Agave as released, solana-sbpf 0.27.0
2. `agave-next`: Agave with solana-sbpf 0.32.0, its best setting
3. `lean-svm-jit`: the authors' own adapter, best setting
4. `trjitt`: the authors' own adapter, best setting
5. `rattlesnake (engine only)`: our engine, nothing else changed
6. `rattlesnake`: our engine and our changes around it (calls between programs, account handling, system calls, signature checks)

The best setting of a rival is chosen on D0 and D1 only, by the helper who takes the rival's side. Controls: Agave with code hardening switched off; Agave with our changes around the engine but its own engine; the allocator that Agave ships with (jemalloc) for all; rattlesnake without the learned layout files.

## What counts as correct
For every block the bank hash must equal the one on the chain, and status, compute units, logs, balances, inner instructions and return data of every transaction must equal the archived receipts. A contestant with a difference is reported with it and gets no speed figure for that set until the cause is known. Every timed run is checked, not only separate ones.

## Clocks
- **transactions**: signature checks, loading, execution, commit, one block after the other on one core
- **without signatures**: the same without the signature checks (a validator does them on other cores)
- **programs**: time inside program execution only
- reported next to them: time to load and compile all programs, peak memory
Not in any clock: network, consensus, final hashing of a block.
Each clock once with everything recorded (logs, inner instructions) and once as a voting validator runs (nothing recorded).

## Runs
- one process per run, pinned to one core, programs compiled before the clock starts, for every contestant
- all other processes of the machine are stopped while the clock runs
- 10 rounds per closed set; in a round every contestant runs once; the order rotates and reverses from round to round
- no run is dropped, except one that was killed from outside (memory guard); such a run is repeated and counted in the report

## Result
Per set: median of the ratios within the rounds, with a 95 % bootstrap interval. The headline is the smaller of the two closed sets, not the better one. D0 and D1 are shown, marked as development blocks.
Claims to be tested:
1. rattlesnake (engine only) is faster than every rival engine on "programs" and "without signatures": the whole interval is above 1.
2. rattlesnake is at least 4 times faster than Agave on "transactions".
A claim that fails is reported as failed.

## Freeze
Before C1 and C2 are opened, the SHA-256 of every binary, settings file and learned file goes into `FREEZE.txt` next to this file. A repair after that date means: say so, and repeat all contestants.

## What this race cannot show
It is not a validator on the network. Our engine is a prototype without a finished proof; the two Lean engines come with proofs of their code generation, ours does not yet. Code hardening is off in ours and on in Agave (control: switching it off does not make Agave faster).

## Added 22 December 2026, 06:32 (UTC-6)
C1 and C2 are still closed: their account state is not even downloaded yet.

**Learned files.** Our engine can use two small files with facts about programs it has run before: which blocks of a program usually run, and which memory checks can be merged. They change only the order and the shape of the machine code, never a result.
- The files used on C1 and C2 are learned from D0 only. D0 lies before both of them in time (C2 by 1.8 days, C1 by 0.9 days), as it would be in operation. D1 lies after them and is not used for learning anything that runs on C1 or C2.
- A program that is not in the files gets the order that the engine guesses from its text alone.
- The arm "without learned files" is timed in every round of the closed sets, not only once, and stands in the main table. Claim 2 is tested with files; the figure without files is printed next to it.

**Other half of the processor.** The timing core has 32 MB of L3 cache. As a control every contestant also runs 3 rounds on a core of the half with 96 MB.

**Clock.** The Linux clock of this machine runs 10 % fast against its own time stamp counter (measured: tick 11000 instead of 10000). All milliseconds are converted with the time stamp counter; the ratios do not change.

## Added 22 December 2026, 07:23 (UTC-6): other closed blocks, one more contestant
**Why.** The public source deleted the snapshots behind C1 and C2 while we were reading them (06:46: HTTP 404 for the first pieces of 483798391; 07:17: a third of the pieces of 483598343 empty). Their account states were never complete here, and nothing of the two sets was replayed or timed.

**Replacement, chosen by what still exists, not by content.** Exactly one complete public snapshot remains whose blocks are already in the public block archive: 484198446, the one behind D1.
| set | slots | blocks | transactions | use |
|---|---|---|---|---|
| C3 | 484198511 to 484198638 | 128 | 28,868 | **closed**: the blocks that follow D1; never replayed before the freeze |
| C4 | 484598650 to 484598713 | 64 | not known yet | **closed**: behind the newest snapshot (22 December, epoch 1121); only if the public archive publishes the blocks in time |
| C1, C2 | as above | 64 + 64 | | only if the account states can be bought from an archive service; then they are opened like the others |

A run on C3 starts at the snapshot, replays D1 first (as a validator would have done) and then C3; only the clock of the blocks of C3 counts. The headline is the smallest result among the closed sets that could be opened; which ones could not is said next to it.

**Learned files** for all closed sets: from D0 only, as before. D1 is not used for learning, although it lies directly before C3.

**One more contestant.** Emberdancer (github.com/emberian/emberdancer, published 21 December) is a whole validator replay in C with trjitt inside. It can not run inside the Agave replay program, so it runs in its own test program on the same blocks and the same core. Its clock is described next to its numbers, its own figure and the figure for the same work as our clock are both shown. Its fastest published mode ("kept paths") needs parts of trjitt that are not public.

## Added 22 December 2026, 08:32 (UTC-6): the last changes before the freeze
Nothing has been replayed or timed on the blocks of C3 at this point. Their data was packed at 08:29 and compared with its list of files; that is all.

**Blocks.** C1, C2 and C4 can not be opened today (see above), so C3 is the closed set of this race: 128 blocks, slots 484198511 to 484198638. In the folders it is called `c3`; it contains the 64 blocks of D1 in front, because a run has to start at the snapshot.

**Best settings of the rivals, chosen on D0 and D1.** lean-svm-jit compiles a function when it is called for the first time. It runs in its lazy mode, and right before the clock of every block all transactions of this block are executed once without effect, so that everything is compiled and in the caches. No other contestant gets this. Replaying all blocks twice in one process and timing the second pass was not better (series D1s, 3 rounds: 3,072 against 3,004 ms). Its eager mode did not reproduce the bank hashes of D1 in this harness; the reason is not known yet and may lie in the adapter, so nothing is claimed about it. Without its limit for the call depth, which the chain does not allow, it needed 2,922 ms. trjitt runs with the preset `full` and the interface `host` (2,709 ms; interface `elf` 2,745 ms). Agave with solana-sbpf 0.32.0 runs with the best of the settings tried on D0.

**Adapter.** lean-svm-jit does not run on the adapter of its authors here, but on one written by the helper who takes its side: it fills the engine's table of memory regions better and was a little faster on D0 (1,048 against 1,060 ms). trjitt runs on the interface of its authors.

**Memory allocator.** Every contestant uses the same small allocator, which has its memory ready before the clock starts. That is not the allocator Agave ships with (jemalloc), and it matters. Measured on D1 (5 rounds, series D1j): with jemalloc in both, rattlesnake is 3.65 times as fast as Agave instead of 4.2 times. All of the difference is the first use of new memory (about 95,000 page faults or 0.2 seconds in both), which a node that has been running for a while mostly does not have. A second control, jemalloc in both with memory that was used once before the clock, runs on D1 after the race. The result with jemalloc is shown next to the headline.

**What the headline is.** The median over 10 rounds of Agave's time divided by rattlesnake's, clock "transactions", on the 128 blocks of C3, with the common allocator and with the learned files; the figures without the files, with jemalloc and with nothing recorded stand in the same report.
