# DeFi Braid: 64 made-up blocks in which the trades depend on each other

> **Made-up blocks, and no times.** Nothing in these blocks happened on a chain. Four small programs, written for this folder, trade through 24 pools, and a generator writes the state and the transactions. This folder has the blocks, their check and the way to race on them; it has no result of a race. It was contributed by the author of [Emberdancer](https://github.com/emberian/emberdancer) and [trjitt](https://github.com/emberian/trjitt), who is a contestant in the other races of this repository. So please check it rather than trust it: everything is built from the source here, and the judge is the one of [`../one-hour`](../one-hour).

The [hour of mainnet](../one-hour) shows what an engine does on an ordinary day: its blocks have 19 million compute units on average and 47 million at most, and much of their work does not depend on other work in the same block. DeFi Braid is a block of the other kind, made on purpose. Each of its 64 blocks has 950 transactions and about 61 million compute units, and nearly all of them trade through the same 24 pools: swaps on two hot pools, routes through two or three pools, and bots that read three pools and mostly give up. A replay engine finds few transactions here that it can run without waiting for another one.

The blocks are a window in the [format of the hour](../one-hour/data/FORMAT.md). So the same replay programs replay them, the same judge compares every bank hash and every receipt, and the same script runs a race: nothing of that is copied or changed here.

Its neighbour [`../complected-defi-race`](../complected-defi-race) asks the same question with the programs that are deployed on mainnet. Here everything that runs is in source and small enough to read, and can be changed: more pools, other mixes, heavier bots.

## What is in the blocks

| | |
|---|---:|
| blocks | 64, slots 484,000,001 to 484,000,064 of a made-up chain, epoch 1120, none skipped |
| transactions | 60,800, 950 in every block |
| of them version 0 with lookup tables, legacy | 49,920, 10,880 |
| of them with a durable nonce | 7,680 |
| of them failed, and have to fail in the same way | 27,777 |
| signatures | 61,788 |
| entries | 13,131 |
| compute units | 3,909,973,169: 61.1 million per block, 60.1 at least, 62.2 at most |
| accounts that exist before the first block | 14,783, 2.6 MB |
| SHA-256 of `blocks.bin` | `cd7ae8cf53f1ed3171535b53b84c4abdb370918dfda06f0b22273b7a4977e0f0` |
| SHA-256 of `slots.idx`, which has the bank hashes | `788acda0eafc2181f61021ab99202566aff4da2079249c1af6f9dea35b3ecb56` |
| SHA-256 of `receipts.bin` | `8dbd2f17ce2109a74f668077f12f6a2ca119697152882bb162fea602887efcee` |

A block is made of four kinds of transactions ([`generator/src/workload.rs`](generator/src/workload.rs)):

| per block | | what it does |
|---:|---|---|
| 100 | swaps | one pool each, eight of ten on the two hot pools |
| 180 | routes | two or three pools in one transaction. What one hop brought in, the next one spends, so the locks of pools that have nothing else in common are joined |
| 120 | bots with a durable nonce | read three pools, search the best size for a trade around them, and stop with an error if no size pays. Seven of twelve are made to find nothing |
| 550 | bots, version 0 | the same search. One in six trades the cycle through three inner calls if it pays; the others only read |

The failed transactions are 24,760 bots that found no cycle that pays, 1,330 routes and swaps that brought in less than their minimum, and 1,687 bots that ran out of compute units. A failed transaction still pays its fee and still advances its nonce.

Three more things are in the blocks because mainnet has them. A swap can name one of 16 relayer accounts writable, and most such transactions leave the account as it was: they wait for each other for no reason. The transactions are packed into entries in which no two conflict, as a leader packs them. And 120 transactions of every block advance a durable nonce, each in an account of its own.

## The programs

All four are in [`programs/`](programs), in Rust without the standard library and without any crate but [`braid-abi`](programs/braid-abi), which has the entry point, the system calls and the arithmetic.

| | |
|---|---|
| [`braid-token`](programs/braid-token) | a token program with a transfer fee, in the manner of SPL Token and of the transfer-fee extension of Token-2022. It is neither of them |
| [`braid-venues`](programs/braid-venues) | three kinds of pools in one program: constant product with a ring of 32 price observations, concentrated liquidity over 32 ticks, and liquidity in 40 bins with a fee that grows with volatility. Every swap reads the clock and calls the token program twice, once signed by a program address |
| [`braid-router`](programs/braid-router) | routes through two or three pools: router, venue, token program, three calls deep. It reads what a hop returned and hands it to the next one |
| [`braid-arb`](programs/braid-arb) | the bot: copies three pools of 1,536 bytes, searches in 128-bit arithmetic over the three curves (65,000 to 95,000 compute units), and stops or trades |

They are models. A pool here has 1,536 bytes and one account; a pool of a deployed program has tick arrays, bitmaps, oracles and ten years of code. [`../complected-defi-race`](../complected-defi-race) runs those.

## How the window is made, and how it is checked

[`generate.sh`](generate.sh) does it in four steps.

1. `defi-braid-gen` builds the bank before the first block with Agave's own `Bank`: slot 484,000,000 of a chain with eight validators, the features of mainnet in epoch 1120 with their activation slots, and the genesis certificate of Alpenglow. It writes that bank as Agave writes a snapshot, then the accounts and the blocks. All keys, amounts and choices come from fixed seeds in the source.
2. [`parenthash.py`](../one-hour/data/parenthash.py) of the hour computes the bank hash before the first block again from the files.
3. `bin/agave --engine=serial --record`, the replay program of the hour with the crates of Agave 4.5.1 as published, replays the window on one core. Its bank hashes and receipts are written into the window, and the window is sealed. They are what "right" means below: there is no chain to compare with.
4. [`reread`](../one-hour/data/README.md), which shares no code with a replay program, reads every block again: signatures, the chain of hashes, lookups, nonces, fees, the balance of every payer.

**What repeats.** Two runs of `generate.sh` on the same machine gave the same blocks, accounts, bank hashes and receipts, byte for byte, with the hashes in the table above. The bank hashes cover the four programs, so they also say that your platform tools built the same code. What differed is the snapshot of the bank before the first block: Agave does not write its header and its status cache in the same order every time. The bank hash of that block is the same. So a series keeps one sealed window and names the SHA-256 of its `SHA256SUMS`.

## How a run is judged

By the judge of the hour, unchanged ([`../one-hour`](../one-hour/README.md#how-a-run-is-judged)): after every block the bank hash must be the recorded one, and every transaction has a receipt with its error, fee, balance of the payer, compute units, log, inner instructions, return data and addresses from lookup tables. One difference and the run is not right, and a contestant with such a run gets no time.

Emberdancer runs in its own test and hands out less: its receipts are compared by error, fee and units, and the hash over its 64 bank hashes with the one over those of the window ([`emberdancer/`](emberdancer/README.md)).

`bin/agave windows/defi-braid --slots=4 --audit` changes every field of every receipt of the first four blocks once and stops if the judge misses one change. [`../one-hour/replay/errors.py`](../one-hour/replay/README.md#planted-errors) plants its errors in a window of these blocks, too.

## Results

None here. The contestants were run over these blocks on the machine that built them, to see that they are right, and for nothing else:

| | bank hashes | receipts |
|---|---:|---:|
| Agave 4.5.1, on one core and on eight | 64 of 64 | 60,800 of 60,800 |
| Fang, with its checker (`RS_CHECKED=2`) | 64 of 64 | 60,800 of 60,800 |
| Emberdancer `b18d0cd` with trjitt | 64 of 64, by their hash | 60,800 of 60,800, by error, fee and units |

Emberdancer was right in each of six runs: with and without early runs, with kept paths, with programs compiled before, and without name spaces. Fang's checker was asked about the machine code of all four programs and accepted all four.

A race on these blocks should have its rules written down before it is run. [`RULES.md`](RULES.md) is a proposal for them.

## What it does not show

- **The traffic is invented.** The kinds are taken from what mainnet does, their mix is a choice, and so is every number in the tables above. An engine can be fast here and slow on a real day, or the other way round.
- **Four programs, not 1,500.** The hour of mainnet runs 1,527 to 1,544 programs and has 2.1 GB of accounts before its first block; here it is four programs and 2.6 MB. Loading and compiling programs, the size of their code in the caches of the processor and the size of the account database hardly count here. With 64 blocks, compiling four programs once is still a visible part of a run: `agave-warm`, `fang-warm` and `emberdancer-warm` are controls for that.
- **The settings are not made for these blocks.** Those of Agave and Fang in [`contestants.txt`](contestants.txt) are the ones of the hour, chosen on blocks of mainnet. Nobody has looked for better ones here, for any contestant.
- **The blocks lie ready**, as in the hour: every contestant can read the next blocks ahead, and Fang starts their transactions early. At the tip of a chain there is no next block.
- **64 blocks are 26 seconds of a chain.** A run takes seconds or less, so one disturbance of the machine is a large part of it. Run many rounds, and look at `foreign` and `stalls` in the lines.
- **No certificates, no votes, no border of an epoch, no skipped slot.** The closing part of every block has no certificate, and all 64 slots lie in one epoch.
- **It is the replay part of a validator**, not a validator: no network, no shreds, no consensus, no block production, no snapshots, no history for RPC.
- **The results are Agave's.** If Agave 4.5.1 computes something wrongly in these blocks, every right run computes it wrongly in the same way.

## Do it yourself

You need Linux on x86-64, 18 hardware threads or more for a race as in the hour (16 for the replay, the others for the judge), 16 GB of memory, Rust 1.100.1, Python 3, `cargo-build-sbf` with the platform tools v1.53 (`cargo install --locked cargo-build-sbf --version 4.0.0`), and what [`../one-hour/setup.sh`](../one-hour/setup.sh) names. Fang also needs Bazel and Rattle, as the hour does.

```sh
./setup.sh                                   # 1. the four programs, the generator, and from ../one-hour: agave, reread, spin.so, and fang if there is Bazel
./generate.sh                                # 2. windows/defi-braid: 64 blocks, with the results of stock Agave 4.5.1, checked
./race.py windows/defi-braid --rounds=1      # 3. Agave and Fang once each, every run judged. Without --rounds=1: five rounds in turns, then the table
./race.py windows/defi-braid agave-one-core agave-spin agave-warm fang-warm --out=results/mine-controls.jsonl   # the controls; a file of their own, because their table has another base
../one-hour/results/table.py results/mine.jsonl                                                           # the table again
bin/agave windows/defi-braid --slots=4 --audit                                                            # does the judge notice a changed receipt?
```

[`race.py`](race.py) starts [`../one-hour/replay/race.py`](../one-hour/replay/README.md) with the contestants and the folders of this one; all its options work, also `--cpus`, `--judge` and `--slots`. Emberdancer becomes a contestant with `./setup.sh emberdancer`: [`emberdancer/`](emberdancer/README.md).

**What was tested of this.** On one server (AMD EPYC, 48 hardware threads, Debian 13), in a copy of this repository without its history: `setup.sh` built the programs, the generator, and through `../one-hour/setup.sh` the tools for the data and Agave; Fang was a program built before on the same machine from commit `94b49cf` of this repository, not from the newest one. `generate.sh` ran twice. `race.py --rounds=1` ran Agave, Fang and Emberdancer, and the audit of the first four blocks found every change. The machine was busy with other work, so no time of these runs means anything, and none is written down here.

## What is here

| | |
|---|---|
| [`RULES.md`](RULES.md) | a proposal for the rules of a race on these blocks |
| [`setup.sh`](setup.sh), [`generate.sh`](generate.sh) | build everything; make and check the window |
| [`race.py`](race.py), [`contestants.txt`](contestants.txt) | the race script of the hour with the contestants of this folder, and their settings |
| [`programs/`](programs) | the four on-chain programs and what they share |
| [`generator/`](generator) | the bank before the first block, the blocks, and the files of the window |
| [`emberdancer/`](emberdancer/README.md) | Emberdancer as a contestant: a script around its own test |

## Licence

Our files are under Apache-2.0, like this repository. The generator links the crates of Agave 4.5.1 as published; no source file of anybody else is copied here. [`generator/mainnet-epoch-1120-features.json`](generator/mainnet-epoch-1120-features.json) lists the feature accounts of mainnet with their activation slots, which is public data of the Solana network, and the genesis certificate comes from [`../block-race/replay/chain`](../block-race/replay/chain).
