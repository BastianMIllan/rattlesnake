# Emberdancer on the same blocks

[Emberdancer](https://github.com/emberian/emberdancer) is an execution and replay engine in C, a fork of [Firedancer](https://github.com/firedancer-io/firedancer) by the author of [trjitt](https://github.com/emberian/trjitt), whose compiler it uses. Its author calls it research software. **No number here is one of Firedancer itself**; we have not measured that. Emberdancer is a program of its own and cannot run inside [our replay program](../replay/README.md) like the engines of [`others/`](../others/README.md). So it replayed the same blocks from the same accounts in its own test for several tiles, `test_replay_multitile`. That test runs the real parts of its validator (`replay`, `execrp`, `accdb`, `jit`), each as a process of its own.

## Result

|  | seconds for the hour | until everything was cleaned, too | times as fast as Agave as we had set it before the race | per block | most memory |
|---|---:|---:|---:|---:|---:|
| **Fang** | **84.8** | 85.4 | 8.23 (8.20 to 8.24) | 5.18 ms | 11.6 GB |
| Emberdancer | 188.2 |  | 3.70 (3.60 to 3.70) | 11.50 ms | 26.5 GB, reserved |
| Agave 4.5.1 | 697.6 | 697.6 | 1 | 42.62 ms | 11.2 GB |
| Emberdancer with kept paths, programs compiled before, one run | 180.5 |  | 3.86 | 11.03 ms | 26.9 GB, reserved |
| Emberdancer with kept paths, nothing compiled before (it kept its native code for the other run), one run | 191.5 |  | 3.64 | 11.70 ms | 26.9 GB, reserved |

It ran in the race itself, in turns with Agave and Fang. Every bank hash and every receipt was right in every run. Before the race it had replayed the whole open hour, too: 16,384 bank hashes and 4,630,946 receipts, none different.

Emberdancer also ran eight times by day, behind the [rounds with the better setting for Agave](../README.md#result). It needed 203.5, 201.2, 198.5, 213.5, 203.8, 199.4 and 191.3 seconds, and 212.0 in a run that counts as disturbed. The memory of our PC was not in the same state as in the race. Emberdancer asks for pages of 2 MB, and by day the free memory of this Linux was split into smaller pieces: in each undisturbed run 946 to 1,258 of these wishes were answered with small pages (in the race 19 to 68), and 3,915 to 5,160 times a thread had to wait while Linux made memory free or put pieces together (in the race 186 to 383). Beside the slowest run other programs of this Linux used 0.7 of a processor, in the race 0.1. How much of the difference comes from that we do not know: the fastest of these runs had to wait as often as the others. For Emberdancer we take the better series, the race: 188.2 seconds, and Fang was 2.22 times as fast there (2.22 to 2.27 within the rounds).

Fang starts on the next blocks before their turn, Emberdancer runs nothing before it. How much of Fang's lead that is: with one block at a time Fang needed 110.5 seconds for the raced hour (the median of 3 runs, by day), and 88.2 in the rounds of the same day in which the next blocks were ready ([control](../results/README.md#controls)). Emberdancer needed 188.2 in the race.

On 23 December the author repeated our [first race](../../block-race), 128 blocks on one core with everything compiled before, on another PC, with a newer Emberdancer and the Fang that had raced: Fang was first there, too, 1.10 times as fast as Emberdancer (1.10 to 1.14) and 4.6 times as fast as Agave ([their page](https://github.com/emberian/trjitt/blob/main/docs/running-block-race.md)). We had measured 1.3 there.

The two single runs at the end of the table were in the memory group that the race had from round 2 on; those of the other engines were not ([`RULES.md`](../RULES.md#added)).
All ratios of the table are to Agave as we had set it before the race. With the best setting that we have found since then Agave needed 609.7 seconds and Fang, in turns with it, 88.2: 6.93 times as fast ([the first table](../README.md#result)). In the [second hour](../README.md#a-second-hour), where Emberdancer did not run, Fang was 5.19 times as fast as Agave with the best setting that we have found, and 5.71 times as fast as Agave as we had set it before the race.

## What each clock covers

Both programs compare every bank hash. What they do while the clock runs, read in both sources:

| part | Agave and Fang | Emberdancer |
|---|---|---|
| start and stop | first block handed over, last bank hash compared | the same |
| reading and unpacking the blocks | on the clock, by a thread that is up to 64 blocks ahead | on the clock, by the test program, which hands over up to 8 blocks at a time, the one in work and the next 7; it also cuts the blocks into the sets of shreds that its replay tile takes (the shreds themselves are not in the archive) |
| taking blocks and transactions apart | on | on |
| work on the next blocks before their turn | Agave: takes them apart. Fang: looks up to 64 blocks ahead for programs and certificates, and starts transactions of up to 3 of them | takes up to 7 of the next blocks apart and puts their transactions in order; checks and executes nothing of a block before the previous one has its bank hash |
| rules for entries and ticks, chain of hashes | on | on |
| signatures of the transactions | on; Agave: on the 4 threads beside its scheduler, Fang: on its 8 threads | on, on the execution tiles, up to 8 signatures at once |
| certificates of the closing part, vote rewards | on | on, on the execution tiles |
| loading, checking and compiling programs | on | on; the interpreter runs a program until a compiler tile has it ready |
| table of recent transactions, fee, execution, commit | on | on |
| hashes of the written accounts, bank hash against the closing part | on | on, compared twice (in its replay tile and in the test) |
| blocks become final | on, after each block | on, when a closing part brings the certificate |
| writing accounts to files, cleaning, shrinking | on, by a thread beside it | its database writes what its cache cannot hold |
| accounts at the start | in files, which are in memory | in the cache of its database, as far as they fit, as its author's own test has it; the rest in its file, which is in memory |
| memory for its tables | taken while it runs | taken before the clock, as a validator takes it when it starts |
| comparing the receipts with the chain | on processors of its own, outside of the 16 | by the test program, on one of the 16; a receipt means error, fee and units |
| signatures of shreds, Merkle proofs, repair, network, votes | not there | not there |

What this means for the comparison: two of these lines help Emberdancer. Its accounts lie in its cache and its memory is taken before the clock starts, as its author runs it. One line costs it something: its receipts are compared on one of the 16 hardware threads, not beside them.
With `--cached 0` its accounts come from a file in memory, as for the others, and with `--archive 0` its blocks lie unpacked in memory before the clock starts. On the first 64 slots of the open hour, with nothing compiled before, neither made a difference that can be seen: 1.00 times the time (0.96 to 1.08) and 1.00 (0.97 to 1.07), five rounds. The comparison with the receipts cost it between nothing and 3 % of its time there: medians of three runs with and without it, in turns, once with nothing compiled before and once with everything.

"Most memory" in the tables is for Agave and Fang the most that the process had. **For Emberdancer it is the size of the tables that our settings reserve before the clock, not what it uses.** Over the whole open hour, without that reservation, it used 15.9 GB of its tables, 18.2 GB with its processes.

The receipts are compared by error, place and code of the failed instruction, compute units and fee. Logs, return data and balances are not compared here, as Emberdancer's test does not hand them out; a wrong balance would show in the bank hash.

## The lines we added

[`measure.patch`](measure.patch) is for commit `516b26d57ffef7aec853733b0d5552920ce0d42e` of Emberdancer and changes 10 files, nearly all of it in the test itself:

- a clock that nobody corrects while it runs (`CLOCK_MONOTONIC_RAW`), and how long each kind of tile worked;
- the comparison with the receipts. For it the execution tile also hands on the units and the error of a transaction, whether it was executed on its own or in a chain on a recorded path (`fd_exec_fission`);
- blocks read from the archive while the clock runs, so that a window can be longer than the 512 blocks that the test keeps in memory;
- sizes of its tables, and the processor of each tile, as options;
- a list of the memory pages that an earlier run has used. They are taken before the clock starts, as a validator takes its memory when it starts;
- a check of its author that at least one transaction in 120 slots has run on a recorded path is a message now, not an error: in our blocks there may be none;
- one change to the `jit` tile: it opens the numbers 0 to 2 for files before it loads the compiler library, and closes them afterwards. Otherwise some versions of the library take these numbers for files of their own, which the tile then closes.

None of it changes a result.

## Settings

The settings are the defaults at the top of [`run.sh`](run.sh) and those for a whole hour under the word `hour`: eight execution tiles, three compiler tiles, and up to eight blocks at a time. With the tiles for replay and accounts and the test itself these are 14 processes, each on a hardware thread of its own, of the 16 that the others have too. Native code is made by trjitt `73c23df` in the mode `tiered`: the interpreter runs a program until its native code is there. The usual token instructions have C code of their own.

That is how its author runs it when nothing is compiled before. Six or ten execution tiles, five compiler tiles or 16 blocks at a time made no clear difference on the first 64 slots of the open hour (two rounds each).

Its README asks for GCC 14 or newer; ours is built with clang 18. On the first 64 slots of the open hour the same source built with GCC 13 needed 0.92 times the time with nothing compiled before (two runs each; runs of one and the same program differ by as much), and 1.06 times with everything compiled before (four runs each).

Kept paths, `--paths 1`, record what a program does and replay the record the next time. Its author's best times have them, with programs that were compiled before. Over the 200 slots on their page 18 % of the transactions ran on such a path; nearly all of the gain came from those of one market maker, they write. In our blocks there is next to nothing for them: in five rounds over the first 64 slots of the open hour between 0 and 112 of 18,252 transactions ran on one, and with them the test needed 1.05 times the time (1.00 to 1.12). Over the whole open hour it was 0.8 % of them, 35,724 of 4,630,946. So the race runs without them, and the single run with programs compiled before has them.

That single run is the one that its author would look at first: their validator can keep its native code on the disk, and then only its very first start begins with nothing.

On 23 December the author described on [a page of their own](https://github.com/emberian/trjitt/blob/main/docs/running-block-race.md) how they run such a race on several cores. The options there are those of our `run.sh`: `--execrp 8 --jit-tiles 3 --cached 1 --vm-mode tiered --token-fastpath 1 --paths 0`.

The compiler of trjitt comes with proofs in Lean about the code that it makes. We did not check them, and nothing here says anything about them.

The state that raced is commit `516b26d` of 22 December 2026. The next one, [`9646e4f`](https://github.com/emberian/emberdancer/commit/9646e4f05c6fa140eb94d81dc268f925fd209dfe), came out shortly before the race and is not in it. It changes one file, the one that finds the program of a kept path. The race runs without kept paths; the single run that has them could gain a little from it. We have not measured any newer state, such as `1513406`, with which its author repeated our first race. If you know a newer one or a better setting for this race, please tell us: the hour can be replayed again, and we would like to correct this page.

## Run it

You need a window from [`../data`](../data/README.md), the compiler library `libleansvm_jit.so` from [`../others/build.sh trjitt`](../others/README.md) (Lean, about an hour), make, clang, libzstd, 18 GB of memory (30 GB for a whole hour), and a kernel that allows an unprivileged `unshare`. `linux_clang_zen4` is for our processor;
`config/machine` in Emberdancer's source has others.

```sh
HOUR=$PWD/..                                            # in this folder
git clone https://github.com/emberian/emberdancer ../work/emberdancer && cd ../work/emberdancer
git checkout 516b26d57ffef7aec853733b0d5552920ce0d42e && git apply "$HOUR/emberdancer/measure.patch"
make -j"$(nproc)" MACHINE=linux_clang_zen4 build/linux/clang/zen4/VERSION/unit-test/test_replay_multitile      # VERSION: that of clang, for example 18.1.3
cd "$HOUR/emberdancer"
./convert.py ../windows/SLOT ../work/emberdancer ../work/ember-blocks        # our blocks and accounts in the form of its test
./run.sh ../work/emberdancer/build/linux/clang/zen4/VERSION/unit-test/test_replay_multitile ../work/ember-blocks ../windows/SLOT ../bin/libleansvm_jit.so --slots 64
```

For a whole hour, `run.sh` gets the word `hour` after the library, and no `--slots`: then its tables are as large as the race had them. If your Linux has a swap file, put `systemd-run --user --scope -p MemorySwapMax=0` before the command. Otherwise Linux may keep blocks that have been read already and write memory of Emberdancer into the swap file instead, which it then has to read back while its clock runs. That happened to us in round 1. With `--archive 0`, `convert.py` needs `--shreds`.

[`convert.py`](convert.py) and [`run.sh`](run.sh) say at their top what they write and which options there are. `run.sh` runs Emberdancer alone. In the race its runs took turns with those of Agave and Fang.
