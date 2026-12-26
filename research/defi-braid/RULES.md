# DeFi Braid: rules for a race, a proposal

Nobody has raced on these blocks under rules. This page says what a race on them should keep to, so that it can be written down before the first run that counts. It follows the [rules of the hour](../one-hour/RULES.md) where the two are alike, and says where they are not.

## The question

How long does the replay of the 64 blocks of `windows/defi-braid` take on 16 hardware threads of one machine, starting with the accounts before the first block and with nothing compiled, if every bank hash and the result of every transaction have to be the recorded ones?

## The blocks are open

This is the largest difference to the hour. There the raced hour was closed until the engines were frozen. Here the blocks come from fixed seeds in the source, and everybody has them. So a race on them shows less: it cannot show that an engine was not fitted to them.

- No engine may carry anything that was made from these blocks or from this generator: no hints, no profiles, no recorded paths, no compiled code, no table of results. What an engine learns while its clock runs is its own.
- An engine that uses profiles of other blocks says which, publishes them, and also runs without them.
- A change of the generator (other seeds, other mixes, more pools) makes other blocks. Whoever races on such blocks publishes the change, and the SHA-256 of the `SHA256SUMS` of the window, with the result. A race that wants closed blocks changes the seeds after the engines are frozen.

## What is right

- The recorded results are those of stock Agave 4.5.1 on one core ([`generate.sh`](generate.sh)). The window is sealed once and the same files are used for every contestant: the SHA-256 of its `SHA256SUMS` stands with the result.
- Every run is judged, and it is the timed run that is judged, not another one. A run is right if the program ended well and every bank hash and every receipt is the recorded one. A failed transaction has to fail in the same way and pay the same fee.
- A contestant with one run that is not right gets no time, whatever the reason was.
- The judge of [`../one-hour/replay`](../one-hour/replay/README.md) compares error, fee, balance of the payer, compute units, log, inner instructions, return data and loaded addresses. Emberdancer's test compares error, fee and units, and the hash over its bank hashes. That difference stands beside every number of Emberdancer. Nothing here says that its other fields are equal.
- If Fang's checker refuses the machine code of a program, that is reported, also when the run was right without it.

## What is on the clock

As in the hour: the clock starts when the first block is handed over and stops when the bank hash of the last one has been compared. Reading and unpacking the blocks, the checks on entries, signatures, lookups, nonces, loading and compiling programs, checking machine code, execution, commit, the hashes of the accounts and the bank hash are on it. Loading the state before the first block and comparing the receipts are not. A contestant whose clock covers other work says so beside its time; [`emberdancer/`](emberdancer/README.md#what-its-clock-covers) lists it for Emberdancer.

Before every run the files of the window leave the memory of Linux, and every run is a new process with nothing compiled. Runs with everything compiled before the clock are controls and stand in a table of their own.

## How it is run and reported

- Every contestant gets the same eight cores with both of their hardware threads. The processors of the judge are fixed before the race and lie outside these.
- Binaries, settings, compiler versions and the machine are written down, with SHA-256 where there is a file, before the first run that counts.
- Contestants run in turns, in rounds; the order moves on and is reversed as [`race.py`](../one-hour/replay/race.py) does it. Ten rounds or more: a run takes seconds, and one disturbance is a large part of it.
- All rounds are published as raw lines, with what else the machine did (`foreign`, `stalls`). A run is set aside as disturbed only by a limit that was written down before.
- The table has the median, the fastest and the slowest run, and "times as fast as Agave" as the median of the ratios within the rounds, cut off and not rounded ([`table.py`](../one-hour/results/table.py)). Agave on one core is a control and not a row of the ranking.
- What the result does not show stands beside it: at least the list in the [README](README.md#what-it-does-not-show).
