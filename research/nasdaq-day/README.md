# As many swaps as Nasdaq's stocks have trades in a day, on one PC

On Monday, 28 December 2026, the stocks and funds listed on Nasdaq were traded 44,018,916 times. We made just as many swaps for Solana, signed every one of them, and packed them into 2,516 blocks that keep to Solana's limits of today. One gaming PC ran them all in 40.1 seconds. That's 1,097,362 swaps every second, with every signature checked.

Only the numbers are Nasdaq's: 44,018,916 trades in 5,785 stocks and funds. So there are 5,785 coins here, each with its own pool. Which coin is traded when, for how much and by whom is made up. This isn't a replay of the real trades, and we have nothing to do with Nasdaq.

The program that ran them is Fang, our engine. It's Agave 4.5.1, the validator software of Solana, with our changes. It turns Solana's programs into machine code of its own, and that code runs only after a checker has accepted it. The checker is written in [Rattle](https://github.com/anthropics/rattle), and there's [a proof](../../fang/checker) for it. The rest of the engine has tests and no proof.

Agave as it is published needs 2 minutes and 55 seconds for the same blocks on the same PC, with the best setting that we found. That's 4.3 times as long. But Fang lets the graphics card check the signatures, and Agave can't use one. Without the card Fang needs 54.9 seconds, and Agave takes 3.1 times as long as that.

Is the result right? After every block, Solana sums up all accounts in one number, the state hash. The published Agave worked out these hashes, and Fang had to come to the same one after each of the 2,516 blocks, with the same number of compute units, Solana's measure of work. At the end, all 57,850 accounts of the pools and traders hold exactly what a separate calculation says. It knows the formula of the swap and the fees, and no engine has a part in it.

This is an experiment on one PC, and nobody outside of our team has reviewed it.

## Check it yourself

The short version runs the opening 60 blocks of the day, with 1,050,000 swaps. It takes about half a minute and 5 GB of memory, and you don't need a graphics card. The programs have to be built once before. On our PC that takes about two and a half minutes for each of the two engines, without the downloads. You need Linux on x86-64, Rust, a C compiler, make, perl, patch, curl and Python 3. For Fang you also need Bazel, and Rattle next to this repository, built as the [main README](../../README.md) says.

```
cd research/nasdaq-day
./build.sh
./day.sh small
```

It makes the blocks, lets the published Agave work out the state hashes, runs Fang on them three times, and compares. On our PC the last line was:

```
small: 1,050,000 swaps in 60 blocks. Agave 4.48 s (234,598 a second). Fang 1.07 to 1.45 s (791,826 a second in the middle one of 3 runs), signatures checked by the graphics card. All 60 state hashes are the same, also as in results/hashes.txt, and all 57,850 accounts hold what the list says.
```

`./day.sh day` does the same with the whole day, in about five minutes and with 24 GB of memory. It runs Fang only once, and with `ROUNDS=3 ./day.sh day` you get three runs like ours. The generator makes the same blocks for everybody, byte for byte, so you can compare your state hashes with ours in [`results/hashes.txt`](results/hashes.txt). The script does that too.

Would it notice a mistake? `./day.sh small mistakes` plants seven of them, one at a time: a wrong signature, a changed transaction, a wrong hash in the chain, two parts of a block in the wrong order, a wrong vote certificate, a wrong state hash, and an account with one lamport more. Fang stops at each of them.

## The runs

| | seconds | swaps a second | half of the blocks took less than | the slowest block | seconds until all is cleaned up | memory at most |
|---|---|---|---|---|---|---|
| Fang, run 1 | 40.11 | 1,097,362 | 15.6 ms | 189 ms | 41.30 | 14.7 GB |
| Fang, run 2 | 40.53 | 1,085,972 | 15.7 ms | 153 ms | 41.70 | 14.7 GB |
| Fang, run 3 | 39.46 | 1,115,414 | 15.3 ms | 203 ms | 40.62 | 15.0 GB |
| Fang without the graphics card | 54.86 | 802,401 | 21.3 ms | 265 ms | 55.81 | 14.5 GB |
| Agave as published | 174.71 | 251,952 | 68.5 ms | 283 ms | 175.05 | 7.3 GB |

29 December 2026, on an AMD Ryzen 9 7950X3D (16 cores, 32 hardware threads) with an Nvidia RTX 4070 SUPER, 38 GB of memory for Linux, Ubuntu 24.04 under Windows 11 (WSL2). These are all runs of the whole day with the final version. Agave went first, then Fang three times, and the run without the card was the last one. What the programs said is in [`results/`](results), and `tools/fill.py` made the numbers on this page from it. The number at the top is the middle one of Fang's runs.

**The times vary.** Other programs were open on this PC, and Windows decides which processors Linux gets and when. While we worked on it, one version of the program needed 47.8, 44.4 and 39.8 seconds for the whole day. The last of these was with the free memory made ready before the clock starts, as described below.

**The best setting for Agave.** We tried 28 settings on the 60 blocks, in 48 runs: how many threads run swaps, how many check signatures, and how long a thread without work waits awake before it sleeps (with our small library `spin.so`, [what it does](../one-hour/replay/README.md#agave-with-threads-that-spin)). The best one has 12 threads for swaps, 14 for signatures, and 200 microseconds awake. This is how many swaps a second Agave ran with 200 microseconds. Where we ran a setting more than once, it's the middle run, or the average if there were two:

| threads for signatures | 6 for swaps | 8 for swaps | 10 for swaps | 12 for swaps | 13 for swaps | 14 for swaps | 16 for swaps | 20 for swaps | 24 for swaps |
|---|---|---|---|---|---|---|---|---|---|
| 4 |  | 97,879 |  |  |  |  |  |  |  |
| 8 |  | 180,084 |  |  |  |  | 176,745 |  |  |
| 12 |  |  | 223,500 | 226,908 |  | 223,518 | 226,837 | 210,531 |  |
| 14 |  |  | 222,309 | **245,504** | 247,687 | 241,429 | 229,026 |  |  |
| 16 | 189,553 | 201,060 | 224,021 | 225,378 |  | 215,765 | 227,048 |  | 212,729 |
| 32 |  | 200,109 |  |  |  |  |  |  |  |

The signatures matter most. With 4 threads for them, the number from our race over the hour, Agave needs more than twice as long here. In [the hour](../one-hour/replay/README.md#its-settings) no other number was clearly better. One run with 13 and 14 threads was as fast as the best setting, and the difference is smaller than the one between two runs. The other lengths of waiting weren't better. Every run is in [`results/agave-settings.txt`](results/agave-settings.txt).

## What is on the clock

The clock starts when the program asks for the opening block, and it stops when the state hash of the last block has been compared. In the runs in which Agave worked the hashes out, they're written down instead of compared. Apart from that it's the same clock for both, in the same program: the [replay program of the hour](../one-hour/replay), with Agave's crates or with Fang's.

| on the clock | not on the clock |
|---|---|
| reading the packed blocks, unpacking them, taking them apart. A thread of its own does that during the run, up to 64 blocks ahead | making the blocks. They lie in memory as a file when the clock starts, 3.7 GB packed and 15.8 GB unpacked |
| all 44,018,916 signatures | loading the state before the opening block: the bank, 65,297 accounts, and the list of older transactions |
| the chain of hashes, the age of every blockhash, the search for copies | getting the graphics card ready: its program is loaded, and it works for 0.4 seconds on known signatures so that it's awake |
| fees, and Solana's limits of size and cost for every block | writing once to the free memory, at most 16 GB, while the program waits for the start. WSL hands free memory back to Windows and gets it back slowly, and without this step that would happen during the run. It's done for both programs ([`tools/start.py`](tools/start.py)) |
| loading the two programs of the day, the swap and the token program, compiling them, and checking the machine code | taking everything down, reading the report, and the comparison with the list of 57,850 accounts |
| running the swaps and storing what they changed | |
| the end of a block: vote certificates, vote rewards, clock, the hash of all changed accounts, the state hash and its comparison | |

Behind the replay two more threads make blocks final, write changed accounts into files and clean up, and Fang has a third one that frees memory. When the clock stops, they still have some work left. The table has the time until that's done too. In [the race over the hour](../one-hour/RULES.md) our rule was that this later time counts if it's more than 1 % later, and here it's 3 % later for Fang. By that clock the middle run took 41.3 seconds. That's 1,065,958 swaps a second, and Agave took 4.2 times as long.

**Not part of this at all:** the network, votes and consensus, making blocks as a leader, writing the ledger to a disk, snapshots, and history for wallets and explorers. The files with accounts go into memory here, not onto a disk. Nobody has recorded what each of these swaps has to say, so logs and other receipts aren't kept or compared, in either program. The state hash covers every account that a block has changed.

## What is real and what is made up

| real | made up |
|---|---|
| 44,018,916 trades, the "Total Trades" of all Nasdaq-listed issues on 28 December 2026, from Nasdaq's [daily market summary](https://www.nasdaqtrader.com/Trader.aspx?id=DailyMarketSummary) ([what it counts](https://www.nasdaqtrader.com/Trader.aspx?id=DailyMarketSummaryDefs)) | how the trades spread over the coins: coin number i is traded as often as 1 / i<sup>0.85</sup> says. The busiest one has 2,400,604 swaps, the last one 1,539 |
| 5,785 issues | the pools: each begins with 85 SOL and 200 million coins |
| the frame of the blocks: 2,520 slots of Solana from 22 December 2026 with their leaders, headers, vote certificates and clock, and the accounts that every block needs. It's the beginning of [the hour that we raced before](../one-hour) | four traders for each coin, 23,140 in all, each with 10,000 SOL and 1 million coins. They toss a coin: a purchase for 0.001 to 0.201 SOL, or a sale of 1 to 3 % of what they hold |
| Solana's formats and limits. The published Agave accepts every block | the keys. They're made from a text and a number, so everybody has them. They are for this test only |

- Every swap is a transaction of its own with one signature and two instructions: the payment, and the swap. There are 22,007,737 purchases and 22,011,179 sales. None fails, and each of them asks for exactly the amount that the formula gives. If a swap ran in the wrong order, it would fail or pay something else.
- A block has 17,500 swaps, only the last one has 6,416. About 17,966 of them would fit into Solana's cost limit, which is 50 million units for a block in these slots of 200 milliseconds. That's counted by what the swaps have used, as Agave does it when it checks a block. A leader who makes a block reserves what a transaction asks for, and these name no limit of their own, so a leader might not pack a block this full.
- Every swap names the hash of the block 32 before its own, about seven seconds old. Solana accepts 150 blocks.
- The blocks come much faster than on the chain. There these 2,520 slots took 9 minutes and 7 seconds, with other transactions in them.
- The swap program is the one in [`research/swap`](../swap), byte for byte. In that experiment a sale takes 177 compute units of its own code. The coins here belong to Solana's classic token program, and with those it's 176 for a sale and 1,148 for a purchase. With the payment and the work of the token program it's 252 and 1,374.

## What is proved, and what is only tested

**Proved:** two things, and only these.

- [The swap program](../swap): a trade pays what the formula gives or it doesn't go through, and whoever has put money in can always take their share out. The theorem is about the finished file that runs here, on a model of Solana's machine, [svm-antt](https://github.com/aeyakovenko/svm-antt). [What this proof takes for granted](../swap/README.md#what-is-taken-for-granted) is on its page.
- [The checker](../../fang/checker) that reads Fang's machine code before it runs: what it accepts does what the program says. Fang made machine code for both programs of the day, and the checker accepted both. [What this proof takes for granted](../../fang/checker/README.md#what-nobody-proves) is on its page.

**Only tested:** everything else in the engine. That's the scheduler, the table of accounts, the signatures on the graphics card, the search for copies, the hashes and the end of a block. The 2,516 state hashes are such a test, and a good one, because one wrong lamport in one account changes them. They say that these blocks came out right. They don't say that every possible block would.

**Blocks that have to be refused.** We gave the same blocks to Fang and to Agave 4.5.1: with transactions that come twice, with forged signatures, one compute unit over a limit, recorded blocks that we damaged at random, and more. Fang has to refuse a block for the same reason and in the same slot as Agave, and where Agave accepts it, every state hash and every receipt has to be the same. 368 of these checks came out as they should and 8 didn't ([`results/tests.txt`](results/tests.txt)). All 8 are one [known fault](../one-hour/engine/README.md#known-faults) that the engine of the hour has, too: a block with two footers ends the program instead of being refused. The scripts of these tests aren't in this folder.

**The graphics card.** Its program gives the same answers as the engine's check on the processor for all 44,018,916 signatures of the day, for the 8,186,201 signatures in [the hour of real blocks](../one-hour), for the same real ones with one bit changed, and for 131,358 cases at the edges of the rule ([`results/card.txt`](results/card.txt)). When the card refuses a signature, the processor checks it again, and a block is refused only if the processor says so too. If the card breaks, or doesn't answer within two or three seconds, the processor takes over. But if the card said "right" for a wrong signature, nobody would notice. That's why it was compared so often.

**Mistakes that we found on the way.** Before the final runs we read the changes again and tried to break them, with damaged blocks and with a graphics card that fails on purpose. This is what came up, besides smaller things, and it's repaired:

- A refusal could get lost if it came at the very moment in which a block ended. The published engine of [the hour](../one-hour/engine) still has this gap.
- A card that never answered stopped the whole replay.
- If the card's program had stopped halfway, an old answer could have counted for a new signature.

## Where the comparison is fair, and where it isn't

- **Fang has a graphics card, Agave doesn't.** Agave 4.5.1 can't use one. Without the card Fang needs longer: 54.86 seconds for the whole day (`./day.sh day nocard`), and that is 3.1 times as fast as Agave. The 60 blocks took 1.37 to 1.57 seconds instead of 1.07 to 1.45 seconds, and Agave takes 4.48 seconds for them.
- **The blocks lie ready.** Both programs read up to 64 blocks ahead. Fang does more with that: it checks the signatures of the next blocks and runs swaps of the next block while the present one is being finished. At the tip of the chain there is no next block yet. So we also ran the 60 blocks with a switch that lets a program read a block only when the one before it is finished (`./day.sh small single`). Fang needed 1.40 to 1.79 seconds that way instead of 1.07 to 1.45 seconds, and Agave 4.41 seconds instead of 4.48 seconds.
- **These blocks are simple.** There are only two programs, both small, no transaction fails, and nobody trades more than one coin. A swap uses about 813 compute units, with everything that belongs to it. In [the hour of real blocks](../one-hour) a transaction used about 40,000 on average. There were about 1,500 programs, and more transactions had to wait for each other. Fang ran about 88,000 of them a second, so a million a second here isn't a million a second there. Counted in compute units, it even got through about four times as much there in every second.
- **It matters how the trades spread over the coins.** Swaps in the same pool have to wait for each other. On 60 blocks with the trades spread evenly over all 5,785 coins Fang ran about 716,000 swaps a second, and over 100 coins about 620,000. The 60 blocks of `./day.sh small` came to about 792,000, because such a short run is slower than the whole day anyway. If all trades go to a single pool, a block holds only about 7,100 of them, and Fang ran about 48,800 a second. Agave, which we ran only once on each, came to 167,000, 116,000 and 11,900.
- **On real blocks we have other numbers.** In that hour Fang was 6.93 times as fast as Agave with the best setting that we had found for it, with 16 of the 32 hardware threads for both and without a graphics card. In a second hour it was 5.19 times.
- **We tuned Fang on these blocks.** Its settings, and some of its changes, were chosen by trying them on parts of this very day. For Agave we only looked for the best setting.
- **It's less work for each swap, not more cores.** Agave kept about 26 of the 32 hardware threads busy, Fang about 16. For the whole day Agave needed 4,598 seconds of processor time and Fang 636. Both numbers include threads that wait awake, and Fang's don't include the work of the graphics card.
- **The state is small.** Only the accounts of the day are there, not the hundreds of millions that Solana has. That makes looking them up faster for both.
- **Fang leaves out a protection.** Agave hides constants in the code that it compiles and inserts random empty instructions. Fang does neither.

## What it doesn't show

- It isn't a validator, and it doesn't say that Solana can do this many swaps today. It's the part that runs blocks, on one PC, with blocks that were made before.
- It says nothing about Nasdaq's computers. They match orders, and that's another job.
- It's one PC with one graphics card, and Linux runs under Windows on it. Other hardware gives other numbers. Fang uses AVX-512 where it finds it.
- The [known faults](../one-hour/engine/README.md#known-faults) of the engine from the hour are still there. The block with two footers is one of them.

## What is new in the engine

The engine is the one that [replayed an hour of Solana](../one-hour/engine), and [`engine/engine.patch`](engine/engine.patch) is what has changed since then. [`engine/changes.txt`](engine/changes.txt) lists the files. The most important changes:

- **The cores have two kinds of work.** Some threads only run swaps and store them. The others take blocks apart, check, and make hashes, so the data of the swaps stays in the caches of the threads that need it.
- **The signatures go to the graphics card** as soon as a block is read, long before its turn ([`card/`](card)).
- **Less waiting for the same memory.** Counters, statistics and lists that all threads shared are now kept by each thread and added up in groups. An account that's only read gets a copy for each thread.
- **The scheduler looks at fewer candidates** before it picks the next swap, and it gets the next block earlier.
- **Copies of a transaction** are found in a table that is made while the blocks are taken apart, before their turn.

`day.sh` sets these switches, besides those of [the hour](../one-hour/engine/README.md):

| switch | what it does |
|---|---|
| `RSX_CARD=1` | the signatures go to the graphics card. If there is none that works, the program says so and the processor checks them |
| `RSX_STREAM_HELPERS=5` | so many of the threads take apart, check and hash, and run no swaps. 0: every thread does everything |
| `RSX_STREAM_SOON=1` | the next block is handed over as soon as there is room for it |
| `RSX_STREAM_AHEAD=1`, `RSX_STREAM_WIN=20000` | so many blocks, and so many transactions, may run before their turn. In the hour these were 3 and 2,048 |
| `RSX_STREAM_LOOK=16` | so many candidates are looked at when a thread chooses what to run early. `RSX_STREAM_TOP` (64) is the same for swaps whose turn has come |

Two tools for measuring are still in it: `RSX_STREAM_TRACE=FILE` writes down when which thread did what, and `RSX_STREAM_SAMPLE` is a profiler. Neither does anything unless it's set. There is no switch that leaves out signatures.

## What is here

| | |
|---|---|
| [`build.sh`](build.sh) | builds the three programs into `bin/` |
| [`day.sh`](day.sh) | makes the blocks, runs both programs and compares. `./day.sh --help` lists its steps and settings |
| [`generator/`](generator) | makes the blocks, and works out what every account has to hold in the end. It needs no crate of Solana |
| `frame.tar.xz` | what the blocks take from the real chain, 2.3 MB. `nasdaqday frame` makes it from [the raced hour](../one-hour/data), and only the list of the older transactions is left empty in it. In our runs above it was full. No state hash depends on it |
| [`engine/`](engine) | `replay.patch` is for the replay program, the same for both engines: packed blocks, blocks without receipts, the comparison with the list. `engine.patch` is for Fang |
| [`card/`](card) | the crate that checks signatures on a graphics card of Nvidia. `kernel/kernel.c` is its program, and `kernel/make.sh` compiles it with clang, without any tool of Nvidia |
| [`tools/`](tools) | `sources.sh` puts the sources of both programs together from the published ones and the patches. `make-patch.sh` makes the patches again from changed sources. `start.py` makes the free memory ready, `report.py` writes the last line, `fill.py` the numbers on this page |
| [`results/`](results) | what the programs said in our runs, the state hash of every block, the comparison of the graphics card with the processor, the checks with damaged blocks, and the SHA-256 of the files with the blocks |

Versions: Agave 4.5.1 and Rust 1.100.1, both as in [the hour](../one-hour), clang 18 for the graphics card, Nvidia's driver 610.88. The checker in the program that we measured is the one of the race over the hour, from commit `5407868`, and its theorem is the one that fits this engine. `build.sh` takes [the checker in this repository](../../fang/checker), which is a later version. The later theorem also asks the engine to note in the checker's own tables what has been written to a program's stack and heap, and this engine notes that in another place ([what is not proved](../../fang/engine/README.md#what-is-not-proved)).

`build.sh` runs no proof. How to check the two proofs is on their pages: [the swap program](../swap/README.md#checking-the-proof) and [the checker](../../fang/checker/README.md#check-it-yourself).

If you find something, please open an issue. The licence is [Apache 2.0](../../LICENSE), and [`NOTICE`](../../NOTICE) names the other projects whose code is in here.
