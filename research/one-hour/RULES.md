# One hour of Solana mainnet: the rules of the race

Written 23 December 2026, 00:55 (UTC-6), changed until the freeze, whose time the public time stamp of `FREEZE.txt` shows. The hour that is raced (window B) is closed: its folder cannot be read. Nobody has replayed it or timed anything on it. Before it was closed two programs checked that its data is whole (every signature, chain of hashes and check sum, the first balances against the snapshot, 24 random blocks against the archive). Known from that are its size, its skipped slots and, to one of us, its number of transactions, which is written nowhere.
After the freeze nothing above the line "Added" changes.

## The question
How long does the replay of 16,384 consecutive slots take on 16 of the PC's 32 hardware threads (AMD Ryzen 9 7950X3D, Linux under Windows), starting with the accounts before the first block and with nothing compiled, if every bank hash and the result of every transaction have to be those of the chain?

## The hours
| window | the slots behind | use |
|---|---|---|
| old16, D1 | 483398301 (16 blocks), 484198446 (64 blocks, the start of A) | the settings of all contestants were chosen by times of these blocks |
| A | 484198446, epoch 1120 | open while Fang was built: mistakes, memory, slow places, rehearsal. No setting was chosen by a time of it, with one exception: a setting of the allocator (`dirty_decay_ms:-1,muzzy_decay_ms:-1`; without it every write into an account of more than 7.3 MB costs a round trip to the kernel). Every contestant that uses this allocator has it; Fang gains by it, Agave hardly. A setting that makes only Agave or Emberdancer faster there is taken |
| **B** | **484398596, epoch 1121** | **the race.** SHA-256 of its `SHA256SUMS`: `e172f4854a787c2c40ddfd83c8576271976b669fcc3a991a170a8739df17e4ed` |
| C | 484598649, epoch 1121 | closed, too: `814f52a5515418bc557ceab044a0d10871a85cc01843e373838cf7d5217e359c`. See "Window C" |

B was chosen on 22 December, 19:08, before anything of it was read, by this rule: a public snapshot that was still on the server, later than A, the whole hour in one epoch, its blocks in the public archive, another time of the day than A. Two snapshots were left; the other one, C, has the time of the day of A. What is known about B comes from the list of its slots: about twice the bytes of A, 17 slots skipped. It was complete at 22:13. Its folder has been locked since 22:18, but for the minutes from 22:37 to 22:55, when its files were copied to a second disk and the sums compared. The settings of Fang were fixed on 23 December at 01:49, its raced program was built at 02:14. The engine in it is the one of 00:27; what changed after that is the order of two locks in the program around the engine, which Agave and Fang share: tests with two and three threads had stood still. It changes no result and no setting.
"One hour" is never said without the minutes between the time stamps of the first and the last block (A: 59 minutes, 3,550 s). No epoch ends in A or B.

## The contestants
| | program (SHA-256) | settings | how they were found |
|---|---|---|---|
| Agave 4.5.1 | `stock`, its published crates, unchanged: `3adcd5cfc48100a25d8430faea7ac103c30acefec467e1e6fe2d8761efdb8f9b` | 8 threads for transactions, 4 for signatures and chains of hashes, allocator with pages of 2 MB that keeps freed memory | nothing was faster on D1 by more than the noise. With compiled programs (3 rounds each): 6, 10, 12, 16 threads; 2, 8, 16 for signatures; small pages; pages of 2 MB for its own code; built for newer processors; whole blocks at once; its threads pinned to cores in three ways. With nothing compiled (3 or 5 rounds): 6, 10, 12, 16 threads; 1, 2, 8 for signatures |
| Fang | `f7`, the code in `engine/`: `10abcb2b5674f71079d722d16b8fb3ffa948aebde5986e990a8cd223146d884e` | 8 threads, 2 helpers for new programs, checker always on (`RS_CHECKED=2`), the same allocator setting | on D1: 9, 10 and 12 threads were not faster with compiled programs (3 rounds; with nothing compiled they needed 4 to 9 % less time, 2 rounds); vote rewards are not computed ahead (`RSX_VOTES=59`), because that was slower (5 rounds) |
| Emberdancer | its test `test_replay_multitile`, 516b26d with trjitt 73c23df: `f2eb94a1512dd2bc9b9a042651427aa44ea849439d3381916bca1ca438fb14de` | 8 execution tiles, 3 compiler tiles, up to 8 blocks handed over at a time, pages of 2 MB, blocks read and unpacked on the clock; without kept paths, because in A only 0.77 of 100 transactions could use one (the limit of 1 in 100 was written down before the count) | as its author runs it; on D1 6 or 10 execution tiles, 5 compiler tiles and 16 blocks at a time made no difference beyond 5 % |

One run each, in a table of its own, without an interval:
| | program (SHA-256) |
|---|---|
| Agave with solana-sbpf 0.32.0 | `d9da3884e8b14bf6472ad95cb0f2cb2c2484955c08596904c42e937d57467169` |
| Agave with lean-svm-jit | `ca587151a1e4db63b9e76a00e364ff9573bb1732d2727371933987e0a4dad1a9` |
| Agave with trjitt 73c23df, in the two ways that its author advises for blocks, `lazy` and `tiered` (two runs) | `616ee810c19d52691bc00deaa9445d666392b9588b47b19f076321c61c964f17` |
| Agave with only the compiler of Fang and its checker | `3882d6b7b6c8aac13ac4eb589132e70a0e302ed5d809839fa48e2e498a515efe` |
| Emberdancer with kept paths: once with nothing compiled, once, as its author likes it best, with all programs compiled before the clock (two runs) | the program of the race |

They come behind the rounds, and before them each engine runs over all of A without a clock. Who is not right over all of A does not run on B and is named with the reason. No contestant gets a file made from recorded blocks, except in rows that say so.

## The clock
It starts when the first block is handed over and stops when the bank hash of the last one has been compared (`ms`). A second one stops when the housekeeping behind it is done, too (`ms_until_all_is_cleaned`); both stand in the table. If the second is more than 1 % later for Fang in the median round, all times and ratios of Agave and Fang are those of the second. All times are true milliseconds (`CLOCK_MONOTONIC_RAW`).

## The runs
- Three rounds: Agave, Fang, Emberdancer; Emberdancer, Fang, Agave; Fang, Emberdancer, Agave. Behind them, in this order or the other: window C, the single runs. No round is added or left out because of a time.
- Every run is a new process on processors 0 to 15, with the same blocks from the disk (not in memory), the same accounts, its account files in an empty folder on the disk, all free memory of the PC. Only the comparison of the results runs elsewhere (28 to 31); Emberdancer does it on one of its own 16, which cost it between nothing and 3 % of its time on D1. All other work on the PC rests.
- A run is ended after 3,600 seconds, if the memory of the PC is used up (less than 2.5 GB left), or if the contestant has needed less than a tenth of a processor over two minutes, because then it stands still. It may also be ended by hand if no block has been finished for five minutes; the page then says how that was seen. All of these are runs that did not finish: they count as wrong, not as disturbed, and are not repeated.
- Every run is published with its line: also the disturbed, the wrong and the ended ones.

## Disturbed
Decided by the recorder that runs beside every contestant, for all of them with the same limits. The time of a run is not looked at. Disturbed is a run in which one of these was exceeded:
other programs of this Linux on processors 0 to 15: 0.30 of a processor on average, 1.0 in the worst second; on all processors: 0.75 on average | Windows itself: 4.0 of 32 on average | virtual processors ready but without a real one: 0.25 on average | clock frequency for ten seconds in a row 5 % below the median of the run | 50 MB read back from the swap file | less memory when the clock starts than 5 times the first accounts and 2 GB, 25 GB at most | less than 25 GB that could be made free in pages of 2 MB before the start | any processor limited by heat or power | Windows gave no numbers | the watchdog ended the quiet time.
A disturbed run is repeated at once, at most twice. A round counts if each of the three contestants has an undisturbed run in it; for a round that does not count one more is run behind the last one, two at most. The first three rounds that count are the result, also if one more was run. If fewer than three count, the result is given from those, and their number stands beside it.

## Right and wrong
After every block the bank hash; for every transaction error, fee, units, balance of the payer, log, inner instructions, return data and looked-up addresses (Emberdancer: error, fee, units). A run is wrong if anything differs, if a result is missing, or if the program stops by itself. A wrong run counts even if it was disturbed, and no repetition replaces it.
- A contestant that is wrong once on B gets the word "wrong" where its time would stand, with the block and the first difference. This holds for Fang as for everybody, in the same place and size. It runs its later rounds all the same; whether a round counts is then decided by the other two.
- If unchanged Agave finds another bank hash, the race stops: then the data or our program is wrong, and nothing is published as a result before that is explained. If only results differ, the same ones in every run of Agave, the archive has them wrong: they are listed, Agave's results take their place for all, and the page says how many.

## The headline
One number, chosen now: **Fang's median of the three rounds, in seconds, for the whole of window B.** Beside it, equally large: Agave's median, and how many times as fast that is: the median of the three ratios within the rounds, in brackets the smallest and the largest. Ratios are cut off, not rounded up. Three rounds give a range; nobody calls it a 95 % interval.
The table is sorted by time. The first sentence says who was first. If that is Emberdancer, its name stands there, on the page and in the picture, as large as ours would; no text of ours says or lets anybody believe that Fang was first if it was not. If Fang is slower than Agave, the sentence says so.

## Window C
Opened after the rounds on B, in one of two ways and in no other. (1) B showed a mistake of Fang that had to be repaired: the repaired program is frozen anew and races on C by these rules; the result of B stays on the page, above it. (2) B showed none: Agave and Fang run C once each with the same frozen programs, and both times are published, whatever they are.

## Who opens B, and when
1. Freeze: SHA-256 of programs, switches, tools, these rules, the texts for every outcome, and the list of all files of the public folder that the race must not change, in `FREEZE.txt`. The sum of this file gets a public time stamp (OpenTimestamps) before step 3; it stands under "Added". So anybody can check that rules and programs are older than the first run on B; that nobody opened B earlier is our word.
2. Rehearsal: one timed run of each of the three over A, written down whatever it is. Afterwards only a wrong result or a broken tool may change anything, never a time; then there is a new freeze, and "Added" says why.
3. `race.sh` opens B, compares its sums, its accounts are written in Emberdancer's form, and the first run starts. From then on nothing changes. Before step 3 nobody reads anything in B or C.

## Controls, named as controls, never in the headline
On D1 or A: Fang with one block at a time (nothing of the next blocks used: as at the tip of the chain); Fang without its checker; both without recorded results; Agave with more and fewer threads. On B after the race: the unchanged `agave-ledger-tool` over the first 128 slots.

## Said wherever the number stands
Replay of recorded blocks, not a validator. 16 of the PC's 32 hardware threads. Not in it: network, shreds, votes, snapshots, RPC, the accounts that the hour does not touch, the end of an epoch. The blocks lay ready on the disk. The machine code of Fang's compiler goes through a checker that has a proof; the code around it is tested, not proved.

## Added

- 23 December, 03:08, after the freeze and before the rehearsal. SHA-256 of `FREEZE.txt`: `ae4636e51fc2e19c298868c089a1c73b0b0e2681d5cf61ac669adac01f1948b5`. All times here are local, UTC-6, if nothing else is said.
  The public time stamp of that sum (OpenTimestamps, `FREEZE.txt.ots`): the calendar servers took it at 09:07:45 UTC, and the first Bitcoin block that has it is number 981298, 09:35:11 UTC, which is 03:35 here. Only the block is something that anybody can check. It is older than every round that counts (the first of them began at 07:11), but not older than the first run on B: that was one of Agave in round 0, which does not count, and it had ended at 03:32:52. So what step 1 of "Who opens B" says, that anybody can check that rules and programs are older than the first run on B, holds only for the rounds that count; for round 0 it is our word.
- The same minute, how one limit is meant: "less memory when the clock starts than ..." counts the memory that a contestant has taken for itself before the clock as there, because it is filled only later. The frozen recorder has always done so (`record.py`, `verdict`). It concerns Emberdancer, which takes 27 GB before the clock; about 9 GB stay free beside them.
- Between the freeze and the rehearsal the three contestants ran over the first 64 blocks of A in the exact form of the race, as a test of the tools: Agave and Fang once, Emberdancer three times, because a limit that holds only for runs of less than ten seconds (memory that has to be made free first) marked its runs as disturbed. All of them were right. Nobody quotes the times.
- 03:10 to 03:21, the rehearsal: one timed run of each of the three over A, all right, none disturbed. Its rows are published, no time of them is quoted. Then B was opened.
- **Round 0 does not count.** From about 03:28 a program on Windows that has nothing to do with this work kept 6 to 8 processors busy, and all three runs of Fang were disturbed by it. At 03:44 the race was stopped, because the PC was needed for other things; it went on at about 06:20. In between other programs of this project ran over window A and over made-up blocks, none over B.
- **07:11, between rounds 1 and 2: a departure from these rules.** They say that nothing changes from the first run on B on. We changed one thing after it: the race runs in a memory group whose memory Linux never writes to the swap file (cgroup, `memory.swap.max` = 0, no other limit), from round 2 on, for Agave, Fang and Emberdancer alike.
  Why: in round 1 all three runs of Emberdancer were right, and all three were disturbed by our own limit for memory read back from the swap file (216, 258 and 241 MB; 50 are allowed). Memory was not short, 9 to 10 GB stayed available. Emberdancer takes 27 GB before its clock and has not touched all of it when the clock starts. The blocks of B have twice the bytes of A; Linux kept the ones that had been read in memory and wrote 2.0 to 2.3 GB of the untouched memory into the swap file instead. In the rehearsal the same had begun at the very end (166 MB written), inside the limit, so nobody saw it.
  Whom it helps: Emberdancer. Of Agave and Fang nothing was written to the swap file in any run before the change.
  Who knew what: whoever decided this had seen the times of Agave and Fang in round 0, which does not count, and none of round 1. These two did not swap, so the step changes nothing for them; it can only help Emberdancer.
  What did not change: programs, settings, tools, every limit, and the way rounds are counted. Rounds 0 and 1 do not count, with or without this step. Without it we expected no round to count, and the rules would have left us with a result from fewer than three rounds or none.
  All runs of rounds 0 and 1 are in the published rows, so anybody can compare Agave and Fang before and after the change. Undisturbed runs without the group and with it, in seconds: Agave 721.2 (round 0) and 695.0 (round 1), then 697.3, 697.7, 697.6; Fang 84.1 (round 1), then 84.6, 84.8, 85.0; Emberdancer 199.1 (round 0), then 188.0, 188.2, 193.5.
- 08:04: rounds 2, 3 and 4 count. All 20 runs of the five rounds were right.
- 08:05 to 08:14, window C, the second of the two ways: Agave and Fang once each, without the memory group, both right, none disturbed. For Fang the clock that stops when all is cleaned is 2.2 % later there than the one that stops at the last bank hash. For B the rules let the later one count from 1 % on; for C they say nothing, and we take the later one, too: Agave 401.2 s, Fang 70.2 s (68.7 s until the last bank hash).
- The single runs after it are not quite those of the table above. One single run is not published yet, that of Agave with lean-svm-jit. Its line follows. Of trjitt there is a newer version, commit 7316c4f, which its author published in the night of the race; it has one run in each of its three modes, beside the two of the older version. Its program was built after the freeze and before any single run, and was right over all of A first. The two single runs of Emberdancer were in the memory group, like rounds 2 to 4; the others were not.
- **After the race, a second departure from these rules.** They say that a control never stands in the headline, and now one does. On 23 December at about 11:00 we found a setting that makes Agave faster than the one with which it raced: threads that spin for a while before they sleep. We chose the best of several such settings on B itself, and it ran over all of B in turns with Fang as it had raced; Emberdancer ran behind them, as it had raced, too. Our pages begin with these rounds, because in them Agave is faster; directly behind them, equally large, stands the race as these rules made it, with times of its own. Short texts, such as a post, a picture or the title of a page, have only the rounds with the faster Agave, not the numbers that these rules fix. And they have no room for the whole list under "Said wherever the number stands": they say that this is not a validator, and lead to the page that has the list.
- Of the controls that these rules announce, these have not run yet: Fang without its checker, both without recorded results and `agave-ledger-tool` over the first 128 slots of the raced hour.
