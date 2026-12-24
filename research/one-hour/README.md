# One hour of Solana mainnet, replayed on one PC

> **Experimental.** Fang is a prototype in Rust, made of changes to Agave and solana-sbpf. It replays recorded blocks. It is not a validator. [`research/validator`](../validator) shows its crates inside Agave's validator, in a private cluster; they must not run on a public network.
> The machine code that its compiler makes for on-chain programs is read by a [checker that has a proof](../../fang) before it runs. Programs that are not worth this compiler run in the code of Agave's compiler, as in Agave.
> The Rust code around it is tested, not proved.

We replayed 16,384 consecutive slots of mainnet, 59 minutes and 15 seconds of the chain, with Agave 4.5.1, Fang and Emberdancer, on 16 of the 32 hardware threads of one desktop PC, and compared every bank hash and the result of every
transaction with the chain. Programs were not compiled beforehand: a run starts with the state before the first block and nothing else, and everything that it does from the first byte of the first block to the bank hash of the
last one is on the clock. The [rules](RULES.md), the code and the settings were frozen before anybody replayed these blocks. Until then only the programs that collect and check a window had read them. That is our word. What anybody can check: the [list of frozen programs, settings and rules](original/FREEZE.txt) was stamped in Bitcoin more than three hours before the first round that counts (`original/FREEZE.txt.ots`, for the program `ots` of OpenTimestamps; the first block has the time 09:35:11 UTC on 23 December 2026). The sentences for every outcome, also for one in which Fang loses or is wrong, were written before, too: [`OUTCOMES.md`](original/OUTCOMES.md).

This folder has the rules, the code, the tools that build the blocks from public archives, every run of the race, and what you need to do it again. For a first look this page and the rules are enough, about twenty minutes; each of the other pages is about one part.

A newer engine, which calls all proved functions of Fang, has replayed this hour after the race, in 80.8 seconds with its housekeeping: [its times](../../fang/library/README.md#times), beside the engine that raced and Agave in the same rounds. The rest of this page is about the race.

**You need not trust our replay program.** `agave-ledger-tool`, the unchanged program from a release of Agave, can replay the same blocks from the same accounts. With the first 128 slots of this hour it came to the same bank hashes: [`ledger/`](ledger/README.md).

## Result

**In three rounds by day, with the best setting for Agave that we have found, Fang needed 88.2 seconds for the whole hour and Agave 4.5.1 needed 609.7.** So Fang was 6.93 times as fast as Agave: the median of 3 rounds, the smallest 6.74, the largest 6.95.

|  | seconds for the hour | until everything was cleaned, too | times as fast as Agave with this setting | per block | most memory |
|---|---:|---:|---:|---:|---:|
| **Fang** | **88.2** | 88.8 | 6.93 (6.74 to 6.95) | 5.39 ms | 11.6 GB |
| Agave 4.5.1, 6 threads that spin up to 200 us before they sleep | 609.7 | 609.7 | 1 | 37.25 ms | 11.2 GB |

**In the race, with the rules and settings that were frozen before anybody replayed this hour, Fang needed 84.8 seconds for the same hour, Emberdancer needed 188.2 and Agave 4.5.1 needed 697.6.** So Fang was 8.23 times as fast as Agave as we had set it then: the median of 3 rounds, the smallest 8.20, the largest 8.24. In a second hour, with lighter blocks, which was opened after the race, Fang was 5.19 times as fast as Agave with the best setting, and 5.71 times as fast as Agave as we had set it before the race, one run each.

|  | seconds for the hour | until everything was cleaned, too | times as fast as Agave as we had set it then | per block | most memory |
|---|---:|---:|---:|---:|---:|
| **Fang** | **84.8** | 85.4 | 8.23 (8.20 to 8.24) | 5.18 ms | 11.6 GB |
| Emberdancer | 188.2 |  | 3.70 (3.60 to 3.70) | 11.50 ms | 26.5 GB, reserved |
| Agave 4.5.1 | 697.6 | 697.6 | 1 | 42.62 ms | 11.2 GB |

**Against Emberdancer** we ran three more rounds, in turns in the evening of 23 December: Fang was 2.18 times as fast as the version that raced (2.14 to 2.26), and 2.15 times as fast as a newer one, `96eff5e` of that day (2.13 to 2.19), which needed 188.9 seconds. In the race it had been 2.22 times (2.22 to 2.27). Started with the native code that an earlier run had kept on the disk, the newer one needed 172.8 seconds, in one run; Fang and Agave always started with none. [All of these runs](emberdancer/README.md#a-newer-emberdancer).

AMD Ryzen 9 7950X3D, Linux under Windows (WSL2). Everything on the clock ran on 16 of the PC's 32 hardware threads. Medians of the rounds; in brackets the smallest and the largest ratio within a round. The two tables are from different hours of the day, and Fang itself needed 88.2 seconds in the first and 84.8 in the second: so please do not divide a time of one table by a time of the other. Emberdancer stands only in the second, with its best series. Later runs of the same version took 189.1 to 203.5 seconds, and four more 203.8 to 213.5: beside three of them another program of ours searched through files; in the fourth the free memory of Linux was in small pieces, as by day. How much of the difference comes from that we do not know. [All of them](emberdancer/README.md#result). Every run over the raced hour was right: 16,367 bank hashes and 7,770,941 receipts in each. For Emberdancer a receipt means error, fee and units.
Two earlier rounds of the race do not count under the rules, because runs in them were disturbed: in one by a program on Windows, in the other because Linux wrote a part of Emberdancer's memory into the swap file. After that, and so after the freeze, all three contestants were put into a memory group that is never written to the swap file; [`RULES.md`](RULES.md#added) explains this departure from the rules.

[`results/`](results/README.md) has every run of the race and the time by step. Agave with other engines for programs ran once each: [`others/`](others/README.md#result). Emberdancer is a program of its own, in C, and ran in its own test. It is a research fork of Firedancer, and no number here is one of Firedancer itself. Its clock starts and stops at the same points, but does not cover quite the same work, and its memory is what our settings reserve for it, not what it uses: [`emberdancer/`](emberdancer/README.md#what-each-clock-covers).

### Agave with the best setting that we have found

Before the race none of the settings that we tried was clearly better for Agave ([which ones](replay/README.md#its-settings)). After the race we found one: with threads that spin for a while before they sleep, Agave is faster. A thread that has to wait looks for up to 200 microseconds whether it still has to, and only then goes to sleep. A small library before the C library does that, [`replay/spin.c`](replay/spin.c); the program of Agave is the one that raced. Agave hands every transaction from one thread to another and back. In the race a thread was put on a processor 14.0 million times during the hour, with this setting 4.5 million times (with Fang 0.4 million). How much the setting brings on a machine without Windows we have not measured.

We tried this on the first slots of the raced hour ([what we tried](results/README.md#controls)), and then over the whole hour with 4, 6 and 8 threads that run transactions: 632.0, 609.2 and 613.9 seconds, one run each. The fastest of them, with 6, ran two more times, in turns with Fang as it had raced: the first table above.

The setting was chosen on this very hour, which can only help Agave. The spinning counts as work: Agave kept 6.3 hardware threads busy this way, and 3.7 in the race. Fang ran without this library, as it had raced ([with it](results/README.md#controls)). The single runs of the other engines were without this library. [How to repeat it](replay/README.md#agave-with-threads-that-spin).

If you know a better setting for one of these engines, please tell us: the hour can be replayed again, and we would like to correct this page.

## What was replayed

| | the raced hour |
|---|---:|
| slots | 484398597 to 484414980, epoch 1121 |
| time of the blocks (UTC) | 22 December 2026, 00:22:02 to 01:21:17 |
| blocks, skipped slots | 16,367, 17 |
| transactions | 7,770,941 |
| of them failed on the chain, and have to fail here in the same way | 3,025,274 |
| compute units | 312,024,223,809 |
| accounts that exist before the first block | 935,748, 2.1 GB |

The raced hour was a busy one: 474 transactions per slot. The 24 hours from the start of the open hour (below) to the start of the second one have 375 on average (by the counts of transactions in the two snapshots), the second hour 332 and the open one 283. That matters, because the distance between Agave and Fang grows with what a block has to compute ([block by block](results/README.md#block-by-block)). No block was full: they have 19 million compute units on average and 47 million at most, of the 100 million that a block may have.

An earlier hour, after slot 484198446 (4,630,946 transactions), was open while the engine was built. It was used to find mistakes and slow places. Before the race Agave, Fang and Emberdancer replayed all of it twice with the programs and settings that raced, once without a clock and once in the rehearsal that the rules ask for: every bank hash and every receipt was right. The settings of all contestants were chosen on its first 64 slots and on 16 older blocks, but for one. In that hour a large program is uploaded in small pieces, and the memory allocator gave the memory of every old copy of its account back to Linux at once. [A setting of the allocator](replay/README.md#its-settings) ends that. Every contestant that uses this allocator has the setting; Fang gains by it, Agave hardly.
[`data/`](data/README.md) describes the hours
and says how to build them again.

## A second hour

The rules say that a second hour, which nobody had replayed either, is opened after the race, whatever came out of it: 16,384 slots after slot 484598649, 59 minutes and 15 seconds. Agave and Fang replayed it once each, with the same frozen programs, directly after the race. About five hours later Agave ran over it with the better setting, and Fang once more beside it.

**With the best setting for Agave that we have found, Fang needed 70.9 seconds for this hour and Agave 4.5.1 needed 368.3.** So Fang was 5.19 times as fast as Agave: one run each. The housekeeping of Fang ended 2.3 % later than its last bank hash here, so these are the times until everything was done. The rules ask for that in the race, from 1 % on; about this hour they say nothing, and we do the same. Three earlier runs of Fang beside this run of Agave count as disturbed, because too little memory was free: only 23.9 to 24.8 GB could be made free before the start, and the [rules](RULES.md#disturbed) ask for 25. They were right, too, and needed 71.4, 72.8 and 72.2 seconds; by them Fang would be 5.05 to 5.15 times as fast.

|  | seconds for the hour | until everything was cleaned, too | times as fast as Agave with this setting | per block | most memory |
|---|---:|---:|---:|---:|---:|
| **Fang** | 69.3 | **70.9** | 5.19 | 4.33 ms | 14.4 GB |
| Agave 4.5.1, 6 threads that spin up to 200 us before they sleep | 368.3 | 368.3 | 1 | 22.48 ms | 11.0 GB |

**In the run that the rules ask for, Fang needed 70.2 seconds for the same hour and Agave 4.5.1 needed 401.2.** So Fang was 5.71 times as fast as Agave as we had set it before the race: one run each. Here, too, it is the time until everything was done.

|  | seconds for the hour | until everything was cleaned, too | times as fast as Agave as we had set it before the race | per block | most memory |
|---|---:|---:|---:|---:|---:|
| **Fang** | 68.7 | **70.2** | 5.71 | 4.29 ms | 14.5 GB |
| Agave 4.5.1 | 401.2 | 401.2 | 1 | 24.50 ms | 11.2 GB |

## What is on the clock

The clock starts when the first block is handed over and stops when the bank hash of the last one has been compared. A second clock stops when the housekeeping after it is done, too, and stands in the table; if it stops more than 1 % later for Fang, it is the one that counts. In the raced hour it was 0.7 %, so the first clock counts; by the second one Fang would be 8.17 times as fast as Agave. Agave and Fang run in the same program, [`replay/`](replay/README.md). They differ in the crates that it
is built with and in the way in which they spread the transactions over the cores. Emberdancer runs in its own test, on the same 16 hardware threads; [what its clock covers](emberdancer/README.md#what-each-clock-covers) is listed on its page.

| on the clock, for Agave and for Fang | not on the clock |
|---|---|
| reading the blocks from the disk, unpacking them, taking them apart | loading the state before the first block: the bank, and the accounts that this hour uses |
| every check that Agave's replay makes on the entries and markers of a block: order, ticks, chain of hashes, limits of size and cost | comparing receipts with the chain: threads of their own on other processors |
| signatures, address lookups, age of the blockhash, duplicates, fees | |
| loading, verifying and compiling programs. For Fang also: checking the machine code | |
| execution, commit | |
| the footer: BLS certificates, vote rewards, clock | |
| hashing the written accounts, freezing, the bank hash and its comparison with the footer | |
| making blocks final, flushing accounts into files, cleaning, freeing memory | |

**Not part of this at all:** network, shreds and their signatures, votes and consensus, block production, snapshots, history for RPC. The block id is computed from the shreds; the archive does not hold them, so the ids come from
the archive too, and each is checked against the next block.

## How a run is judged

After every block the bank hash must be the one that the leader wrote into the footer. Besides, each transaction has a receipt: error, fee, balance of the payer, compute units, log, inner instructions, return data, addresses from lookup tables.
All of them are compared with the archive, by threads of their own on other processors; how often the replay had to wait for them is in every line of the results. Emberdancer hands out less: its receipts are compared by error, units and fee, on one of its 16 hardware threads. One difference anywhere, one receipt too few, or a program that does not end well, and the run counts as not right. A contestant with such a run gets no time in the table.

What this cannot see: an account that is hashed rightly and then gets lost on its way into the store is noticed only if a later transaction of the hour uses it. A [comparison of the whole store](replay/README.md#two-controls) finds that, too. We ran it for Agave and for Fang over short windows, up to 192 slots, and for Fang over the whole open hour, too. Nothing was lost.

Does the judge notice mistakes? [`replay/errors.py`](replay/README.md#planted-errors) plants 27 of them, one at a time: in a signature, in the chain of hashes, in a certificate, in one lamport of one account, in every
field of a receipt.

## What it does not show

- **Not all of the distance is less work.** 8.23 has two parts. Without the judge Agave needed 2,560 seconds of processor time and Fang 774, so Agave needed 3.30 times as much. And Fang kept 9.1 of the 16 hardware threads busy on average, Agave 3.7: 2.48 times as many. Some of that is work on the next blocks (see below), and up to about 60 of Fang's 774 seconds are threads that look for work in a loop. Of Agave's 8 threads for transactions 2.3 were at work on average, and more of them did not help ([what we tried](replay/README.md#its-settings)).
- **It is not a validator that catches up.** It is the replay part of one. What stands above under "not part of this" also takes time in a validator, partly on the same cores. And the chain took 59 minutes and 15 seconds for these blocks, where Agave needed 10 to 12 minutes here: nothing on this page says that a validator with Agave is too slow.
- **Only the accounts of the hour are there**, not the whole state of the chain. The index and the account files are therefore small, and the files fit into memory. That is not neutral for the ratio: what the whole state would add to a block, it would probably add for every contestant, and Fang has the shortest blocks. One millisecond more per block for both would turn 6.93 into 5.98 and 8.23 into 7.06. How much it would be we have not measured.
- **No border of an epoch** lies in any of these hours. At such a border a validator computes rewards and new stakes; nothing here says how long that takes or whether Fang is right there.
- **It is one machine, and three hours out of 25** (21 and 22 December 2026). Other hours have other programs. Other hardware gives other numbers. Fang uses AVX-512 where it finds it.
- **The machine is a virtual one.** Linux runs under Windows here, and Windows decides which 16 of the 32 hardware threads work at any moment; they are not eight whole cores. This adds noise, so they ran in turns. It may also cost the contestants differently: in the raced hour a thread was put on a processor 14 million times with Agave and 0.4 million times with Fang. On a machine without Windows the distances can be different; nobody has measured that.
- **The proof has an edge.** It is about the machine code that Fang's own compiler makes: what the checker accepts does what the bytecode says. In the raced hour 830 to 836 of 1,527 to 1,544 programs got it, depending on the round, and it ran 98.8 % of all instructions that on-chain programs executed; the code of Agave's compiler ran 0.9 %, the interpreter 0.3 %. System calls, loading, commit, the threads and the bookkeeping between blocks are Rust, and
  have tests only. [What nobody proves](../../fang/checker/README.md#what-nobody-proves) has the exact list for the checker.
- **Fang has [known faults](engine/README.md#known-faults).** One was found after the race: a block with two footers ends the program, where Agave refuses the block. No block of the three hours is of this kind, and nothing wrong is accepted that way.
- **It is another measurement than the [first race](../block-race).** There one core ran the transactions of 128 blocks, all programs were compiled before the clock, and Fang was 4.38 times as fast as Agave. Here everything is on the clock, and on several cores.
- **Firedancer itself is not here**, and no version of Agave after 4.5.1. We have not measured them.
- **Fang leaves out a protection.** Agave hides constants and inserts random no-ops in the code that it compiles; Fang does neither.
- **The receipts are compared by hashes** where they are long: the first 8 bytes of a SHA-256 for log, inner instructions, return data and addresses. The archive cuts logs at 10,000 bytes, as Agave does.
- **The blocks lie ready.** All contestants read the next blocks ahead and take them apart, Agave and Fang up to 64 of them, Emberdancer up to 7. Fang does more with them: it starts their transactions early, prepares their programs and checks their certificates in advance. Agave and Emberdancer check and run nothing of a block until the previous one is finished.
  At the tip of the chain a block arrives piece by piece and there is no next one, so this part of the advantage is not there, neither over Agave nor over Emberdancer. We measured without it after the race, over the raced hour: every block was read only when the previous one was finished, but then as a whole, not piece by piece. Fang needed 110.5 seconds then (the median of 3 runs), and Agave with the best setting 616.2 (one run). So Fang was 5.57 times as fast as Agave there (5.38 to 5.64 with each of its runs). Emberdancer, which takes the next blocks apart but runs nothing of them, needed 188.2 seconds in the race. On the open hour, with Agave as we had set it before the race, it was 4.18 times one block at a time, one run each; over its first 1,000 slots 3.44 times (3.24 to 3.47), and with the next blocks ready 4.42 times (4.40 to 4.45) until everything was cleaned, 4.76 times until the last bank hash ([controls](results/README.md#controls)).

## Do it yourself

You need Linux on x86-64, 18 hardware threads or more (16 for the replay, the others for the judge), 32 GB of memory (the whole hour took Agave and Fang up to 15 GB here, and up to 3 GB more for its account files if they lie in memory), 40 GB on the disk, Rust 1.100.1 and Python 3. [`setup.sh`](setup.sh) names the rest, [`data/`](data/README.md) what its scripts need.

```sh
./setup.sh                                              # 1. the tools for the data, and stock Agave: about 14 minutes here, with 5 jobs and other programs beside it
./setup.sh fang                                         # 2. Fang: about 7 minutes here, with 4 jobs, when Rattle and the checker are built already.
                                                        #    Needs Rattle next to this repository; the first time is long (fang/README.md, "Check it yourself")
                                                        #    `./setup.sh others` makes the other engines, all but trjitt-newest (`others/build.sh trjitt-newest`)
                                                        #    and lean-svm-jit (its setup is not here), and `./setup.sh ledger` the folder for Agave's own program
data/hour.py SNAPSHOT 16384 windows/SLOT                # 3. the hour after a public snapshot: about 95 minutes here, 85 of them for one pass over a snapshot of 127 GB
replay/race.py windows/SLOT --rounds=1                  # 4. Agave and Fang once each. Without --rounds=1: five rounds. Other contestants: write their names after the folder,
                                                        #    for example `agave-spin fang`: Agave with the best setting that we have found
results/table.py results/mine.jsonl                     # 5. the table
replay/errors.py windows/SLOT agave fang                # 6. plants errors and says whether they were found
```

Start with something small: `16384` can be `192`, and `--slots=64` replays the first 64 slots only. Give such a trial a file of its own, `--out=results/try.jsonl`: one file holds runs of the same blocks only.
The raced hour itself you can load as a finished window, 2.4 GB: `data/download.sh`. Its snapshot stays on the public server for some days only: [Can I get the same hour?](data/README.md#can-i-get-the-same-hour)

**What we tested of this.** On one PC, with the software above and from crates that cargo had already. In a fresh clone of this repository from GitHub, with empty folders and without a network, `setup.sh` built the tools and Agave, Fang (with Bazel itself; Rattle, its library and the file `MODULE.bazel.lock` were there from an earlier build) and `ledger`, and `others/build.sh` built `fang-compiler`. Git ignores that file. Without it Bazel asks its registry once, so in a fresh clone Fang and `fang-compiler` need a network. Agave and Fang replayed the first 64 slots of the open hour there, and each of them found all 27 planted errors. The other engines were built with the same scripts in an earlier copy of this folder. There each of the six replay programs replayed five short windows of 16 to 192 blocks, one with skipped slots, one with skipped slots and empty blocks, one of made-up blocks; every bank hash and every receipt was right. Agave and Fang refused 100 of 100 [wrong blocks](replay/README.md#wrong-blocks). `agave-ledger-tool` replayed the folder that `ledger` makes. `data/hour.py` built forty slots from nothing; the archive was replaced by files on our disk, and every second request failed on purpose. The hours themselves were collected with the same code before it was moved here, and the race was run by [other scripts](original/README.md). The [two controls](replay/README.md#two-controls) were built from this folder, too, and tried on three short windows; the rows on these pages are from the program of the race with the same changes.

## What is here

| | |
|---|---|
| [`RULES.md`](RULES.md) | the rules, frozen before the race; what came later stands under "Added" |
| [`setup.sh`](setup.sh) | builds everything |
| [`data/`](data/README.md) | builds an hour from public archives, and checks it |
| [`replay/`](replay/README.md) | the replay program that all contestants but Emberdancer share, its judge, the planted errors, and the script that runs a race |
| [`ledger/`](ledger/README.md) | the same blocks as a ledger folder for `agave-ledger-tool`, Agave's own program |
| [`engine/`](engine/README.md) | Fang on several cores: a patch on [`fang/engine`](../../fang/engine), and the few files that connect it to the replay program |
| [`others/`](others/README.md) | Agave with other engines for programs: solana-sbpf 0.32.0, trjitt, and Fang's compiler alone |
| [`emberdancer/`](emberdancer/README.md) | Emberdancer on the same blocks, in its own test |
| [`results/`](results/README.md) | every run of the race, the controls, the [single runs](others/README.md#result), and the tables made from them |
| [`original/`](original/README.md) | the scripts that ran the race on our PC, for reading |

## Licence

Our files are under Apache-2.0, like this repository. The patches in `engine/` and `others/` change crates of Agave and solana-sbpf and the crate that trjitt ships for Agave, the two in `emberdancer/` change Emberdancer, and `ledger/rocksdb.patch` the crate rocksdb (all Apache-2.0). No source file of anybody else is copied here; `setup.sh` fetches the published crates, and for the other engines their public repositories.
The blocks are public data of the Solana network.
