# Results

`race.jsonl` has one line per run, in the order in which they ran, also the slow, the disturbed and the wrong ones. `race.txt` and `race.json` are made from it:

```sh
results/table.py results/race.jsonl rounds=3 json=results/race.json > results/race.txt
```

|  | right | seconds, every run | median | times as fast as Agave as we had set it before the race | half of the blocks | 99 of 100 | slowest block |
|---|---|---|---:|---:|---:|---:|---:|
| Fang | 3 of 3 | 84.6, 84.8, 85.0 | 84.8 | 8.23 (8.20 to 8.24) | 4.88 ms | 10.7 ms | 206 ms |
| Emberdancer | 3 of 3 | 188.0, 188.2, 193.5 | 188.2 | 3.70 (3.60 to 3.70) |  |  |  |
| Agave 4.5.1 | 3 of 3 | 697.3, 697.7, 697.6 | 697.6 | 1 | 36.22 ms | 105.8 ms | 457 ms |

These ratios are to Agave as we had set it before the race. With the best setting that we have found since then Agave needed 609.7 seconds and Fang, in turns with it, 88.2: 6.93 times as fast ([the first table](../README.md#result)). In the [second hour](../README.md#a-second-hour) Fang was 5.19 times as fast as Agave with the best setting that we have found, and 5.71 times as fast as Agave as we had set it before the race. Three runs of Fang before the one that counts beside the better setting do not count under our rules, because less memory was free before the start than the rules ask for; by them it would be 5.05 to 5.15 times.

7 of 20 runs were disturbed: something on the PC went over a limit that was set before the race (`LIMITS` in [`record.py`](../original/record.py)). The time of a run is not one of these limits. Such a run was repeated at once, at most twice, and its line has the reasons in `disturbed`. A round counts if every contestant has an undisturbed run in it; these do not: 0, 1. The table above is without the disturbed runs and without these rounds. Medians of all runs, with them: Fang 85.0 s (8.23 times as fast), Emberdancer 193.4 s (3.60 times as fast), Agave 4.5.1 697.6 s. In round 0 a program on Windows disturbed all three runs of Fang and one of Emberdancer; it had nothing to do with this work, and the race then stood still until the PC was free again. In round 1 Linux wrote more than 2 GB of Emberdancer's memory into the swap file, and in all three runs Emberdancer had to read more of it back than our rules allow. So from round 2 on all three contestants ran in a memory group that is never written to the swap file. This was decided after the freeze; [`RULES.md`](../RULES.md#added) has the reasons.

## Time by step

| milliseconds per block | footer | freeze | hand over | new bank | transactions | wait for block |
|---|---:|---:|---:|---:|---:|---:|
| Fang | 1.74 | 0.06 | 0.00 | 0.08 | 3.26 | 0.03 |
| Agave 4.5.1 | 1.91 | 1.10 | 0.00 | 0.20 | 39.37 | 0.02 |

"transactions" ends with the last commit of the block. "wait for block" is time in which the replay had nothing to do because the next block was not read yet. The clock stops at the bank hash of the last block;
the account files of the last seconds are written and cleaned a little later, and `ms_until_all_is_cleaned` in every line says when that was done.

## Block by block

The time of a block is the time from the bank hash of the previous one to its own. On the whole, the more a block has to compute, the larger is the distance between Agave and Fang:

| compute units of the block | blocks of the raced hour | Fang's speed as a multiple of Agave's | blocks of the second hour | Fang's speed as a multiple of Agave's |
|---|---:|---:|---:|---:|
| below 5 million | 30 | 3.82 | 24 | 3.83 |
| 5 to 10 million | 522 | 5.61 | 2,030 | 4.83 |
| 10 to 15 million | 4,702 | 6.50 | 8,569 | 5.40 |
| 15 to 20 million | 5,492 | 7.50 | 3,941 | 5.98 |
| 20 to 25 million | 2,762 | 8.70 | 1,137 | 6.95 |
| 25 to 30 million | 1,415 | 10.45 | 350 | 8.23 |
| from 30 million on | 1,444 | 10.98 | 329 | 8.03 |

The raced hour: medians of the rounds that count; the second one: one run each. Agave is the one of the race here, as we had set it before.

The distance is smaller at the end of an hour than at its beginning. A part of that is the weight of the blocks. But among blocks of middle weight, the middle fifth of the hour by compute units, it is so, too:

| quarter of the hour | raced hour | only blocks of middle weight | second hour | only blocks of middle weight |
|---|---:|---:|---:|---:|
| 1. | 9.10 | 7.75 | 6.40 | 6.20 |
| 2. | 8.37 | 7.68 | 6.15 | 5.87 |
| 3. | 8.41 | 7.62 | 5.60 | 5.45 |
| 4. | 6.87 | 6.72 | 5.15 | 5.01 |

We do not know why, so nobody should carry these numbers over to a longer run.

A few blocks took Fang longer than Agave: [how many, and by how much](../engine/README.md#what-it-does-not-do).

Other numbers of threads for Agave were tried before the race, on the first 64 slots of the open hour: [the replay program](../replay/README.md#its-settings).

## Controls

They ran after the race and change nothing about its result.

**A better setting for Agave.** What we tried on the first 400 slots of the raced hour, after the race, with all programs compiled before the clock:

| threads for transactions | for signatures and hashes | spin before they sleep | times as fast as in the race | rounds |
|---:|---:|---:|---:|---:|
| 4 | 4 | 200 us | 1.17 (1.17 to 1.17) | 2 |
| 6 | 4 | 50 us | 1.17 | 1 |
| 6 | 4 | 200 us | 1.16 (1.14 to 1.19) | 2 |
| 8 | 2 | 200 us | 1.16 | 1 |
| 8 | 6 | 200 us | 1.16 | 1 |
| 12 | 4 | 200 us | 1.15 (1.13 to 1.18) | 2 |
| 8 | 4 | 200 us | 1.15 (1.14 to 1.16) | 2 |
| 8 | 4 | 50 us | 1.14 | 1 |
| 12 | 4 | 50 us | 1.13 | 1 |
| 8 | 4 | no | 1, the setting of the race | 2 |
| 8 | 4 | 1,000 us | every run disturbed | 0 (3 runs) |

With 1,000 us the runs were right, but Windows itself needed more than our [limit](../RULES.md#disturbed) allows, so they count as disturbed.

Here every undisturbed run is compared with the undisturbed run of Agave of the same round. `agave-settings.txt` counts as the rules do: it leaves out round 0 as a whole, because one setting has only disturbed runs in it.

Then Agave ran over the whole hour with 200 us and 4, 6 and 8 threads, once each: 632.0, 609.2 and 613.9 seconds. The fastest, with 6, ran twice more, in turns with Fang, and Emberdancer behind them (its rounds have numbers of their own in the rows). [The main page](../README.md#result) has the table, [`replay/`](../replay/README.md#agave-with-threads-that-spin) says how to repeat it.

|  | right | seconds, every run | median | times as fast as Agave with this setting | half of the blocks | 99 of 100 | slowest block |
|---|---|---|---:|---:|---:|---:|---:|
| Fang | 3 of 3 | 87.5, 90.3, 88.2 | 88.2 | 6.93 (6.74 to 6.95) | 5.07 ms | 11.6 ms | 167 ms |
| Emberdancer, behind the rounds | 7 of 7 | 203.5, 201.2, 198.5, 213.5, 203.8, 199.4, 191.3 | 201.2 | 3.03, of the medians |  |  |  |
| Agave 4.5.1, 6 threads that spin up to 200 us before they sleep | 3 of 3 | 609.2, 609.7, 611.5 | 609.7 | 1 | 31.13 ms | 95.4 ms | 455 ms |

Emberdancer also ran eight times by day, behind the [rounds with the better setting for Agave](../README.md#result). It needed 203.5, 201.2, 198.5, 213.5, 203.8, 199.4 and 191.3 seconds, and 212.0 in a run that counts as disturbed. The memory of our PC was not in the same state as in the race. Emberdancer asks for pages of 2 MB, and by day the free memory of this Linux was split into smaller pieces: in each undisturbed run 946 to 1,258 of these wishes were answered with small pages (in the rounds of the race that count 19 to 68), and 3,915 to 5,160 times a thread had to wait while Linux made memory free or put pieces together (there 186 to 383). Beside the three slowest runs, 213.5, 212.0 and 203.8, another program of ours searched through files: what ran beside them used 0.4 to 0.7 of a processor, in the race 0.1. How much of the difference comes from that we do not know: the shortest of these runs had to wait as often as the others. In the evening the same program with the same settings needed 207.8 seconds with 5,289 such waits, and 189.1 with none right after Linux had been started afresh. For this version of Emberdancer we take its better time, the one of the race: 188.2 seconds; Fang was 2.22 times as fast there (2.22 to 2.27 within the rounds). In [three rounds in the evening](../emberdancer/README.md#a-newer-emberdancer) it needed 190.2 seconds and Fang 86.7, and Fang was 2.18 times as fast (2.14 to 2.26). The smaller one of the two ratios is the one that counts for us.

Fang has no such library in this table. In three rounds in turns in the evening it needed 83.1 seconds with it and 86.7 without. So with the library it was 1.04 times as fast (1.04 to 1.06).

**One block at a time, over the raced hour.** Fang starts work on blocks whose turn has not come yet. Here every block was read only when the previous one was finished, for Agave and Fang alike, so nobody could prepare anything of it. At the tip of the chain a block comes in pieces; here it was there as a whole. Agave had the best setting that we have found:

|  | right | seconds, every run | median | times as fast as Agave with this setting | half of the blocks | 99 of 100 | slowest block |
|---|---|---|---:|---:|---:|---:|---:|
| Fang | 3 of 3 | 109.2, 110.5, 114.3 | 110.5 | 5.57 (5.38 to 5.64) | 6.35 ms | 12.6 ms | 201 ms |
| Agave 4.5.1, 6 threads that spin up to 200 us before they sleep | 1 of 1 | 616.2 | 616.2 | 1 | 31.42 ms | 95.9 ms | 432 ms |

Agave ran once and Fang three times. So the ratio is the one of the medians, and the brackets are that run of Agave against the slowest and the fastest of Fang; `one-by-one-raced-hour.txt` has only the ratio of the round in which both ran. Beside the slowest run of Fang a search by another program of ours used 0.7 of a processor. That is inside the [limits](../RULES.md#disturbed), so the run counts.

Emberdancer has no such run. It takes up to 7 blocks apart ahead of their turn, but runs nothing of them; in the race it needed 188.2 seconds.

**One block at a time, over the open hour.** The same with Agave as we had set it before the race. Fang's speed as a multiple of Agave's, with nothing compiled before and with the settings of the race:

| slots | rounds | one block at a time | the next blocks ready, as in the race |
|---|---:|---:|---:|
| the first 64 | 5 | 3.46 (3.41 to 3.54) | 4.57 (4.54 to 4.60) |
| the first 1,000 | 3 | 3.44 (3.24 to 3.47) | 4.42 (4.40 to 4.45) |
| all 16,384 | 1 | 4.18 | the rehearsal, see below |

The 4.42 is by the clock that stops when everything is cleaned, because that was 5.8 to 10.2 % later there for Fang; until the last bank hash it was 4.76 (4.65 to 4.91). For the other numbers of this table the two clocks are less than 1 % apart.

In each round of the first two series the four runs took turns, all with the same two programs: those of the race with [`controls.patch`](../replay/README.md#two-controls). Agave needed the same time either way, because it only takes the next blocks apart.

**Fang without its checker.** The same program over the raced hour with `RS_CHECKED=0`: nobody reads the machine code before it runs. In three rounds in turns it needed 86.7 seconds, and Fang as it raced 86.7. So without the checker it was 0.99 times as fast (0.99 to 1.01). Over this hour the checker costs nothing that can be seen.

The rows are in [`controls/`](controls), each series with its table. A better setting: `agave-settings`, `best-agave*`, `fang-with-spin`, and `engines-with-spin` for the [other engines](../others/README.md#result) inside of Agave (the rows of lean-svm-jit are left out). One block at a time: `one-by-one-*`, and `as-raced-*` for the runs beside them. Emberdancer once more, and a newer version of it: `newer-emberdancer` ([its page](../emberdancer/README.md#a-newer-emberdancer)). Fang without its checker: `no-checker`.

Announced in the rules and not run yet: both without recorded results (for Agave alone, over 64 slots, it stands [here](../replay/README.md#is-this-the-real-agave)).

## Other files

Each of them has the raw lines (`.jsonl`) and what `table.py` makes of them (`.txt`, `.json`). It compares with `agave`, or, without that name, with the first one in the file. For the first table of the main page, where Agave ran with several settings, it has to be told with which: `results/table.py results/controls/best-agave.jsonl base=agave-spin`. The same word is needed for `engines-with-spin`, and `base=fang` for `fang-with-spin`.

| | |
|---|---|
| `once` | contestants that ran once, after the race. The line of Agave with lean-svm-jit was added later than the others, in the evening of 23 December 2026 ([why](../RULES.md#added)). `once.txt` also has the runs of the race, for the ratio |
| `second-hour` | the second hour, one run each |
| `rehearsal` | the rehearsal that the [rules](../RULES.md) ask for, over the open hour, after the freeze and before the race. One run each: it decides nothing, and no page quotes a time of it |

Some numbers of these pages have no rows here, above all what we tried on the first 64 slots of the open hour to choose the settings ([`replay/`](../replay/README.md#its-settings), [`engine/`](../engine/README.md#switches), [`emberdancer/`](../emberdancer/README.md#settings), and two of the three columns in [`others/`](../others/README.md#settings)), the comparison with Agave's own loop, the tries at the end of [planted errors](../replay/README.md#planted-errors), and what our lines cost Emberdancer. None of them stands in a table of the hour. What you need to repeat most of them is here; that we ran them is our word.

## One line

| field | meaning |
|---|---|
| `round`, `name`, `window`, `slots` | round, contestant, folder of the window, number of slots if it was not the whole window |
| `at` | in the rows of the race, the rehearsal, the second hour and the controls: when the run ended, in our local time (UTC-6), as in the part "Added" of the [rules](../RULES.md#added) |
| `program`, `options`, `env` | SHA-256 of the program that ran, its options, its environment |
| `cpus`, `judge_cpus` | the processors for everything on the clock, and those of the judge. Empty for Emberdancer, which compares its receipts on one of its own |
| `library`, `started_by` | only for Emberdancer: SHA-256 of its compiler library, and of the script that starts its test (`ember`, in [`original/`](../original/README.md)) |
| `rc`, `right`, `wrong` | how the program ended; whether everything was compared and equal; if not, the first difference |
| `disturbed` | only if the rules call the run disturbed: the reasons. The run that repeats it comes after it, in the same round |
| `result` | what the program says about itself, see below |
| `most_memory_mb`, `seconds` | the most memory of the process (for Emberdancer: the size of the tables that its settings reserve before the clock), and how long it lived, with loading and with the judge |
| `load`, `foreign` | load of the machine at the start; processors that worked for something else during the run |
| `stalls` | how often memory had to be made free first during the run. Only `race.py` writes it; in our rows it is in `machine` |
| `machine` | in our rows, not in those that `race.py` writes: a second program noted what happened on the PC while the clock was on. `average` and `worst_second`: processors that worked for the contestant, the judge and others, memory, swapping; `threads`: every kind of thread with its processor time; `windows`: what Windows used itself, how long our virtual processors waited for a real one, the clock frequency; `before`: how many other programs of ours stood still, how much memory was made free before the start, and for how many seconds the run had waited for a quiet PC (`waited_s`). The names of other programs are left out |
| `rows` | other lines of the program. With `--rows=N`: blocks, seconds, memory, account files, programs known, after every N blocks. With `RIVAL_REPORT=1` the engines of `others/` say at their end what they compiled, and `fang-compiler` also what its checker said |
| `note` | only in the line of lean-svm-jit: what ran there, and how to read its `rows` |

Emberdancer's own test says less about itself: `ms`, `ms_per_block` without the slowest one, `receipts` (compared), `different`, `missed`, what its compiler did, one hash over all its bank hashes, and its memory.

| in `result` | |
|---|---|
| `ms` | **the time of the race**: from the first byte of the first block to the bank hash of the last one, in milliseconds of `CLOCK_MONOTONIC_RAW` |
| `ms_until_all_is_cleaned` | the same until the housekeeping after the replay was done, too |
| `processor_ms` | processor time of all threads while the clock ran. It includes the judge, which has its own cores |
| `ms_per_block` | the block in the middle, the one that 99 of 100 stay below, and the slowest |
| `ms_of_quarters` | the four quarters of the window. The first one holds most of the compiling |
| `ms_of_blocks` | every block |
| `steps_ms` | the time by step, summed over all blocks |
| `behind_the_replay_ms` | work of the two housekeeping threads: finality, accounts |
| `programs`, `programs_ms` | what Agave's program cache did (new or changed programs, programs loaded again, thrown out), and the processor time for reading, verifying and compiling them |
| `threads` | for every kind of thread: how many, milliseconds on a processor, milliseconds in which it was ready but had none, how often it got one. The main thread has the name of the program's file on our PC, without a number at its end: `stock` and `f` in the race; `stock` and `f5one` in the [controls](#controls) with one block at a time, which are the same two programs with one patch more; `stockspin`, `stock1spin` and `f7spin` with the library for threads that spin, and `f7nocheck` without the checker, which are the same programs under another name |
| `judge` | receipts compared, how many of them failed on the chain too, how often the replay had to wait for the judge, its processor time |
| `engine_report` | counters of the engine. In `later`: which code ran the programs. `units_own`, `units_agave`, `units_interpreter` are the instructions that programs executed (what system calls charge is not in them) in runs in Fang's own checked code, in the code of Agave's compiler and in the interpreter; `steps_inside_own` says how many of the first ones the interpreter did, and how often it was called for that; `who` counts the programs by what they had at the end, in the order interpreter, Agave, own. `work_ticks_and_number`: the work of the main thread and the workers by kind, in ticks (4,200 in a microsecond), and how often. In the rounds that count these threads worked 61 to 62 seconds beyond that sum: the main thread's own part of every block (footer, freeze, new bank), the choice of the next transaction, and looking for work in a loop |
| `machine_code` | megabytes of machine code in memory at the end, that of the compiled programs included, and how much of it lay on pages of 2 MB |
| `fang`, `certificates`, `closing` | counters of Fang: megabytes of machine code; for how many programs the checker was asked, and how many it accepted and refused (every refusal also has a line in `log`); certificates checked in advance (`right_after_all` has to be 0: a good one that had to be checked twice); accounts written at the end of the blocks |
