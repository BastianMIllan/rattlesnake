# What breaks without the old transaction formats

[SIMD-0646](https://github.com/solana-foundation/solana-improvement-documents/discussions/647) proposes that new blocks stop taking Solana's two old transaction formats, legacy and v0, after at least 180 days for moving to the new one, v1. In its discussion an engineer asks: "How will we ensure this approach doesn't accidentally break people overnight?" So we tried it with real traffic. We took the three hours of mainnet that we had recorded to test our engine, [Fang](../../fang), against Agave, wrote every old transaction in them again as v1, and ran it on the state that the original had met on the chain.

**All 8,275,365 transactions did the same in the new format when every setting was filled in. Two things break:**

1. **Limits that nobody had to set before.** In v1 a limit that is not set is zero. 5,625,344 of these transactions (68%) never set the one for the data of their accounts, and 1,105,456 (13%) never set the one for compute units. If only what the senders had set goes into the new message, all 5,625,344 fail. 5,042,359 of them had worked.
2. **Numbers of instructions.** v1 has fields of its own for the priority fee and the limits, so senders can take out the instructions for the compute budget. Without them, 32,915 of 5,065,164 transactions that had worked fail (0.65%). 97% of these are price updates signed by Pyth Lazer, whose signature check finds the message by the number of an instruction, and that number has changed. With the right numbers they work again, and 757 failures are left.

## What came out

| | every setting filled in | only the settings that the sender had made | without the instructions for the compute budget |
|---|---:|---:|---:|
| written again as v1 | 8,275,365 | 5,625,344, all that lack a limit | 7,392,961, all that have such instructions |
| the same in everything that we compare | 8,275,365 | 0 | 7,128,201 |
| the same result and accounts, other log lines or compute units | 0 | 0 | 204,761 |
| the same result and accounts, other return data or inner instructions | 0 | 0 | 23,094 |
| works as before, but an account has another balance or other data | 0 | 0 | 302 |
| failed before, fails with another error | 0 | 582,985 | 3,578 |
| failed before, works now | 0 | 0 | 110 |
| **worked before, fails now** | **0** | **5,042,359** | **32,915** |

We compare the result or the error, the fee, the compute units, the log, the return data, the inner instructions and every account that the transaction can write. In the first and the third column the priority fee and the limits stand in the new fields, as Agave computes them for the old transaction, with its usual values where the sender had set nothing. In the third, instructions and accounts get new numbers, and every instruction that is gone saves 150 units; we count only what differs beyond that.

Most differences in the third column do no harm. A program that looks through the list of the transaction's instructions finds a shorter one and needs fewer units. The return data of a program stays visible when no instruction behind it clears it. The 110 that work now had run out of units before; every instruction less leaves them 150 more.

## The limits

The old formats have usual values: 67,108,864 bytes (64 MiB) for the data of all accounts, and 200,000 units per instruction, 3,000 for built-in programs, 1,400,000 at most. In v1 there are none: [SIMD-0385](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0385-transaction-v1.md) takes zero for a limit that is not set, and points out itself that this is different from today. Only the heap keeps its 32 KiB. So the rule is known. What we can add is how many transactions still rely on the old values.

| legacy and v0 transactions that never set | transactions | fee payers with one or more, of 562,867 |
|---|---:|---:|
| the limit for account data (`SetLoadedAccountsDataSizeLimit`) | 5,625,344 (68.0%) | 562,209 |
| the limit for compute units (`SetComputeUnitLimit`) | 1,105,456 (13.4%) | 115,659 |

If only the sender's own settings go into the new message, the transactions of the first row all fail with `MaxLoadedAccountsDataSizeExceeded`, before their first instruction runs, and the fee is taken anyway. 5,042,359 of them had worked. That is 85% of all old transactions that had. Those of the second row are among them: nobody had set the limit for account data and left out the one for units. The other 2,650,021 old transactions had set both.

This error is on the chain already: 241 v1 transactions in these hours failed with it, because the limit that they had set was too low.

Senders who have moved know this. All 9,558,862 v1 transactions in these hours set a limit for account data, and all but 2,316 set one for compute units; those 2,316 have no instructions at all. A library does not always do it for them. The [Rust crate](https://docs.rs/solana-message) and [@solana/kit](https://github.com/anza-xyz/kit/blob/main/packages/transaction-messages/src/compile/v1/config.ts) leave the field out of the message if nobody has set it; kit also has functions that estimate both limits.

## What fails without the instructions for the compute budget

| why | transactions | where |
|---|---:|---|
| the signature check names another instruction by its number, and that instruction names the check by its number | 20,750 | Doves, the price feed of Jupiter's perpetuals (17,478), Kamino's Scope (3,235, in two deployments), two others (37) |
| only the check names another instruction | 11,408 | Velocity (11,260), Wormhole (60), deBridge (43), three others (45) |
| the program looks for the settings in the list of instructions | 383 | ten programs |
| the program looks at the list in another way | 374 | flash loans whose two halves find each other by number: marginfi (108), Kamino Lend (25). Three programs want exactly 3 or 4 instructions (87). Nine others (154) |

488 fee payers sent these transactions. [`results/failures.tsv`](results/failures.tsv) has every program with its error and examples that you can open in an explorer. The first two rows are 32,158 transactions, and nothing is wrong with the programs there: whoever builds the transaction has to count again.

**The signed prices.** Solana's program for Ed25519 signatures has to be told where the signed message is: in which instruction, by its number, and where in its data. Here the message is in the instruction behind the check, for example in number 3, with two instructions for the compute budget in front. Without these two it is number 1, and the check looks in the wrong place. 31,972 of the 32,915 are price updates of this kind, in four programs: `UpdateManyWithPythLazer` in Doves (17,478), `PostPythLazerOracleUpdate` in Velocity (11,259) and `RefreshPythLazerPrice` in both Scopes (3,235).

**The cure.** We put the right number into the checks of the 32,158 and ran them again: 11,408 work. The other 20,750 have a second number, the one of the check, in the two bytes behind the message. With that one corrected as well, all of these work, too, and every account has the same balance and data as after the original.

## Who reads the settings

A program can look up the priority fee and the limits of an old transaction in the list of its instructions. In v1 they are in the message, where programs do not see them. [Discussion 640](https://github.com/solana-foundation/solana-improvement-documents/discussions/640) is about giving programs a way to read them again, and a reply there asks for examples of who needs it. So we ran the 356,831 transactions that hand the list to a program and have instructions for the compute budget once more, with zeros in place of the values and nothing else changed. What comes out different has read them.

These are 2,087 transactions (0.58%), from 82 fee payers. 379 that had worked fail, and 129 work, but an account has another balance or other data. In the others it is the log, the units, the return data or the error. This is a lower bound, because a program can read the values and do the same with zeros. 1,235 of the 2,087 are swaps through Jupiter's router; which program on their route reads the values, we did not look up. The column "blank: not the same" in [`results/programs.tsv`](results/programs.tsv) has all 24 programs that are given the list in them.

## If you send transactions

1. Set both limits, for compute units and for the data of all accounts. The values above are what the old formats gave you; `simulateTransaction` says how much a transaction needs.
2. The priority fee is now the whole amount in lamports, not a price per unit.
3. Change the format first, and leave the instructions for the compute budget where they are. In v1 they run, set nothing and cost 150 units each. 330,380 v1 transactions in these hours have them.
4. Before you take them out, look for numbers of instructions in your code: signature checks (Ed25519, secp256k1, secp256r1) that point to another instruction, the number of the check in your own instruction, the two halves of a flash loan. Code that works these numbers out from the final list of instructions needs no change.
5. v1 has no lookup tables, every address stands in the message. The 8,275,365 transactions grow by 19%, from 6.28 to 7.48 GB, and those without the instructions for the compute budget by 13%. 759,214 are now above 1,232 bytes, the limit of the old formats. The largest has 2,969 bytes, and v1 allows 4,096.

## Who still sends the old formats

| hour (UTC) | legacy or v0 | v1 | fee payers with legacy or v0 | fee payers with v1 | all fee payers |
|---|---:|---:|---:|---:|---:|
| 21 December 2026, 12:19 to 13:19, 16,384 blocks | 2,276,114 | 2,354,832 | 221,862 | 24,644 | 242,977 |
| 22 December 2026, 00:22 to 01:21, 16,367 blocks | 3,076,419 | 4,694,522 | 232,071 | 23,351 | 247,104 |
| 22 December 2026, 12:23 to 13:22, 16,380 blocks | 2,922,832 | 2,509,508 | 241,149 | 17,482 | 254,376 |
| together | 8,275,365 (46.4%) | 9,558,862 (53.6%) | 562,867 (93.9%) | 51,288 (8.6%) | 599,377 |

By transactions more than half have moved. By fee payers only 6.1% used nothing but v1. 148 fee payers sent half of the old transactions, 3,532 sent three quarters, and 341,388 sent a single one.

## What this does not show

- It is about what programs do with a transaction in the new format. Wallets, hardware wallets, SDKs, RPC servers and indexers have to learn the format too, and we tested none of them.
- Every new version ran alone, at the place of its original, and nobody had signed it. Whether it would have been let in, scheduled and packed into a block is not tested.
- We only see finished transactions, not the code that made them. The second and the third column are what happens if nothing else is changed.
- Three hours of two days are a sample. A program that nobody called in them is not here.
- Fee payers are addresses, not people or companies.
- SIMD-0646 is a proposal. Its pull request was closed on 2 December because nobody had worked on it for a while, not because it was turned down.

## How we did it

[`switch.rs`](switch.rs) is a module for the [replay program](../one-hour/replay) of the hour race, which replays a window block by block with the crates of Agave 4.5.1. Before an old transaction runs, the module writes it again as v1, as bytes. Agave's own parser reads them, Agave runs them on the state of that moment, and nothing is saved. Then the original runs as always, and the two are compared. Addresses out of lookup tables are written into the message. Nobody can sign for the owners, so the old signatures stand in their place, and nothing checks them.

| way | |
|---|---|
| `keep` | every instruction stays in its place, every setting is filled in |
| `bare` | every instruction stays in its place, and the message has only the settings that the sender had made |
| `drop` | the instructions for the compute budget are taken out, every setting is filled in |
| `renumber` | as `drop`, and signature checks name other instructions by their new numbers |
| `both` | as `renumber`, and the number of the check behind a signed message is the new one |
| `blank` | only a question, not a way to send: as `keep`, with zeros for the values in the instructions for the compute budget |

How we checked it:

- **The chain.** With all these runs in between, every block still ended with the bank hash of the chain, 49,131 of 49,131, and all 17,834,227 receipts were right. So the runs changed nothing.
- **A second converter.** [`again.py`](again.py) writes the transactions out of the recorded blocks with a reader, a writer and a calculation of the settings of its own. The hashes of all 21,703,825 versions agree, block by block.
- **Another engine.** The three hours ran once more with Fang's compiler in place of Agave's. All counts are the same. So are the lines about the 308,736 versions that came out different in the ways other than `bare`, each with a hash over the result, the units, the log, the return data, the inner instructions and the writable accounts. The [checker](../../fang), a program in Rattle with a machine-checked proof, had accepted the machine code of all 24,978 compilations before it ran; 323 others were left to Agave's compiler.
- **Mistakes on purpose.** In 32 blocks we made a mistake in each of 4,529 transactions. One lamport more priority fee was noticed in all of them. A limit that is 200 units lower was noticed in 4,143; 385 of the other 386 call only built-in programs, whose log names no limit. A changed last byte in the data of the instructions was noticed in 3,616; in the others it changes nothing that we compare.

## Repeat it

The hour of 22 December, 00:22, can be loaded as a finished window (2.4 GB). The other two are not published as windows; their blocks are slots 484198447 to 484214830 and 484598650 to 484615033, which every archive has. You need Linux on x86-64, 32 GB of memory and Rust 1.100.1; [`../one-hour`](../one-hour) says more about the replay program.

```sh
../one-hour/data/download.sh                          # the window, in ../one-hour/windows/484398596
./build.sh                                            # makes bin/replay
W=../one-hour/windows/484398596
ulimit -n 1048576
bin/replay $W --switch=out --threads=26 --checks=6    # 18 minutes here. Try it with --slots=64 first
python3 again.py $W out                               # the second converter. It says which lookup tables the window does not have
python3 ask.py out && python3 again.py $W out         # gets those from Solana's public server
python3 tables.py out/tables out                      # the tables
python3 who.py $W                                     # who still sends the old formats, and who never set a limit
```

| | |
|---|---|
| `switch.rs`, `replay.patch`, `build.sh` | the converter and the comparison, the few lines that call it, and the build |
| `again.py`, `ask.py` | the second converter; the contents of lookup tables from a public server |
| `tables.py`, `who.py` | the tables; the count of fee payers and of missing limits |
| [`results/`](results) | `totals.json`, `hours.csv`, `programs.tsv` (every program that is given the list or checks signatures, and what came out), `failures.tsv`, `senders.txt` |
