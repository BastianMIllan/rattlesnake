# The rules of these runs

Written before the first run of each series, on 24 December 2026. Here they are without the names of our
folders. In the rows and here `fang-library` is the engine of [`fang/library`](../README.md), `fang` the
engine that raced over the hour, `agave` Agave 4.5.1 with the best setting that we have found, and
`without` the engine of `fang/library` without the proved functions.

## For all of them

- Everything on the clock runs on the processors 0 to 15, the judge on 28 to 31. The runs are in a memory
  group that is never written to the swap file, and a second program records the machine, as in the
  [race](../../../research/one-hour/RULES.md). Nothing is compiled before the clock. Each run is a new
  process. The clock is `CLOCK_MONOTONIC_RAW`.
- A run is right if every bank hash and every receipt is as recorded from mainnet. One wrong run of
  `fang-library`, and the engine has failed. That is reported, and the run is not repeated.
- A run that the recorder calls disturbed is repeated at once, at most twice. The time is not looked at for
  this. It is reported all the same.
- If a contestant has no undisturbed run in a round after three attempts, one more whole round is run.
- The result is the median of the undisturbed runs, and the ratios within the rounds. Ratios are cut off,
  not rounded. All numbers are reported, bad ones too.
- Nothing is chosen or changed because of these runs. If the engine is changed later, they do not count for
  the changed one.

## `hour`: the program that this folder builds

Three rounds in turns of `agave`, `fang` and `fang-library`. Decided before the first run: the numbers of
this series go on the page as the main ones, whatever they are. Those of `earlier` stand beside them as a
series with another build of the same sources. The two are never mixed, and no run is added to choose
between them.

Added at 15:04, during the first run of the series, one of Agave, and before the first runs of `fang` and
`fang-library` in it: the race has two clocks. One stops at the bank hash of the last block, the other when
the housekeeping behind the replay is through. If the second stops more than 1 % later for Fang in its
median round, it is the one that counts. Here `fang-library` takes the place of Fang, and the clock is the
same for all three contestants. In the earlier series it had been 1.4 to 2.0 % later. The page shows both
clocks in every case.

## `earlier`: another build of the same sources, about an hour before

Three rounds in turns of `agave`, `fang` and `fang-library`. The rules named one clock, the one that stops
at the last bank hash.

Added at 13:25, before any further run: the first try was broken off. All its runs were right, but those of
`fang-library` were disturbed, because another job of ours held memory. 24.1 to 24.6 GB could be made free,
and the rules ask for 25. So these runs count for nothing, and they are in the rows. The series went on
when the memory was free, with three whole rounds. They have the numbers 2, 3 and 4.

## `cost`: with and without the proved functions

Three rounds in turns of `without` and `fang-library`, behind `earlier` and with the same build. They
answer one question: is the engine as fast with the proved functions as without them? They are not mixed
with the other series.
