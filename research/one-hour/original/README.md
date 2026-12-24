# What was frozen, and the scripts that ran the race

`FREEZE.txt` lists everything that was fixed before the closed hours were opened, each with its SHA-256: the programs, their settings, the scripts, the rules and the texts for every outcome. The rules are [`RULES.md`](../RULES.md) up to its line "Added": `sed '/^## Added$/q' RULES.md | sha256sum`.
Changed since then: `data/hourtool/Cargo.toml`, `data/reread/Cargo.toml`, `others/build.sh`, `others/trjitt/engine.patch`, `replay/contestants.txt`, `replay/race.py`, `setup.sh`. New: `data/download.sh`, the files of the two closed hours in `data/windows/`, `emberdancer/measure-96eff5e.patch`, `others/trjitt-newest/`, `replay/controls.patch`, `replay/spin.c`. Not here any more: `others/lean-svm-jit/`. The controls after the race were made with `replay/controls.patch` and `replay/spin.c`; `setup.sh` builds the second one, and `replay/contestants.txt` has a line for it. The two files `Cargo.toml` got a line with the licence, and one comment in the patch of trjitt has other words. `replay/race.py`, which did not run the race, says now when a setting names processors that are not on the clock. `data/download.sh` loads the raced hour as a finished window. `emberdancer/measure-96eff5e.patch` belongs to a newer Emberdancer that ran in the evening after the race. Everything else belongs to two engines that ran once, after the race: trjitt `7316c4f` was added, and lean-svm-jit ran with a repair of ours. Of that one [only the row](../others/README.md#result) is here, not the setup.

The scripts are for reading, not for running: they need our PC, our folders and a queue that all our jobs share. [`../replay/race.py`](../replay/race.py) and [`../results/table.py`](../results/table.py) do the same work on any machine.

| file | what it is |
|---|---|
| `FREEZE.txt` | the list |
| `FREEZE.txt.ots` | the public time stamp of that list: `ots verify FREEZE.txt.ots`, with the program of [OpenTimestamps](https://opentimestamps.org) |
| `OUTCOMES.md` | the sentences about the result that these pages have for every outcome, as they were written before there was one, also for those in which Fang loses or is wrong. After the race we changed the first sentence and the table, because Agave has two times now: with the best setting that we found later, and as we had set it before. The second hour, the two rounds that do not count, and most points of "What it does not show" were added; Emberdancer's memory is called reserved; here and there a word was changed |
| `public.sha256` | the SHA-256 of the code and the settings in this folder, as they were before the race. `sha256sum -c original/public.sha256` in `research/one-hour` compares them. It does not find 3 files; the reason stands above |
| `race.sh` | writes the list; compares everything in it, and the window, before every race; starts the race |
| `final.sh` | the whole race in one command: opens the window, three rounds, one more for a round that does not count, then the contestants that run once |
| `alt.py` | the rounds: order, and the repetition of a run that was disturbed |
| `run.py` | one run and its verdict |
| `quiet.py` | stops our other programs and makes pages of 2 MB free before a contestant starts |
| `aside.py` | the same for jobs that we started ourselves: it pauses them while a clock is on |
| `record.py` | what else the PC did while a clock was on, and the limits (`LIMITS`) from which a run counts as disturbed |
| `memticket.py` | the queue for memory that these scripts share with our other jobs |
| `*.switches` | the settings; the line `race` is the one that ran |
| `ember` | starts the test of Emberdancer for the race and brings its answer into the form of the others |
| `ember.sums` | SHA-256 of its program, its compiler library and the library of Lean that this one loads, [`run.sh`](../emberdancer/run.sh), [`convert.py`](../emberdancer/convert.py) and the list of features that this one reads. Its own SHA-256 is `EMBER_SUMS` in `ember.switches` |
| `ADDED-trjitt3.txt` | the same kind of list for what was added after the freeze: trjitt `7316c4f`, with one run for each of three settings |
| `race-added-trjitt3.sh` | `race.sh`, which takes what stands in that list, too. Only the runs of what was added were started with it |

In the scripts and settings only private names were replaced: `/PROJECT` stands for our folder, `PROJECT` in `/dev/shm/PROJECT-` for its name, and `EMBER` for a folder in it. With the names put back, they have the SHA-256 of the list.
`hour-a` and `hour-b` are the open and the raced hour, `hour-c` is the second closed one, `first192` is the first 192 slots of the open one. The list calls the programs by our short names: `stock` is Agave, `f7` Fang, `next` Agave with solana-sbpf 0.32.0, `trjitt2` Agave with trjitt, `lean` Agave with lean-svm-jit, `fangc` Agave with the compiler of Fang. `program` in every line of [`../results`](../results/README.md) is the same SHA-256. Programs and libraries are not here, only their sums.

Two programs in the table of the single runs are not in the list. Agave with trjitt at commit `7316c4f`, which came out on the day of the race, was added beside `trjitt2`. In the place of `lean` ran the same commit of lean-svm-jit with a repair of ours ([why](../RULES.md#added)); its settings stand in its line of the results, `lean.switches` is not here. Both were fixed before anything but the race itself had run on these blocks. Nothing of the contestants of the race was changed.
