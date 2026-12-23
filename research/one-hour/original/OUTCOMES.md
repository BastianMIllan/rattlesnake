# The sentences for every outcome

What the front page of this repository and the main page of this folder say about the result, for every outcome. The script that makes the pages wrote these sentences before the race, from made-up runs;
every number of a made-up run is an N here. After the race it gets the lines of the real runs, and nobody types a number.

One outcome has no sentence: if unchanged Agave finds another bank hash than the chain, the race stops, because then the blocks or the replay program are wrong. The [rules](../RULES.md) say so.

## Fang is first, and every run is right

The front page of the repository:

> ### One hour on several cores
>
> We also replayed N consecutive slots, N of mainnet with N
> transactions, with Agave 4.5.1, Fang and Emberdancer, on 16 of the PC's 32 hardware threads. This is a newer Fang, for several cores.
> This time nothing was compiled before the clock, and the whole way of a block was on it: reading it
> from the disk, checking, running, hashing, making it final.
>
> **Fang was first, with N seconds for the whole hour; Emberdancer needed N seconds, Agave 4.5.1 needed N seconds.** Fang was N times as fast as Agave: the median of N rounds, the smallest N, the largest N.
> Every run was right: N bank hashes and N receipts in each. For Emberdancer a receipt means error, fee and units.
>
> The machine code that Fang's compiler made was read by the proved checker before it ran.
> In the raced hour N of N programs got it, and it ran N % of all instructions that on-chain programs executed; the code of Agave's compiler ran N %, the interpreter N %.
> The rest of Fang, also what spreads the transactions over the cores, is tested, not proved.
>
> This is the replay of recorded blocks, not a validator. They lay ready on the disk, and Fang starts on the
> next blocks before their turn; the others only take them apart. Not in it: network, shreds, votes, snapshots,
> RPC, the accounts that the hour does not touch, the end of an epoch.
> `research/one-hour` has the rules, the code, the tools that build the hour from public
> archives, and every run.

The main page of this folder:

> **Fang was first, with N seconds for the whole hour; Emberdancer needed N seconds, Agave 4.5.1 needed N seconds.** Fang was N times as fast as Agave: the median of N rounds, the smallest N, the largest N.
>
> |  | seconds for the hour | until everything was cleaned, too | times as fast as Agave | per block | most memory |
> |---|---:|---:|---:|---:|---:|
> | **Fang** | **N** | N | N (N to N) | N ms | N GB |
> | Emberdancer | N |  | N (N to N) | N ms | N GB |
> | Agave 4.5.1 | N | N | N | N ms | N GB |
>
> AMD Ryzen 9 7950X3D, Linux under Windows (WSL2). Everything on the clock ran on 16 of the PC's 32 hardware threads. Medians of N rounds; in brackets the smallest and the largest ratio within a round. Every run was right: N bank hashes and N receipts in each. For Emberdancer a receipt means error, fee and units.

The same page about the second closed hour:

> The rules say that another closed hour is opened behind the race, whatever came out of it: N slots behind slot N, N. Agave and Fang replayed it once each, with the same frozen programs.

## Emberdancer is first

The front page of the repository:

> ### One hour on several cores
>
> We also replayed N consecutive slots, N of mainnet with N
> transactions, with Agave 4.5.1, Fang and Emberdancer, on 16 of the PC's 32 hardware threads. This is a newer Fang, for several cores.
> This time nothing was compiled before the clock, and the whole way of a block was on it: reading it
> from the disk, checking, running, hashing, making it final.
>
> **Emberdancer was first, with N seconds for the whole hour; Fang needed N seconds, Agave 4.5.1 needed N seconds.** Fang was N times as fast as Agave: the median of N rounds, the smallest N, the largest N.
> Every run was right: N bank hashes and N receipts in each. For Emberdancer a receipt means error, fee and units.
>
> The machine code that Fang's compiler made was read by the proved checker before it ran.
> In the raced hour N of N programs got it, and it ran N % of all instructions that on-chain programs executed; the code of Agave's compiler ran N %, the interpreter N %.
> The rest of Fang, also what spreads the transactions over the cores, is tested, not proved.
>
> This is the replay of recorded blocks, not a validator. They lay ready on the disk, and Fang starts on the
> next blocks before their turn; the others only take them apart. Not in it: network, shreds, votes, snapshots,
> RPC, the accounts that the hour does not touch, the end of an epoch.
> `research/one-hour` has the rules, the code, the tools that build the hour from public
> archives, and every run.

The main page of this folder:

> **Emberdancer was first, with N seconds for the whole hour; Fang needed N seconds, Agave 4.5.1 needed N seconds.** Fang was N times as fast as Agave: the median of N rounds, the smallest N, the largest N.
>
> |  | seconds for the hour | until everything was cleaned, too | times as fast as Agave | per block | most memory |
> |---|---:|---:|---:|---:|---:|
> | **Emberdancer** | **N** |  | N (N to N) | N ms | N GB |
> | Fang | N | N | N (N to N) | N ms | N GB |
> | Agave 4.5.1 | N | N | N | N ms | N GB |
>
> AMD Ryzen 9 7950X3D, Linux under Windows (WSL2). Everything on the clock ran on 16 of the PC's 32 hardware threads. Medians of N rounds; in brackets the smallest and the largest ratio within a round. Every run was right: N bank hashes and N receipts in each. For Emberdancer a receipt means error, fee and units.

The same page about the second closed hour:

> The rules say that another closed hour is opened behind the race, whatever came out of it: N slots behind slot N, N. Agave and Fang replayed it once each, with the same frozen programs.

## Fang is slower than Agave

The front page of the repository:

> ### One hour on several cores
>
> We also replayed N consecutive slots, N of mainnet with N
> transactions, with Agave 4.5.1, Fang and Emberdancer, on 16 of the PC's 32 hardware threads. This is a newer Fang, for several cores.
> This time nothing was compiled before the clock, and the whole way of a block was on it: reading it
> from the disk, checking, running, hashing, making it final.
>
> **Emberdancer was first, with N seconds for the whole hour; Agave 4.5.1 needed N seconds, Fang needed N seconds.** Fang was slower than Agave, N times as fast: the median of N rounds, the smallest N, the largest N.
> Every run was right: N bank hashes and N receipts in each. For Emberdancer a receipt means error, fee and units.
>
> The machine code that Fang's compiler made was read by the proved checker before it ran.
> In the raced hour N of N programs got it, and it ran N % of all instructions that on-chain programs executed; the code of Agave's compiler ran N %, the interpreter N %.
> The rest of Fang, also what spreads the transactions over the cores, is tested, not proved.
>
> This is the replay of recorded blocks, not a validator. They lay ready on the disk, and Fang starts on the
> next blocks before their turn; the others only take them apart. Not in it: network, shreds, votes, snapshots,
> RPC, the accounts that the hour does not touch, the end of an epoch.
> `research/one-hour` has the rules, the code, the tools that build the hour from public
> archives, and every run.

The main page of this folder:

> **Emberdancer was first, with N seconds for the whole hour; Agave 4.5.1 needed N seconds, Fang needed N seconds.** Fang was slower than Agave, N times as fast: the median of N rounds, the smallest N, the largest N.
>
> |  | seconds for the hour | until everything was cleaned, too | times as fast as Agave | per block | most memory |
> |---|---:|---:|---:|---:|---:|
> | **Emberdancer** | **N** |  | N (N to N) | N ms | N GB |
> | Agave 4.5.1 | N | N | N | N ms | N GB |
> | Fang | N | N | N (N to N) | N ms | N GB |
>
> AMD Ryzen 9 7950X3D, Linux under Windows (WSL2). Everything on the clock ran on 16 of the PC's 32 hardware threads. Medians of N rounds; in brackets the smallest and the largest ratio within a round. Every run was right: N bank hashes and N receipts in each. For Emberdancer a receipt means error, fee and units.

The same page about the second closed hour:

> The rules say that another closed hour is opened behind the race, whatever came out of it: N slots behind slot N, N. Agave and Fang replayed it once each, with the same frozen programs.

## A run of Fang is wrong

The front page of the repository:

> ### One hour on several cores: Fang made a mistake
>
> We also replayed N consecutive slots, N of mainnet with N
> transactions, with Agave 4.5.1, Fang and Emberdancer, on 16 of the PC's 32 hardware threads. This is a newer Fang, for several cores. The rules
> say that a contestant with one wrong run gets no time, so there is none for Fang.
>
> **Emberdancer was first, with N seconds for the whole hour; Agave 4.5.1 needed N seconds.** **Fang was wrong, so it has no time.** Round N, Fang: `THE FIRST DIFFERENCE, AS THE PROGRAM PRINTS IT`.
>
> [what was wrong, and why, as soon as that is known]
>
> This is the replay of recorded blocks, not a validator. They lay ready on the disk, and Fang starts on the
> next blocks before their turn; the others only take them apart. Not in it: network, shreds, votes, snapshots,
> RPC, the accounts that the hour does not touch, the end of an epoch.
> `research/one-hour` has the rules, which were frozen before anybody replayed these blocks,
> the code as it ran, the tools that build the hour from public archives, and every run.

The main page of this folder:

> **Emberdancer was first, with N seconds for the whole hour; Agave 4.5.1 needed N seconds.** **Fang was wrong, so it has no time.** Round N, Fang: `THE FIRST DIFFERENCE, AS THE PROGRAM PRINTS IT`.
>
> |  | seconds for the hour | until everything was cleaned, too | times as fast as Agave | per block | most memory |
> |---|---:|---:|---:|---:|---:|
> | **Emberdancer** | **N** |  | N (N to N) | N ms | N GB |
> | Agave 4.5.1 | N | N | N | N ms | N GB |
> | Fang | **wrong** |  |  |  |  |
>
> AMD Ryzen 9 7950X3D, Linux under Windows (WSL2). Everything on the clock ran on 16 of the PC's 32 hardware threads. Medians of N rounds; in brackets the smallest and the largest ratio within a round. N of N runs was not right; what the program said stands above. For Emberdancer a receipt means error, fee and units.

The same page about the second closed hour:

> The rules say that another closed hour is opened behind the race, whatever came out of it: N slots behind slot N, N. Fang had made a mistake in the raced hour. So its repaired program was frozen again and raced here by the same rules; the result above stays as it is.

## A run of Emberdancer is wrong

The front page of the repository:

> ### One hour on several cores
>
> We also replayed N consecutive slots, N of mainnet with N
> transactions, with Agave 4.5.1, Fang and Emberdancer, on 16 of the PC's 32 hardware threads. This is a newer Fang, for several cores.
> This time nothing was compiled before the clock, and the whole way of a block was on it: reading it
> from the disk, checking, running, hashing, making it final.
>
> **Fang was first, with N seconds for the whole hour; Agave 4.5.1 needed N seconds.** Fang was N times as fast as Agave: the median of N rounds, the smallest N, the largest N. **Emberdancer was wrong, so it has no time.** Round N, Emberdancer: `THE FIRST DIFFERENCE, AS THE PROGRAM PRINTS IT`.
> N of N runs was not right; what the program said stands above. For Emberdancer a receipt means error, fee and units.
>
> The machine code that Fang's compiler made was read by the proved checker before it ran.
> In the raced hour N of N programs got it, and it ran N % of all instructions that on-chain programs executed; the code of Agave's compiler ran N %, the interpreter N %.
> The rest of Fang, also what spreads the transactions over the cores, is tested, not proved.
>
> This is the replay of recorded blocks, not a validator. They lay ready on the disk, and Fang starts on the
> next blocks before their turn; the others only take them apart. Not in it: network, shreds, votes, snapshots,
> RPC, the accounts that the hour does not touch, the end of an epoch.
> `research/one-hour` has the rules, the code, the tools that build the hour from public
> archives, and every run.

The main page of this folder:

> **Fang was first, with N seconds for the whole hour; Agave 4.5.1 needed N seconds.** Fang was N times as fast as Agave: the median of N rounds, the smallest N, the largest N. **Emberdancer was wrong, so it has no time.** Round N, Emberdancer: `THE FIRST DIFFERENCE, AS THE PROGRAM PRINTS IT`.
>
> |  | seconds for the hour | until everything was cleaned, too | times as fast as Agave | per block | most memory |
> |---|---:|---:|---:|---:|---:|
> | **Fang** | **N** | N | N (N to N) | N ms | N GB |
> | Agave 4.5.1 | N | N | N | N ms | N GB |
> | Emberdancer | **wrong** |  |  |  |  |
>
> AMD Ryzen 9 7950X3D, Linux under Windows (WSL2). Everything on the clock ran on 16 of the PC's 32 hardware threads. Medians of N rounds; in brackets the smallest and the largest ratio within a round. N of N runs was not right; what the program said stands above. For Emberdancer a receipt means error, fee and units.

The same page about the second closed hour:

> The rules say that another closed hour is opened behind the race, whatever came out of it: N slots behind slot N, N. Agave and Fang replayed it once each, with the same frozen programs.

## Fang is first, but its housekeeping ends more than 1 % later than its last bank hash

The front page of the repository:

> ### One hour on several cores
>
> We also replayed N consecutive slots, N of mainnet with N
> transactions, with Agave 4.5.1, Fang and Emberdancer, on 16 of the PC's 32 hardware threads. This is a newer Fang, for several cores.
> This time nothing was compiled before the clock, and the whole way of a block was on it: reading it
> from the disk, checking, running, hashing, making it final.
>
> **Fang was first, with N seconds for the whole hour; Emberdancer needed N seconds, Agave 4.5.1 needed N seconds.** Fang was N times as fast as Agave: the median of N rounds, the smallest N, the largest N.
> Every run was right: N bank hashes and N receipts in each. For Emberdancer a receipt means error, fee and units.
>
> The machine code that Fang's compiler made was read by the proved checker before it ran.
> In the raced hour N of N programs got it, and it ran N % of all instructions that on-chain programs executed; the code of Agave's compiler ran N %, the interpreter N %.
> The rest of Fang, also what spreads the transactions over the cores, is tested, not proved.
>
> This is the replay of recorded blocks, not a validator. They lay ready on the disk, and Fang starts on the
> next blocks before their turn; the others only take them apart. Not in it: network, shreds, votes, snapshots,
> RPC, the accounts that the hour does not touch, the end of an epoch.
> `research/one-hour` has the rules, the code, the tools that build the hour from public
> archives, and every run.

The main page of this folder:

> **Fang was first, with N seconds for the whole hour; Emberdancer needed N seconds, Agave 4.5.1 needed N seconds.** Fang was N times as fast as Agave: the median of N rounds, the smallest N, the largest N.
>
> |  | seconds for the hour | until everything was cleaned, too | times as fast as Agave | per block | most memory |
> |---|---:|---:|---:|---:|---:|
> | **Fang** | **N** | N | N (N to N) | N ms | N GB |
> | Emberdancer | N |  | N (N to N) | N ms | N GB |
> | Agave 4.5.1 | N | N | N | N ms | N GB |
>
> The housekeeping of Fang ended more than 1 % later than its last bank hash, so the times of Agave and Fang here are those until everything was done, as the rules want it. AMD Ryzen 9 7950X3D, Linux under Windows (WSL2). Everything on the clock ran on 16 of the PC's 32 hardware threads. Medians of N rounds; in brackets the smallest and the largest ratio within a round. Every run was right: N bank hashes and N receipts in each. For Emberdancer a receipt means error, fee and units.

The same page about the second closed hour:

> The rules say that another closed hour is opened behind the race, whatever came out of it: N slots behind slot N, N. Agave and Fang replayed it once each, with the same frozen programs.
