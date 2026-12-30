# How much of Solana's compute goes to PumpSwap?

On 29 December 2026 it was about a fifth. Of all the compute units that Solana's transactions used, 20.4% went into PumpSwap's own code. We measured it in 144 blocks, one about every ten minutes, for a whole day (UTC):

| a program's own code | units | share |
|---|---|---|
| PumpSwap | 506,687,501 | 20.4% |
| pump.fun, the curve | 200,197,536 | 8.0% |
| Associated Token Account | 175,977,081 | 7.1% |
| `EtrnLzgbS7nMMy5fbD42kXiUzGg8XQzJ972Xtk1cjWih` | 131,459,250 | 5.3% |
| `dPro1D5wiqnGMH8vMDG23jh35btTHoWdyqXjqkqxe8n` | 112,894,341 | 4.5% |
| Token-2022 | 101,564,486 | 4.0% |
| all programs, 75,235 transactions | 2,477,833,071 | 100% |

[`blocks.json`](blocks.json) has the numbers of every block. This asks a public Solana node for 12 of them again, adds everything up from the logs and compares it with ours, in about a minute:

```
cd research/swap/share
node share.mjs
```

`node share.mjs all` does the same with all 144, which takes about ten minutes, and `node share.mjs now` measures 12 blocks from the last 24 hours. If you have a node of your own, put `RPC=https://...` in front.

## How it's counted

- **Own code.** The log of a transaction says how many units each program consumed. We take off what the programs that it called have used. So when Token-2022 moves the coins of a trade, that doesn't count for PumpSwap.
- **The total is everything**, transactions that failed and Solana's built-in programs too. There are no votes of validators in it, because these blocks have none as transactions.
- **It's a sample.** The day had almost 400,000 slots, and these are 144 of them. In a single block it was anything between 4.9% and 47.9%. When we draw 144 blocks out of these at random, many times, 95 of 100 draws lie between 18.8% and 21.8%. Other days can be different.
- **A small part isn't visible.** The public node keeps only the first 10,000 bytes of a transaction's log. What comes after that is 1.3% of the units, and it counts for nobody here. So PumpSwap's real share can only be a little higher.
- **It's a share of what was used**, not of what fits into a block. Most of these blocks had a lot of room left.

The script also adds up the six programs that have the same update key as PumpSwap, among them pump.fun's curve and its fee program. Together they used 33.5%.
