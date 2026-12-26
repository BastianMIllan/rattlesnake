# Emberdancer on these blocks

[Emberdancer](https://github.com/emberian/emberdancer) is an execution and replay engine in C, a fork of [Firedancer](https://github.com/firedancer-io/firedancer) that compiles programs with [trjitt](https://github.com/emberian/trjitt). No number of it is one of Firedancer itself. [`../../one-hour/emberdancer`](../../one-hour/emberdancer/README.md) describes it and how it ran over the hour of mainnet.

It is a program of its own and cannot run inside the replay program of the hour. So [`run.sh`](run.sh) starts its own test for several tiles, `test_replay_multitile`, over the window, reads what the test printed, and prints a result as the replay programs of the hour print it. That makes it a contestant of [`../race.py`](../race.py). The script is the same file in [`../../defi-braid`](../../defi-braid/emberdancer) and [`../../complected-defi-race`](../../complected-defi-race/emberdancer).

## Build it

Emberdancer from commit `9c880c2` on reads a window by itself (`--archive`, `--receipts`), so no patch is needed, unlike the two versions that ran over the hour.

```sh
git clone https://github.com/emberian/emberdancer && cd emberdancer
./deps.sh && make -j test_replay_multitile             # as its README says; the test lands under build/
```

and `libleansvm_jit.so` of trjitt as [its page](https://github.com/emberian/trjitt/blob/main/docs/running-block-race.md) says. Then, in this folder's parent:

```sh
EMBERDANCER_DIR=/path/to/emberdancer TRJITT_LIB=/path/to/libleansvm_jit.so ./setup.sh emberdancer    # three links in bin/
./race.py WINDOW agave fang emberdancer
```

It needs room for a file system of 24 GB in memory, with pages of 2 MB if Linux has them free, and a kernel that lets a user make name spaces (`unshare -U`); where that is not allowed, its tiles run as threads of one process with their workspaces in `/dev/shm`. The first run over a window converts it once with [`convert.py`](../../one-hour/emberdancer/convert.py) of the hour, into `work/`.

## What its clock covers

The clock of its test starts and stops where the others do: when the first block is handed over, and when the last bank hash has been compared. [The table of the hour](../../one-hour/emberdancer/README.md#what-each-clock-covers) says part by part what is on it, and it holds here with the settings of [`run.sh`](run.sh). What differs from Agave and Fang:

- **Its receipts are compared by error, fee and units**, on one of the 16 hardware threads if `--judge-cpus` is not passed on, and beside them if it is. The judge of the hour also compares the balance of the payer, the log, inner instructions, return data and loaded addresses.
- **The accounts of the start lie in the cache of its database, and its memory is taken before the clock starts**, as its author runs it. Agave and Fang read the accounts from files and take memory while they run.
- **It works ahead, but little.** With `--early 1` it runs transactions before their turn, and unlike the versions that ran over the hour also some of the next block: over these windows it began 238 to 2,739 of them and could use 3 to 41. Fang starts transactions of up to three of the next blocks.
- **"Most memory" is what its test counts of its workspaces**, which with these settings is nearly what they reserve, not what the blocks need.
- **It does not run the on-chain token programs for their usual instructions.** With `--token-fastpath 1`, as over the hour, it runs them in C of its own. In DeFi Braid the script turns that off, because the token program there is not one of the two. In the Complected DeFi Race the transfers of SPL Token and Token-2022 go that way.
- **These blocks have no certificates**, so no block becomes final while the test runs, and the script gives it room for a bank per block (`--live-slots`).

`emberdancer-paths` in [`../contestants.txt`](../contestants.txt) turns its kept paths on, and `emberdancer-warm` starts with the native code of all programs, which a run before the timed one has written to a file. Both are controls. `--early=0` behind the window turns its early runs of transactions off.

## What the script checks

A run is right if the test ended well and printed `pass`, if it compared as many receipts as the window has transactions and found none different and none missing, and if the hash over its bank hashes is the SHA-256 over the bank hashes of `slots.idx`, which the script computes itself. The line `RESULT` has the SHA-256 of the test program and of the library.
