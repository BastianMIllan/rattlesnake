# Complected DeFi Race: blocks of a price crash, run by the programs that are deployed on mainnet

> **Made-up blocks, and no times.** The programs here are the ones of mainnet, byte for byte. The pools, the traders and every transaction are made from a seed. This folder has the blocks, their checks and the way to race on them; it has no result of a race. It was contributed by the author of [Emberdancer](https://github.com/emberian/emberdancer) and [trjitt](https://github.com/emberian/trjitt), who is a contestant in the other races of this repository, and it comes from [trjitt's repository](https://github.com/emberian/trjitt/tree/main/scripts/complected-defi-race). So please check it rather than trust it: the judge is the one of [`../one-hour`](../one-hour).

The [hour of mainnet](../one-hour) is the right measure for an ordinary day. This folder adds the other day: blocks of a price crash, in which most of the work goes through a few pools and one transaction touches three venues. Each block brings new prices, changed reserves, moved quotes, used nonces, and accounts that are opened and closed within one transaction, and a later trade sees what the earlier ones left.

What runs is not written for it. Nine programs are fetched from mainnet and checked by SHA-256: SPL Token, Token-2022, Associated Token, Memo, Raydium CPMM, Orca Whirlpool, Meteora DLMM, pump.fun and its fee program, 26 MB of code with the memory accesses, the 128-bit arithmetic and the depth of calls that they really have. The tenth is a small router in [`router/`](router), in source. The generator writes pool accounts in the layouts of the deployed programs, and those programs are what checks them.

The blocks are a window in the [format of the hour](../one-hour/data/FORMAT.md). So the same replay programs replay them, the same judge compares every bank hash and every receipt, and the same script runs a race: nothing of that is copied or changed here. Its neighbour [`../defi-braid`](../defi-braid) asks a similar question with four small programs that are all in source.

## What is in the blocks

Two sets were made from the public seed `0x5eed202612240001`. Both are open: they are for building and for trying, not for a race that counts ([`RULES.md`](RULES.md)).

| blocks | transactions | with a durable nonce | failed, and have to fail in the same way | compute units |
|---:|---:|---:|---:|---:|
| 64 | 76,190 | 2,904 | 20,759 | 2,882,018,697 |
| 512 | 613,810 | 22,940 | 168,689 | 23,057,846,768 |

They begin behind slot 484,000,000 of a made-up chain, in epoch 1120, with the features of mainnet in that epoch. Of the 76,190 transactions of the short set, 53,819 are version 0 with lookup tables. The largest transaction has 749 bytes and names 37 accounts.

The state has five tokens (one of them of Token-2022 with a transfer fee of 1%), twelve pools of three venues, four bonding curves, 320 traders and bots and 16 market makers. The price of SOL falls by 10% within 25 slots, wins back most of it in the next 50, and falls again 100 slots after the first time, which only a window of more than 100 blocks shows. Every transaction is built from the state that its sender would have seen, and executed at once, so later traders meet the prices that earlier ones left. The 64 blocks, by kind:

| kind | transactions | failed | units each | share of the units |
|---|---:|---:|---:|---:|
| 1 arbitrage | 12,488 | 23.3% | 84,635 | 36.7% |
| 2 hot pools | 24,969 | 64.3% | 39,706 | 34.4% |
| 3 shared slab | 7,485 | 5.0% | 686 | 0.2% |
| 4 payer bursts | 14,886 | 3.2% | 643 | 0.3% |
| 5 deep math | 10,013 | 3.0% | 52,866 | 18.4% |
| 6 account churn | 6,349 | 10.0% | 45,619 | 10.0% |
| all | 76,190 | 27.2% | 37,827 | 100% |

1. **Arbitrage.** One transaction goes around a cycle of two or three venues through the router: Raydium CPMM and Whirlpool, or Whirlpool, CPMM with a Token-2022 token, and DLMM. Each leg spends what the last one brought in. It joins the locks of pools that have nothing else in common.
2. **Hot pools.** Pools are drawn by Zipf's law. Four in five bots read the reserves of two venues, search the best size and give up if there is none. They lock pools, vaults and tick arrays for writing either way. The others swap directly against a price from the start of the slot and fail in the venue's own check of slippage. One router transaction in three also locks a referral account that nobody reads or writes.
3. **Shared slab.** Sixteen makers write their own 64-byte cells of one account. The account conflicts, no byte does.
4. **Payer bursts.** Eight to sixteen transactions of one fee payer in a row, up to four of them with durable nonces.
5. **Deep math.** Large trades that cross many ticks or bins, and trades on bonding curves with their fee program.
6. **Account churn.** Create a wrapped SOL account, fund it, swap out of it, close it.

The weights of the kinds are constants at the top of [`generator/src/traffic.rs`](generator/src/traffic.rs).

## How the window is made, and how it is checked

[`generate.sh`](generate.sh) does it in six steps and writes three folders.

1. `storm-gen make` builds the transactions one by one in Agave's own `Bank`, with the crates of Agave 4.5.1 as published. It writes them twice: as an unsealed window, and as a **fixture**, a plain file of the same signed transactions with the results of that bank ([below](#the-fixture)). In the window a transaction that conflicts with one before it in the entry closes the entry, and no transaction is moved.
2. [`parenthash.py`](../one-hour/data/parenthash.py) of the hour computes the bank hash before the first block again from the files.
3. `bin/agave --engine=serial --record`, the replay program of the hour, replays the window on one core. Its bank hashes and receipts are written into the window, and the window is sealed. They are what "right" means below: there is no chain to compare with.
4. [`reread`](../one-hour/data/README.md), which shares no code with a replay program, reads every block again: signatures, the chain of hashes, lookups, nonces, fees, the balance of every payer.
5. [`verify_receipts.py`](verify_receipts.py), in plain Python, checks the fixture and every signature in it.
6. [`compare_window.py`](compare_window.py) reads the blocks of the window by itself and compares them with the fixture, transaction by transaction at the same place: the signed bytes, the accounts before the first block, the SHA-256 of every program, and the four fields that both kinds of receipt have (error, fee, balance of the payer, units).

So the results in the window come from two programs that agree: the bank in which the generator built the transactions, and the replay program of the hour, which read them from the files. On the short set all 76,190 signed transactions are the same bytes in the fixture and in the window, and all 76,190 receipts agree in the four fields.

Step 5 and 6 are done a second time for the fixture as trjitt's repository publishes it, `WINDOW.seeded`: there the blockhash of a slot comes from the seed and not from the entries, so that an engine without blocks can run it. In the short set 1,231 of its transactions are the same bytes as in the window, 74,959 differ only in the blockhash that they name and in their signature, and every receipt is the same.

**Does the comparison notice mistakes?** [`audit_window.py`](audit_window.py) changes one byte at a time in a copy: of a signed transaction in the fixture, of a payer in the seeded fixture, and of each of the four fields of a receipt in the window. Each of the six has to be refused, with the right complaint at the right place. For the judge of the replay itself, `bin/agave WINDOW --slots=4 --audit` changes every field of every receipt once ([`../one-hour/replay`](../one-hour/replay/README.md#planted-errors)).

**What repeats.** The same seed gives the same signed transactions, the same bank hashes and the same receipts. The file of the bank before the first block is written by Agave as a snapshot, and its bytes can differ from one run to the next. So a series keeps one sealed window and names the SHA-256 of its `SHA256SUMS`.

## The fixture

The fixture is the form in which the suite can be run without any block: accounts, then slots of signed transactions. `storm-gen replay` runs it through Agave's bank from the files, and `verify_receipts.py run` judges such a run. All numbers are little endian.

`fixture.json`: seed, slots, features, the programs with address, file and SHA-256, and the SHA-256 of the other files.

`accounts.bin`: `STORMACC`, u32 count, then per account: executable (u8), address (32), owner (32), lamports (u64), data length (u64), data. The ELF of an upgradeable program is not in it but in the folder of the programs.

`slots.bin`: `STORMSLT`, u32 count, then per slot:

| | |
|---|---|
| 40 bytes | clock sysvar: slot, epoch start time, epoch, leader schedule epoch, time |
| 32 | the latest blockhash while the slot runs |
| u32 | transactions |
| each | kind (u8, 1 to 6, for statistics only), length (u16), the transaction in Solana's wire format |

`oracle/receipts.bin`: 40 bytes per transaction.

| at | |
|---|---|
| 0 | length of the error, 0 for success |
| 1 | the error, bincode of `TransactionError`, zeros behind it |
| 16 | fee (u64) |
| 24 | balance of the fee payer afterwards (u64) |
| 32 | compute units (u32) |
| 36 | kind, not judged |

`oracle/slots.json` has, per slot, a SHA-256 over the accounts that the slot changed: those that a transaction of the slot named writable and whose lamports, owner or data are not those of its beginning, sorted by address, each as address (32), owner (32), lamports (u64), data length (u64), data. An account that is gone has zeros for owner, lamports and length. `oracle/effects.bin` says which 64-byte pieces of them each transaction changed.

A run of an engine over a fixture is a folder with `receipts.bin`, in the same 40 bytes, and `slots.txt`: a line per slot with slot, transactions, units, changed accounts and that SHA-256 in hex. Three things are easy to miss in an engine: a failed transaction still pays its fee and still advances its nonce; a message counts the writable accounts of all its lookup tables first, then the read-only ones of all; and when a slot closes an account and opens it again, only the end counts. `verify_receipts.py stats FIXTURE` prints what is in a fixture and how its transactions depend on each other.

## How a run is judged

By the judge of the hour, unchanged ([`../one-hour`](../one-hour/README.md#how-a-run-is-judged)): after every block the bank hash must be the recorded one, and every transaction has a receipt with its error, fee, balance of the payer, compute units, log, inner instructions, return data and addresses from lookup tables. One difference and the run is not right, and a contestant with such a run gets no time.

Emberdancer runs in its own test and hands out less: its receipts are compared by error, fee and units, and the hash over its bank hashes with the one over those of the window ([`emberdancer/`](emberdancer/README.md)).

## Results

None here. The contestants were run over the 64 blocks on the machine that built them, to see that they are right, and for nothing else:

| | bank hashes | receipts |
|---|---:|---:|
| Agave 4.5.1, on one core and on eight | 64 of 64 | 76,190 of 76,190 |
| Fang, with its checker (`RS_CHECKED=2`) | 64 of 64 | 76,190 of 76,190 |
| Emberdancer `b18d0cd` with trjitt | 64 of 64, by their hash | 76,190 of 76,190, by error, fee and units |

Fang's checker was asked about the machine code of all ten programs and accepted all ten. Emberdancer `b18d0cd` was right in each of eleven runs: with and without early runs, with kept paths, and with programs compiled before. **An older version of it, `d1d80fe` of the same day with an older trjitt, was wrong here in both of its runs**, in the units of some transactions and then in a bank hash, once in block 21 and once in block 60. On DeFi Braid the same version was right. Which change repaired it was not looked for.

A race on such blocks should have its rules written down before it is run, and should be run on blocks that nobody has seen: [`RULES.md`](RULES.md) is a proposal for them.

## What it does not show

- **The traffic is invented.** The kinds are taken from mainnet, their mix is a choice. An engine can be fast here and slow on a real day, or the other way round.
- **Ten programs, not 1,500.** Loading and compiling programs hardly count here, and the account database is small.
- **The pools are fresh.** They have simple, regular liquidity. Prices and depths are plausible, not observed. There are no liquidations of loans and no order book program; the slab is a small stand-in.
- **Two of the kinds are nearly free.** Kinds 3 and 4 are 29% of the transactions and 0.5% of the units. They measure what surrounds a program, not the program.
- **The settings are not made for these blocks.** Those of Agave and Fang in [`contestants.txt`](contestants.txt) are the ones of the hour, chosen on blocks of mainnet. Nobody has looked for better ones here, for any contestant.
- **The blocks lie ready**, as in the hour: every contestant can read the next blocks ahead, and Fang starts their transactions early. At the tip of a chain there is no next block.
- **No certificates, no votes, no border of an epoch, no skipped slot**, and one leader after the other from a made-up set of eight validators.
- **It is the replay part of a validator**, not a validator: no network, no shreds, no consensus, no block production, no snapshots, no history for RPC.
- **The results are Agave's.** If Agave 4.5.1 computes something wrongly in these blocks, every right run computes it wrongly in the same way.
- **The programs will be upgraded.** [`programs.sha256`](programs.sha256) pins the files as they were deployed on 26 December 2026. After an upgrade the chain no longer has a pinned file, and it has to come from an archive or an older snapshot; its SHA-256 decides, not where it came from. No deployed program is in this repository.

## Do it yourself

You need Linux on x86-64, 18 hardware threads or more for a race as in the hour (16 for the replay, the others for the judge), 16 GB of memory, Rust 1.100.1, Python 3.10 with the package `cryptography` (without it the signatures of the fixture are not checked, and the script says so), libzstd, `cargo-build-sbf` with the platform tools v1.53 (`cargo install --locked cargo-build-sbf --version 4.0.0`), a network for the nine programs, and what [`../one-hour/setup.sh`](../one-hour/setup.sh) names. Fang also needs Bazel and Rattle, as the hour does.

```sh
./setup.sh                                    # 1. the ten programs, the generator, and from ../one-hour: agave, reread, spin.so, and fang if there is Bazel
./generate.sh                                 # 2. windows/complected: 64 blocks from the public seed, with the results of stock Agave 4.5.1, checked
./generate.sh windows/long 512                #    or 512 blocks, or another seed: ./generate.sh windows/other 64 0x0123456789abcdef
./race.py windows/complected --rounds=1       # 3. Agave and Fang once each, every run judged. Without --rounds=1: five rounds in turns, then the table
./race.py windows/complected agave-one-core agave-spin agave-warm fang-warm --out=results/mine-controls.jsonl   # the controls; a file of their own, because their table has another base
../one-hour/results/table.py results/mine.jsonl                                                            # the table again
./audit_window.py windows/complected.fixture windows/complected windows/complected.seeded                 # six planted mistakes, each has to be found
```

[`race.py`](race.py) starts [`../one-hour/replay/race.py`](../one-hour/replay/README.md) with the contestants and the folders of this one; all its options work, also `--cpus`, `--judge` and `--slots`. Emberdancer becomes a contestant with `./setup.sh emberdancer`: [`emberdancer/`](emberdancer/README.md).

**What was tested of this.** On one server (AMD EPYC, 48 hardware threads, Debian 13), in a copy of this repository without its history: `setup.sh` fetched the nine programs from the public node, built the router to the pinned SHA-256, the generator, and through `../one-hour/setup.sh` the tools for the data and Agave; Fang was a program built before on the same machine from commit `94b49cf` of this repository, not from the newest one. `generate.sh` made the 64 blocks, and `audit_window.py` found its six mistakes. `race.py --rounds=1` ran Agave, Fang and Emberdancer. The 512 blocks were not made again here: their row in the table is from the generator in trjitt's repository, from which this one differs in where it reads two files. The machine was busy with other work, so no time of these runs means anything, and none is written down here.

## What is here

| | |
|---|---|
| [`RULES.md`](RULES.md) | a proposal for the rules of a race on such blocks |
| [`setup.sh`](setup.sh), [`generate.sh`](generate.sh) | fetch and build everything; make and check a window |
| [`race.py`](race.py), [`contestants.txt`](contestants.txt) | the race script of the hour with the contestants of this folder, and their settings |
| [`programs.sha256`](programs.sha256), [`fetch_programs.py`](fetch_programs.py) | the pinned programs, and how they are fetched from a public RPC node |
| [`router/`](router) | the one program that is not from mainnet: a router, a bot that reads reserves, and a slab of quotes. No dependencies |
| [`generator/`](generator) | `storm-gen`: the state, the transactions, the fixture and the window |
| [`state/`](state) | the features of mainnet in epoch 1120, and eight accounts of mainnet that serve as templates or that every trade on a bonding curve names |
| [`verify_receipts.py`](verify_receipts.py), [`compare_window.py`](compare_window.py), [`audit_window.py`](audit_window.py) | the checks of the fixture, of the window against it, and of these checks |
| [`emberdancer/`](emberdancer/README.md) | Emberdancer as a contestant: a script around its own test |

## Licence

Our files are under Apache-2.0, like this repository. The generator links the crates of Agave 4.5.1 as published; its files that write the bank and the blocks follow those of [`../defi-braid/generator`](../defi-braid/generator). No deployed program is copied here: `setup.sh` fetches them from the chain, and each stays under its own licence. [`state/accounts.json`](state/accounts.json) has the data of eight accounts of mainnet and [`state/mainnet-epoch-1120-features.json`](state/mainnet-epoch-1120-features.json) its feature accounts with their activation slots; both are public data of the Solana network. The genesis certificate comes from [`../block-race/replay/chain`](../block-race/replay/chain).
