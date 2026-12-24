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

Emberdancer also ran eight times by day, behind the [rounds with the better setting for Agave](../README.md#result). It needed 203.5, 201.2, 198.5, 213.5, 203.8, 199.4 and 191.3 seconds, and 212.0 in a run that counts as disturbed. The memory of our PC was not in the same state as in the race. Emberdancer asks for pages of 2 MB, and by day the free memory of this Linux was split into smaller pieces: in each undisturbed run 946 to 1,258 of these wishes were answered with small pages (in the rounds of the race that count 19 to 68), and 3,915 to 5,160 times a thread had to wait while Linux made memory free or put pieces together (there 186 to 383). Beside the three slowest runs, 213.5, 212.0 and 203.8, another program of ours searched through files: what ran beside them used 0.4 to 0.7 of a processor, in the race 0.1. How much of the difference comes from that we do not know: the shortest of these runs had to wait as often as the others. In the evening the same program with the same settings needed 207.8 seconds with 5,289 such waits, and 189.1 with none right after Linux had been started afresh. For this version of Emberdancer we take its better time, the one of the race: 188.2 seconds; Fang was 2.22 times as fast there (2.22 to 2.27 within the rounds). In [three rounds in the evening](../emberdancer/README.md#a-newer-emberdancer) it needed 190.2 seconds and Fang 86.7, and Fang was 2.18 times as fast (2.14 to 2.26). The smaller one of the two ratios is the one that counts for us.

Fang starts on the next blocks before their turn, Emberdancer runs nothing before it. How much of Fang's lead that is: with one block at a time Fang needed 110.5 seconds for the raced hour (the median of 3 runs, by day), and 88.2 in the rounds of the same day in which the next blocks were ready ([control](../results/README.md#controls)). Emberdancer needed 188.2 in the race.

On 23 December the author repeated our [first race](../../block-race), 128 blocks on one core with everything compiled before, on another PC, with two newer versions of Emberdancer and the Fang that had raced ([their page](https://github.com/emberian/trjitt/blob/main/docs/running-block-race.md)). With Emberdancer `1513406` Fang was 1.10 times as fast as Emberdancer (1.10 to 1.14) and 4.6 times as fast as Agave. With `96eff5e`, whose native code is laid out by what ran in the blocks before, the two are level: after it had replayed the same blocks once, as in our race, Emberdancer was 1.02 times as fast as Fang (1.00 to 1.04); on its first replay Fang was 1.04 times as fast. We had measured 1.3 with an older Emberdancer. All of this is the Fang of that race, on one core; the one of this page is a newer one for several cores.

The two single runs at the end of the table were in the memory group that the race had from round 2 on; those of the other engines were not ([`RULES.md`](../RULES.md#added)).
All ratios of the table are to Agave as we had set it before the race. With the best setting that we have found since then Agave needed 609.7 seconds and Fang, in turns with it, 88.2: 6.93 times as fast ([the first table](../README.md#result)). In the [second hour](../README.md#a-second-hour), where Emberdancer did not run, Fang was 5.19 times as fast as Agave with the best setting that we have found, and 5.71 times as fast as Agave as we had set it before the race.

## A newer Emberdancer

We also ran a newer version, commit `96eff5e` of 23 December with trjitt `9978fbf`, in the evening of that day: over the raced hour, with the settings and in the memory group of the race, three rounds in turns with the Emberdancer and the Fang that had raced. Every bank hash and every receipt was right in all 13 runs.

**Fang was 2.18 times as fast as the Emberdancer that raced (2.14 to 2.26) and 2.15 times as fast as the newer one (2.13 to 2.19).** With nothing compiled before the clock, the two versions of Emberdancer are level over this hour.

| | programs compiled before the clock | seconds for the hour, every run | median | Fang was .. times as fast |
|---|---|---|---:|---:|
| **Fang as it raced** | no | 86.7, 88.9, 86.0 | 86.7 |  |
| Emberdancer `96eff5e` with kept paths | yes | 172.8 |  |  |
| Emberdancer `96eff5e` | yes | 179.5 |  |  |
| Emberdancer `96eff5e` | no | 186.9, 189.4, 188.9 | 188.9 | 2.15 (2.13 to 2.19) |
| Emberdancer `96eff5e` with kept paths | no | 189.4 |  |  |
| Emberdancer `516b26d`, as it raced | no | 189.1, 190.2, 194.4 | 190.2 | 2.18 (2.14 to 2.26) |
| Emberdancer `516b26d`, as it raced, right before Linux was started afresh | no | 207.8 |  |  |

The ratios are medians within the three rounds, in brackets the smallest and the largest. A row with one time is a single run. Where programs were compiled before the clock, Emberdancer started with native code that earlier runs had kept on the disk, one run before the row with kept paths and two before the other row. So nearly all of it was ready when the clock started: 140 and 110 times a program was compiled on the clock then, in the other runs of this version 2,546 to 2,548 times. For Fang and in all other rows nothing was compiled before, so please do not hold these two times against Fang's. Kept paths (its author's pages now say synthesized traces) are on in the example of its README and off on [their page about such a race](https://github.com/emberian/trjitt/blob/main/docs/running-block-race.md).

**Which numbers we take from this** was agreed before the first of these runs. The newer version stands in this table whatever comes out, and the [main page](../README.md#result) names its time as Emberdancer's if it is below the 188.2 seconds of the race; it was not. For the version that raced the smaller ratio counts, this one or the 2.22 of the race. About the ratio to the newer version nothing had been agreed. We name it as well, because it is the smallest of the three.

**The memory.** Emberdancer asks for pages of 2 MB. So before each of its runs, and only there, Linux was told to put its free memory together into large pieces. At first that was not enough, because the free memory of this Linux was split up as it had been by day: the first run of this series needed 207.8 seconds. In it 1,280 wishes for large pages were answered with small ones, and 5,289 times a thread had to wait while Linux made memory free or put pieces together. So we started Linux afresh and began again with the first round; that run counts nowhere. The newer version had just begun its first run then. We broke it off after half a minute, so it has no time; its first 1,024 blocks had taken 22.5 seconds, in the three rounds it was 20.9 to 21.3. After the new start the version that raced needed 189.1 seconds with the same settings. In all runs of Emberdancer after the new start it was 0 to 105 small pages and 0 to 666 waits (in the rounds of the race that count 19 to 68 and 186 to 383).

**What is new in it**, as we read the source. This version is five commits newer than the one that raced, and its trjitt is newer, too (`9978fbf` instead of `73c23df`). As long as a program is new, one call in 64 goes through the interpreter, which notes the way that it takes; after some 2,000 calls the program is compiled once more, with its code laid out by what ran, and a second time when 128 calls have been noted. Native code now looks up in a small table which part of a program's memory an address belongs to, and searches only if that was wrong. And trjitt now checks the code of every program while it compiles it. The processes that compile worked for 349 seconds in the newer version and for 204 in the other (medians of the three rounds). Its author's test, the settings and our lines are the same. The program that we built has the SHA-256 `5824a544f17afa27984dfc4d912b5e589830d160681e2cbcbf7ed4aabdddbf4e`, its library `76252318231a3cd963e2549e5606a3a8abb707863f9be43a628b780d238c968d`. Before it ran on the clock it had replayed the whole open hour: 16,384 bank hashes and 4,630,946 receipts, none different. There it compiled 2,501 times, and 213 times more for a new order of the code.

It was the last version for which its author had published measurements when we ran it. Four more commits came out while our runs were going on (up to `96b39b8`); two of them take away work around every call of a program. We have not measured them.

The rows are in [`results/controls/`](../results/README.md#controls), `newer-emberdancer`; `at` says when a run ended.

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

None of it changes a result. [`measure-96eff5e.patch`](measure-96eff5e.patch) has the same lines for the [newer version](#a-newer-emberdancer) and one more in the report: how often a program was compiled again in a new order. With this version we also looked what our lines cost: its author's test without any of them and the test with them, in turns over the first 192 blocks of the open hour. With nothing compiled before, ours took 1.01 times as long (6 rounds, 0.99 to 1.02), and also 1.01 times when it read the blocks from the archive and compared the receipts on the clock, as in the race (0.97 to 1.03). With kept native code it was 1.00 times (15 rounds, 0.88 to 1.15), and 1.03 times as in the race (10 rounds, 0.93 to 1.11).

## Settings

The settings are the defaults at the top of [`run.sh`](run.sh) and those for a whole hour under the word `hour`: eight execution tiles, three compiler tiles, and up to eight blocks at a time. With the tiles for replay and accounts and the test itself these are 14 processes, each on a hardware thread of its own, of the 16 that the others have too. Native code is made by trjitt `73c23df` in the mode `tiered`: the interpreter runs a program until its native code is there. The usual token instructions have C code of their own.

That is how its author runs it when nothing is compiled before. Six or ten execution tiles, five compiler tiles or 16 blocks at a time made no clear difference on the first 64 slots of the open hour (two rounds each).

Its README asks for GCC 14 or newer; ours is built with clang 18. On the first 64 slots of the open hour the same source built with GCC 13 needed 0.92 times the time with nothing compiled before (two runs each; runs of one and the same program differ by as much), and 1.06 times with everything compiled before (four runs each).

Kept paths, `--paths 1`, record what a program does and replay the record the next time. Its author's best times have them, with programs that were compiled before. Over the 200 slots on their page 18 % of the transactions ran on such a path; nearly all of the gain came from those of one market maker, they write. In our blocks there is next to nothing for them: in five rounds over the first 64 slots of the open hour between 0 and 112 of 18,252 transactions ran on one, and with them the test needed 1.05 times the time (1.00 to 1.12). Over the whole open hour it was 0.8 % of them, 35,724 of 4,630,946. So the race runs without them, and the single run with programs compiled before has them.

That single run is the one that its author would look at first: their validator can keep its native code on the disk, and then only its very first start begins with nothing. With the [newer version](#a-newer-emberdancer) such a run took 172.8 seconds.

On 23 December the author described on [a page of their own](https://github.com/emberian/trjitt/blob/main/docs/running-block-race.md) how they run such a race on several cores. The options there are those of our `run.sh`: `--execrp 8 --jit-tiles 3 --cached 1 --vm-mode tiered --token-fastpath 1 --paths 0`. Their command also keeps the native code on the disk (`--jit-store`), and they time the second run. In our race nothing was compiled before the clock, for anybody, so its runs start without; the runs that start with kept native code are the single ones in the two tables above.

The compiler of trjitt comes with proofs in Lean about the code that it makes. The libraries that ran were built without working through them. For the [newer version](#a-newer-emberdancer) we built the library a second time with them: Lean accepted the 231 modules that it is made of, and this library makes the same machine code as the one that ran, byte for byte, for 284 programs of mainnet. The theorems about the whole compiler lie in other modules. We did not check those, and nothing here says anything about them.

The state that raced is commit `516b26d` of 22 December 2026. The program that we built from it with [our lines](#the-lines-we-added) has the SHA-256 `f2eb94a1512dd2bc9b9a042651427aa44ea849439d3381916bca1ca438fb14de`; it stands in every row of its runs and in [`FREEZE.txt`](../original/FREEZE.txt). The next one, [`9646e4f`](https://github.com/emberian/emberdancer/commit/9646e4f05c6fa140eb94d81dc268f925fd209dfe), came out shortly before the race and is not in it. It changes one file, the one that finds the program of a kept path. The race runs without kept paths; the single run that has them could gain a little from it. Newer versions have come out since, among them `1513406` and `96eff5e`, with which its author repeated our first race. We ran the second of them over this hour: [above](#a-newer-emberdancer). If you know a better setting for this race, please tell us: the hour can be replayed again, and we would like to correct this page.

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

For the [newer version](#a-newer-emberdancer) check out `96eff5e2c8555494dcec73f627f54fa8672f4bf7`, apply `measure-96eff5e.patch`, and build the library from trjitt `9978fbf3a434a46354ad14ea2fafa63073fcf0a9` as its README says, with Lean 4.37.0-rc2. `convert.py`, `run.sh` and the converted blocks are the same for both. Program and library belong together: never mix those of the two versions.

[`convert.py`](convert.py) and [`run.sh`](run.sh) say at their top what they write and which options there are. `run.sh` runs Emberdancer alone. In the race its runs took turns with those of Agave and Fang.
