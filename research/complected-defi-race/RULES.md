# Complected DeFi Race: rules for a race, a proposal

Nobody has raced on these blocks under rules. This page says what a race on them should keep to, so that it can be written down before the first run that counts. It follows the [rules of the hour](../one-hour/RULES.md) where the two are alike. One thing is possible here that blocks of a chain do not offer: the blocks of the race can be made after the engines are frozen.

## The question

How long does the replay of 512 consecutive blocks of this generator take on 16 hardware threads of one machine, starting with the accounts before the first block and with nothing compiled, if every bank hash and the result of every transaction have to be the recorded ones?

## Open and closed blocks

- The windows of the public seed `0x5eed202612240001`, with 64 blocks or more, are open. Engines are built and tried on them, and no time on them is a result of a race.
- Before a race the generator, the SHA-256 of the programs, the features and the way in which seeds will be drawn are published. Then the engines are frozen: binaries, compiler versions, settings, allocator, the mode of Fang's checker, the processors, and every file that an engine has learned, each with its SHA-256.
- Only then two seeds are drawn, in a way that nobody could steer, and a window of 512 blocks is made from each. Both results are kept, and the smaller ratio of the two stands in the first sentence.
- A repair after that needs a new freeze, says what was changed, and is run again by all contestants.
- No engine may read the recorded results, compute anything from a seed in advance, or carry code, hints, profiles or recorded paths that were made from this generator or from blocks of it. What an engine learns while its clock runs is its own. An engine that uses profiles of other blocks publishes them and also runs without them.

## What is right

- One sealed window per seed, the same files for every contestant; the SHA-256 of its `SHA256SUMS` stands with the result. The recorded results are those of stock Agave 4.5.1 on one core, and [`generate.sh`](generate.sh) has to end well: the parent hash, the independent reader with every signature, both fixtures, and the comparison of the window with them.
- Every run is judged, and it is the timed run that is judged, not another one. A run is right if the program ended well and every bank hash and every transaction, in the order of the blocks, is the recorded one. A failed transaction has to fail in the same way and pay the same fee.
- A run that is not right, or not complete, gets no time. A difference is reported with the slot, the number of the transaction and both results.
- The judge of [`../one-hour/replay`](../one-hour/replay/README.md) compares error, fee, balance of the payer, compute units, log, inner instructions, return data and loaded addresses. Emberdancer's test compares error, fee and units, and the hash over its bank hashes. That difference stands beside every number of Emberdancer. Nothing here says that its other fields are equal.
- If Fang's checker refuses the machine code of a program, that is reported, also when the run was right without it.

## What is on the clock

As in the hour: the clock starts when the first block is handed over and stops when the bank hash of the last one has been compared. Reading and unpacking the blocks, the checks on entries, signatures, lookups, nonces, loading and compiling programs, checking machine code, execution, commit, the hashes of the accounts and the bank hash are on it. Loading the state before the first block, converting the window for a contestant and comparing the receipts are not, and are named. A contestant whose clock covers other work says so beside its time, and so does one that works on blocks ahead; [`emberdancer/`](emberdancer/README.md#what-its-clock-covers) lists it for Emberdancer.

Before every run the files of the window leave the memory of Linux, and every run is a new process with nothing compiled. Runs with everything compiled before the clock are controls and stand in a table of their own.

## How it is run and reported

- Every contestant gets the same eight cores with both of their hardware threads. The processors of the judge are fixed before the race and lie outside these.
- Contestants run in turns, in ten rounds per window; the order moves on and is reversed as [`race.py`](../one-hour/replay/race.py) does it.
- All rounds are published as raw lines, with what else the machine did (`foreign`, `stalls`), and with every run that was broken off or repeated. A run is set aside as disturbed only by a limit that was written down before.
- The table has the median, the fastest and the slowest run, the most memory, and "times as fast as Agave" as the median of the ratios within the rounds, cut off and not rounded ([`table.py`](../one-hour/results/table.py)). Agave on one core is a control and not a row of the ranking.
- What the result does not show stands beside it: at least the list in the [README](README.md#what-it-does-not-show). A result is about these blocks and this clock.
