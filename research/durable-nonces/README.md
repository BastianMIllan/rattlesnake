# Who still needs durable nonces

[SIMD-0723](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0723-remove-durable-nonces.md) removes durable nonces from Solana. It was merged on 22 December 2026, and Agave has a [pull request](https://github.com/anza-xyz/agave/pull/17685) for it, which is not to be switched on before the ecosystem has been consulted. So we looked at who uses them and for what, in the three hours of mainnet that we have recorded to test Fang against Agave.

**In these three hours, 1,648,136 of 17,834,227 transactions landed only because of a durable nonce. At least 62% of them did not need it to live longer: their nonce was at most 150 blocks old, so a normal blockhash would still have been valid. Transactions that only move SOL or tokens are the opposite. Of those, 98% used an older nonce.**

## How old the nonce was when its transaction landed

| what the transaction does besides the nonce | transactions | 1 to 10 blocks | 11 to 150 blocks | 151 to 1,500 blocks | more, written within the hour | written before the hour |
|---|---:|---:|---:|---:|---:|---:|
| calls another program | 1,599,616 | 32.8% | 31.3% | 21.0% | 8.3% | 6.6% |
| only moves SOL or tokens | 38,595 | 0.5% | 1.1% | 9.9% | 35.3% | 53.2% |
| nothing else, or stakes | 9,925 | 0.3% | 3.6% | 30.2% | 27.0% | 38.9% |
| all | 1,648,136 | 31.9% | 30.4% | 20.8% | 9.0% | 7.9% |

**Why the age says this.** When a transaction advances a nonce, the nonce gets a new value, made from the hash of the block before. So the value tells which block wrote it, and nobody can sign with it before that. If that was at most 150 blocks before the transaction landed, then a blockhash that was known when it was signed was still valid when it landed. 150 blocks were about 33 seconds in these hours.

It works in one direction only. An old nonce does not show that somebody needed the time: the account may have been waiting unused, and the transaction may have been signed a moment before. So 62% is a lower bound for those who did not need the long life, and 38% is an upper bound for those who did.

What else would they want a nonce for? Our reading: many copies of one transaction can carry the same nonce, sent through different services with different fees, and only one of them can land. The [SIMD](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0723-remove-durable-nonces.md) and Agave's [issue 8970](https://github.com/anza-xyz/agave/issues/8970) describe this use. Blocks do not show the copies that did not land, so we cannot count it.

## How many there are

| hour (UTC) | transactions | landed only because of a nonce | of all transactions | of all compute units | of all priority fees | of these failed | of the others failed |
|---|---:|---:|---:|---:|---:|---:|---:|
| 21 December 2026, 12:19 to 13:19, 16,384 blocks | 4,630,946 | 264,176 | 5.70% | 11.41% | 42.3% | 43.8% | 29.7% |
| 22 December 2026, 00:22 to 01:21, 16,367 blocks | 7,770,941 | 955,952 | 12.30% | 22.78% | 38.7% | 65.0% | 35.3% |
| 22 December 2026, 12:23 to 13:22, 16,380 blocks | 5,432,340 | 428,008 | 7.88% | 12.20% | 37.2% | 47.1% | 28.6% |
| together | 17,834,227 | 1,648,136 | 9.24% | 16.48% | 39.2% | 56.9% | 31.7% |

They are in 49,095 of the 49,131 blocks, and they use 79,998 nonce accounts.

**Two groups.** Counted by transactions, it is programs that send a lot. Counted by wallets, it is mostly plain transfers.

| what the transaction does besides the nonce | transactions | fee payers | failed |
|---|---:|---:|---:|
| calls another program | 1,599,616 (97.1%) | 4,548 | 58.7% |
| moves SOL | 21,731 (1.3%) | 6,571 | 0.6% |
| moves tokens, perhaps with SOL | 16,864 (1.0%) | 2,517 | 0.1% |
| nothing else, or only sets its limits | 9,909 (0.6%) | 127 | 0.0% |
| stakes | 16 | 13 | 0 |

- 100 of the 13,369 fee payers sent 83.6% of these transactions, ten sent 34.3%.
- Among the programs that they call are Pump.fun (104,483 transactions), Jupiter (99,859) and PumpSwap (31,276), and many whose names we do not know: [`results/programs.csv`](results/programs.csv).
- 8,844 fee payers sent at least one transaction that only moves SOL or tokens. The SIMD names custodians and exchanges with offline signing as those who have to change something. They would be in this group.

## Earlier numbers

Max Resnick of Anza counted a whole epoch [in June 2026](https://github.com/solana-foundation/solana-improvement-documents/discussions/564): 16.1 of 521 million transactions, 3.1%, with 30% of the priority fees, and 555 fee payers sent 97.5% of them. His post does not say whether the 521 million include votes. Our blocks have none, because votes are not transactions any more, so the two shares of all transactions cannot be compared. The share of the priority fees does not depend on votes: 30% then, 39% in our three hours.

## What this does not show

- Three hours of two days are a sample. The share more than doubles from one of them to another.
- These are the transactions that landed. How many were signed or sent cannot be seen in blocks.
- We do not know who is behind an address, or why somebody uses a nonce. Fee payers are addresses, not people or companies.
- It is no forecast. Whoever sends a lot will probably send in another way after the change.
- "Calls another program" means: a program besides System, Compute Budget, Token, Token-2022, Associated Token Account, Memo and Stake, in an instruction of the transaction itself.

## How we counted, and how we checked it

A transaction counts if its first instruction is `AdvanceNonceAccount` of the System Program and its blockhash is none of the recent ones, which is the SIMD's definition. 326 more begin with this instruction but have a recent blockhash. They keep working and are not in the numbers.

- **A second program.** [`recount.py`](recount.py) reads the blocks with code of its own, written from the [description of the format](../one-hour/data/FORMAT.md). It agrees with the list of the first in all 49,131 blocks: signature, accounts, result, fee, units and age of the nonce.
- **A public server.** For ten of the blocks we asked `api.mainnet-beta.solana.com`. It names the same 281 transactions, with the same nonce accounts, errors, fees and units.
- **The stored nonces.** For the first use of each account in an hour we looked up the nonce that the account held before the hour. Of 144,966 that existed then, 143,053 match the transaction. The other 1,913 were advanced within the hour before that use.
- **The age, a second way.** Every use advances the nonce, so the age has to be the distance to the last use of the same account. It is, in 1,494,259 of 1,502,266 later uses. In the others something else advanced the nonce in between. This way alone gives 62.0% instead of 62.3%.

## Repeat it

The hour of 22 December, 00:22, can be loaded as a finished window (2.4 GB) with [`../one-hour/data/download.sh`](../one-hour/data/download.sh). The other two are not published as windows; their blocks are slots 484198447 to 484214830 and 484598650 to 484615033, which every archive has.

    cd count && cargo build --release && cd ..
    count/target/release/nonces WINDOW hour-b.tsv     # one line per transaction, about 410 MB for this hour
    python3 recount.py WINDOW hour-b.tsv              # the second program: reads the blocks again and compares
    python3 who.py hour-b.tsv                         # the tables

| | |
|---|---|
| `count/` | lists the transactions of a window; it uses the reader in `../one-hour/data/reread` |
| `recount.py`, `who.py` | the second program; the tables |
| `results/hours.csv`, `ages.csv`, `programs.csv` | the numbers above; every program with 100 transactions or more |
