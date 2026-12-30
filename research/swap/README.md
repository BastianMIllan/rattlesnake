# A whole swap, with a proof

A swap is the program behind every trade: you sell a coin, and it works out the price, takes your coins and pays you in SOL. This one is complete. Anybody can open a pool for a coin, buy, sell, add their own money to it, and take it out again. When you sell, its own code takes 177 of Solana's compute units, the measure of how much work a validator has to do. PumpSwap, where the coins of pump.fun trade, takes about 47,000 with its newer calls.

Why PumpSwap? On 29 December 2026, 20.4% of all the compute units used on Solana went into its own code. We counted that in 144 blocks of the day, and [`share/`](share) has the numbers and a script that asks the chain again.

Three things are proved, for any transactions by anybody, in any order:

- Nobody takes out more than the formula gives, or more than their own share.
- Whoever has put money in can always take their share out, whatever others did before.
- Nobody can stop people from leaving or change the fees of a pool, and that includes us.

All of this is proved for the finished file, [`swap.so`](swap.so), with its 62,184 bytes and every instruction in it. The theorem is [`the-file`](proof/file/src/Trades.antt). It stands on [svm-antt](https://github.com/aeyakovenko/svm-antt), a model of Solana's machine, and everything else that it relies on is [listed below](#what-is-taken-for-granted).

You need Linux, Rust 1.97.1 or newer (`rustup update` gets it), a C compiler and Node 18 or newer. The first time takes a few minutes:

```
cd research/swap
./check.sh trades
```

It builds a small local Solana and runs [`swap.so`](swap.so) on 30 real PumpSwap trades from 29 December 2026, with the same coins, reserves and amounts. Then it plays the whole life of a pool, from its opening until everybody has left. This is an experiment. The program isn't live, and nobody outside of our team has reviewed it.

| compute units | PumpSwap, its newer V2 calls | this program | |
|---|---|---|---|
| A sale, only the program's own code | 47,098 to 48,099 | 177 to 212 | 226 to 266 times lighter |
| A sale, with everything it needs | 52,439 to 53,440 | 3,153 to 3,188 | 16 times lighter |
| A purchase, only the program's own code | 43,888 to 52,890 | 1,156 to 1,191 | 36 to 45 times lighter |
| A purchase, with everything it needs | 52,094 to 58,231 | 4,283 to 4,318 | 12 to 13 times lighter |

"Everything it needs" includes moving the coins, and that's work of Solana's token program. For a sale it takes 2,976 units, so nearly all of our 3,153 are the token program and not us.

## Check it yourself

`./check.sh` without a word behind it does all of this one after the other. It also needs Python 3 and the proof checker, see [Checking the proof](#checking-the-proof). Its exit code is 0 only when everything is right. The quick check with `trades` takes the numbers in `trades.json` as they are and looks at the SHA-256 of `swap.so`. The full one also compares those numbers with the chain, builds the file again and checks the proof.

**1. The trades are real.** [`trades.json`](trades.json) has the signature of each one, the reserves of the pool just before it, what was paid, the fees, what PumpSwap paid out and how many units it took. This asks a public Solana node for all 30 and compares every one of these numbers, in less than a minute:

```
node chain.mjs
```

You can also open any of the signatures in an explorer. If you have a node of your own, put `RPC=https://...` in front.

**2. The program does them in so few units.** `./check.sh trades` makes a pool with the same reserves and PumpSwap's fees in [LiteSVM](https://github.com/LiteSVM/litesvm), which runs the code of Solana's validator (Agave 4.3.2) on your computer. It uses the coin's real mint and the real Token-2022 program, fetched from the chain and compared with a SHA-256. The trader, the vault and the pool are made for the test. Then it sends the payment and the trade in one transaction. PumpSwap's numbers next to ours are the ones from the chain. "exact" at the end of a line means that the trader got exactly what the formula gives, that the books, the vault and the SOL of the pool are right to the last unit, and that the program refuses when the trader asks for one unit more. The first two lines and the last one:

```
 # trade    coin     PumpSwap's call    side | PumpSwap     ours |  times | PumpSwap     ours |  times | ...
 1 3SPKy98c DnCWigH4 Buy                sell |   67,079      177 | 378.9x |   83,953    3,153 |  26.6x |       342,969,353 exact
 2 3rKKyztU 8T4Ja9ks Buy                buy  |   74,343    1,156 |  64.3x |   85,696    4,283 |  20.0x |         4,092,166 exact
30 2ap8cUU9 GQePs4Rw SellV2             sell |   47,098      177 | 266.0x |   52,439    3,153 |  16.6x |         1,766,468 exact
```

In 18 of the 30 pools, SOL stands where the coin usually stands. PumpSwap calls it a "Buy" there when somebody sells the coin for SOL, so go by the column "side".

**3. A pool from the beginning to the end.** The same command opens a real pool, with every account made by Solana's own programs. Ann opens it, Ben adds money, Cem and Dana trade, both fees are paid out, and then Ben and Ann take all their shares out. After every step, everybody's balance is compared with the formula:

| | units, own code | with everything | what came out | the formula |
|---|---|---|---|---|
| Ann opens it with 20 SOL and 400,000,000 coins | 18,487 | 27,632 | 2,828.427123746 shares | the same |
| Cem buys for 1 SOL | 1,156 | 4,283 | 18,993,352.307074 coins | the same |
| Ben adds 10 SOL and coins of the same worth | 6,824 | 13,430 | 1,346.934007339 shares | the same |
| Dana buys for 5 SOL | 1,156 | 4,283 | 77,918,513.625199 coins | the same |
| Cem sells all of that again | 177 | 3,153 | 1.353657519 SOL | the same |
| Dana sells half of hers | 177 | 3,153 | 2.480199375 SOL | the same |
| The project gets its fee (anybody can send it) | 257 | 257 | 0.004913726 SOL | the same |
| Ann gets the creator's fee (anybody can send it) | 265 | 265 | 0.004913726 SOL | the same |
| Ben takes half of his shares out | 4,910 | 8,018 | 5.186669336 SOL + 87,499,764.837823 coins | the same |
| Dana sells the rest | 177 | 3,153 | 2.120832449 SOL | the same |
| Ben takes the rest of his shares out | 4,910 | 8,018 | 4.778392206 SOL + 94,992,216.919210 coins | the same |
| Ann takes all of her shares out | 4,910 | 8,018 | 20.068294439 SOL + 398,948,369.281521 coins | the same |

In the end 8 lamports and 141,050 of the coin's smallest units are left, from rounding, and the last fees, which are still waiting. In between, eight things are tried that have to be refused, like taking out Ben's shares or sending a fee to somebody else, and they are. Then it does the same with a coin of the classic token program, where a sale takes 252 units with everything and a purchase 1,374. At the end it opens a pool for each of the 21 different coins of the 30 trades.

**4. The file is what the source says.** `./build.sh` writes [`swap.so`](swap.so) (62,184 bytes) and the listing [`swap.lst`](swap.lst) again:

```
SHA-256 ae203509e05bca125ea34904c8e52d480537966fc429720efa0a4e7891e473d3
```

## What you read, and what nobody has to read

If you want to know whether you can trust this program, there are four things in this folder:

- **What it promises:** [`Screen.antt`](proof/theorem/src/Screen.antt), 142 lines with an explanation for each part, and the theorem at its end. [Below](#the-theorem) it stands with every line in plain words. The same for the finished file is `ForBytes`, in [`Bytes.antt`](proof/file/src/Bytes.antt).
- **What it relies on:** please read the line of the theorem itself too, `the-file` in [`Trades.antt`](proof/file/src/Trades.antt). The checkers say that a proof fits its statement, but only a reader can see that the statement has no condition too many. This one has three. `Solana` ([`Proved.antt`](proof/theorem/src/Proved.antt)) has the rules for the two token programs, in `Works` ([`Today.antt`](proof/theorem/src/Today.antt)), `Sets` ([`Opens.antt`](proof/theorem/src/Opens.antt)) and `Goes` ([`Leave.antt`](proof/theorem/src/Leave.antt)). `Place` ([`World.antt`](proof/file/src/World.antt)) says what Solana's runtime does around our program, with `Obeys` and `Input` ([`Spec.antt`](proof/compiled/src/Spec.antt)). And `Fits`, next to the theorem, has the six facts that are left.
- **The program:** [`trade.py`](program/trade.py) for buying and selling, 198 lines with the small assembler in it, and [`Swap.antt`](program/src/Swap.antt) for everything else, 381 lines.
- **The proofs:** about 18,000 lines in 96 files. Nobody has to read them. Two checkers go through every step, and if one step is wrong, they say no.

## How it works

The file has two parts. Buying and selling happen all the time, so we chose their 563 instructions one by one, without a compiler ([`trade.py`](program/trade.py)). A usual sale runs through 77 of them, and 100 of its 177 units are for the line that it writes into the log. Opening, adding, taking out and paying the fees are rare. They are written in Prog, a small language that lives inside AnTT ([`Swap.antt`](program/src/Swap.antt)), and [svm-antt](https://github.com/aeyakovenko/svm-antt)'s compiler makes their 7,094 instructions.

A pool is an account of 256 bytes with its books: the SOL and the coins that make the price, the shares, the fees that aren't paid out yet, and the address of the vault with the coins. All numbers and addresses that belong to this one build are in [`config.json`](program/config.json).

- **You pay first**, with an instruction of your own in the same transaction: SOL to the pool, or coins to the vault. Our program then compares what is there with what the books say. What is more was paid just now. That's why a sale doesn't call any other program, and a purchase needs only one call.
- **The price** follows `X * Y`, like on PumpSwap, and it's always rounded in favor of the pool. The trader says the least that they want to get. If it would be less, everything rolls back.
- **Shares.** Whoever opens a pool gets the square root of `X * Y` in shares, minus 1,000 that nobody ever gets. Whoever adds later gets shares for the smaller side, and what is too much on the other side comes back. Taking out pays your part of both sides, rounded down.
- **Fees** are 0.20% for the people who have put money in, 0.05% for the project and 0.05% for the coin's creator. They are test values. They are written into a pool when it opens, and no instruction changes them.
- **Which coins.** Coins of the classic token program and of Token-2022, if nobody can print or freeze them any more, and without extras like a fee on transfers. Otherwise somebody else could stop people from leaving. A vault is refused too if bytes 5 to 8 of its address are all 0, which is one address in about four billion. The proof found that one: our first version didn't have this check, and the proof for sales stopped there. We found no way to gain anything with such a vault, but the check costs only 13 units at the opening, and now the proof goes through.

## The theorem

This is all of it, from [`Screen.antt`](proof/theorem/src/Screen.antt), where the words that it uses are explained above it. A few small ones, like `Pool` and `num`, come from [`Rules.antt`](proof/theorem/src/Rules.antt) and [`Program.antt`](proof/theorem/src/Program.antt). `d` is everything on the chain at some moment, `After me auth swap d` says that any transactions of anybody can have led there, and `ix` is one more instruction, which turns `d` into `d'`.

```
pub record Theorem (me auth : ℕ) (swap : Program) : Type 0 where
  pub no_more : (d : Db) → After me auth swap d → (k : ℕ) → IsPool me d k → (ix : Ix) (d' : Db) → Ran me swap ix d d'
    → (sol : ℕ) × (coin : ℕ) × ((d k).lamports ≤ (d' k).lamports + sol) × (coins d (vaultOf d k) ≤ coins d' (vaultOf d k) + coin) × May ix d d' k (pool d k) sol coin
  pub worth : (d : Db) → After me auth swap d → (k : ℕ) → IsPool me d k → (ix : Ix) (d' : Db) → Ran me swap ix d d' ⊎ Others me auth d d'
    → IsPool me d' k × ((pool d k).X * (pool d k).Y * ((pool d' k).S * (pool d' k).S) ≤ (pool d' k).X * (pool d' k).Y * ((pool d k).S * (pool d k).S))
  pub there : (d : Db) → After me auth swap d → (k : ℕ) → IsPool me d k → let p = pool d k in (0 < p.X) × (0 < p.Y) × (p.dep + p.X + p.fp + p.fc ≤ p.lam) × (p.Y ≤ p.coins) × (p.out + 1000 ≤ p.S)
  pub exit : (d : Db) → After me auth swap d → (k : ℕ) → IsPool me d k → (ix : Ix) (n h a w c : ℕ) → Leaves me auth ix d k n h a w c
    → (d' : Db) × (swap ix d ≡ ok d') × ((d' w).lamports ≡ (d w).lamports + (pool d k).X * n / (pool d k).S) × (coins d' c ≡ coins d c + (pool d k).Y * n / (pool d k).S) × (coins d a ≤ coins d' a + n)
  pub nobody : (d : Db) → After me auth swap d → (ix : Ix) (s : List ℕ) → IsPool me d (key ix 0) → isSigner (signedBy s ix) 10 ≡ isSigner ix 10 → (d' : Db) → swap ix d ≡ ok d' → swap (signedBy s ix) d ≡ ok d'
  pub fixed : (d : Db) → After me auth swap d → (k : ℕ) → IsPool me d k → (ix : Ix) (d' : Db) → Ran me swap ix d d' ⊎ Others me auth d d' → (o : ℕ) → 48 ≤ o → num o (d' k) ≡ num o (d k)
```

| | in plain words |
|---|---|
| `no_more` | Whatever anybody sends, what leaves a pool is one of these: at most the formula's amount for a sale or a purchase, at most the share of somebody who gives up shares and signs for them, change of what was just paid, or one of the two fees, to the one who gets it. |
| `worth` | What stands behind one share never shrinks, counted in both sides together: `(X / S) * (Y / S)` never falls, whatever anybody sends. And a pool stays a pool. |
| `there` | What the books say is really there, the SOL in the pool and the coins in the vault, both more than nothing. And at least 1,000 of the counted shares are in nobody's hands. |
| `exit` | A holder who asks for their share in the right way gets it, at any moment. They get exactly their part of the SOL and of the coins, rounded down, and lose no more shares than they asked for. What "in the right way" means is in `Leaves`, and it's only about the holder's own accounts and the rules of Solana. Nothing that others do to the pool can take it away. |
| `nobody` | For a pool that's open, it makes no difference who signs, except that shares leave only with their holder's signature. So there is no key that can do more than others. |
| `fixed` | The vault, the coin, the creator, the three fees and the mint of the shares never change after the opening. |

What it doesn't say:

- **It's about shares, not about dollars.** The price of a coin can fall, and then a share is worth less money.
- **It says "at most" about trades.** A program that refuses every sale would satisfy it too, and we proved that as well, in [`Honeypot.antt`](proof/theorem/src/Honeypot.antt). That a trade pays exactly the formula's amount or doesn't go through has theorems of its own, `sale-real`, `buy-real` and `buy22-real`, below.
- **It's about this file.** If somebody puts it on Solana and keeps an update key, they can replace it with another one, and none of this holds any more.

That is the theorem about the program as it's written. This is what is proved about the finished file:

| | in plain words | theorem |
|---|---|---|
| The whole theorem, for the file | For every run of the bytes of `swap.so`, after any transactions by anybody: `no_more`, `worth`, `there` and `fixed`, word for word like above. `exit` too, when the transaction brings what it needs: 67,000 units, and two calls to the token programs that Solana lets through (`Enough`, in [`Bytes.antt`](proof/file/src/Bytes.antt)). `nobody` says a little less here: it leaves out trades, where our program doesn't ask for any signature, and it says that a request does the same with other signatures if it goes through with both. | [`the-file`](proof/file/src/Trades.antt) |
| A sale pays exactly what the formula gives, or nothing happens | Take any instruction with three accounts, whatever they are and whatever the data says, at a moment when every account of our program is a pool in order or still empty. (That it's always so is a part of what `the-file` proves.) If it goes through in `swap.so`, what has changed is exactly the formula: the reserves, the two fees, and the SOL that goes from the pool to the receiver. It's never less than the least that the seller asked for. | [`sale-real`](proof/trade/src/RealSale.antt) |
| A purchase does the same | With the same condition for the pool: if it goes through in `swap.so`, the books have changed exactly like the formula says, and Solana's own token program has sent exactly as many coins as the formula gives, from the vault in the pool's books to the receiver. This is proved twice, for the classic token program and for Token-2022, with the vault and the authority among the accounts. No other purchase goes through, that's `who` in [`Names.antt`](proof/trade/src/Names.antt) and `who22` in [`Order.antt`](proof/trade/src/Order.antt). | [`buy-real`](proof/trade/src/RealBuy.antt), [`buy22-real`](proof/trade/src/RealBuy22.antt) |
| Everything else does what is written | Every run of `swap.so` that isn't a trade and goes through is a run of the program as it's written, and leaves exactly the same accounts: opening, adding, taking out, and both fees. This starts with the 62,184 bytes and how Solana loads them. | [`rest-same`](proof/compiled/src/Rest.antt) |
| Taking out works | A holder's right request goes through in `swap.so` and pays exactly their part. 67,000 units are enough, if each of the two calls to the token programs costs 10,000 at most. | [`removes`](proof/file/src/Exit.antt) |
| A right sale goes through | When the accounts and the data are right, something comes out and it's enough for the seller, the program can't refuse. This is for pools with less than 2^50 lamports (about 1.1 million SOL) and less than 2^50 of the coin's smallest units, with what the seller has just paid. This one is about the 563 instructions for trades by themselves, before they are put into the file. | [`good-sale`](proof/trade/src/Goes.antt) |

No compiler has to be trusted for any of it: svm-antt has a proof about its compiler, and we follow the instructions for trades one by one.

### What is taken for granted

- **Solana's machine is the one that svm-antt describes**, with one difference that we wrote ourselves: a program begins with the address of its instruction data in `r2`, like on Solana today (SIMD-0321), where svm-antt still has 0 (`begin`, in [`Spec.antt`](proof/compiled/src/Spec.antt)). Solana loads the file and hands over the accounts and the data as it does today, with its limits: 10 MiB for an account, 10 KiB of data for an instruction. That's a model, not the validators' own code, and its authors call it experimental and unaudited.
- **The two token programs do what they are called for**, and no more. A transfer changes amounts, for example, but never the length or the owner of an account. In the proof these rules are written for every call, but only the calls of our program matter. Token-2022 also knows coins that start another program at each transfer, and for those the rules wouldn't be true. No pool can have such a coin, because `open` refuses it. We wrote these rules down from how the two programs behave today and compared them with the real ones in tests, which aren't in this folder. That some program can keep all of these rules at once isn't proved here. Nobody has an update key for the classic token program. Only the network itself can replace it, with a feature that the validators switch on. That happened on 13 May 2026, and our rules and tests are about the version since then. Token-2022 still has an update key, which isn't ours, and a pool with such a coin rests on whoever holds it.
- **Other programs can't do what Solana forbids**: write into our accounts, take SOL out of them, or sign for the address that owns the vaults. That address is the one that Solana works out from our program's address and ten fixed bytes. Only our program could put data or a program there, and it never does. And an account that belongs to a token program is never a program itself. No account ever has more than about 1.15 billion SOL, and the holders of a coin together never have more than there is of it.
- **One time for everything.** The theorem for the file is stated with one fixed time on Solana's clock and with token programs that stay the same. Our program never reads the clock, so the time makes no difference to it, but that isn't a theorem of its own.
- **AnTT is right.** It's a research preview, so the check is done twice, the second time by `antt-core`, which has a kernel of its own. That kernel was written from the first one, so the two aren't fully independent, and both count with built-in arithmetic for large numbers.

### What isn't covered

- That a right purchase always goes through. In the 30 trades and in the life of the pool it does.
- The units in the tables, which are measured. Also the log line, and which error number comes with a refusal.
- What your wallet and the network need: the transaction needs its fee and enough units, and the wallet that gets the SOL has to end above Solana's minimum for an account.

**Would the proof notice a mistake?** `python3 mistakes.py` puts 32 of them into copies of the program, one at a time: a sale that isn't written into the books, a fee rounded the wrong way, a vault that somebody else owns, shares that are taken out and not burned, a creator's fee that goes to anybody. AnTT accepts the program and refuses all 32, in a minute or two. We picked them ourselves, so this doesn't show that it would find every possible one. The proof also fits only this program: a harmless change can be refused too, until somebody adapts the proof to it.

### Checking the proof

You need Git, Python 3 and Rust from [rustup](https://rustup.rs), because the checkers bring the Rust version that they want. They have to be built once. That took less than 20 minutes on our machine, with the downloads (about 1 GB), and up to 5 GB of memory. The check itself takes less than a minute.

```
cd research/swap
git clone https://github.com/anthropics/rattle deps/rattle-src
git -C deps/rattle-src checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56
git clone https://github.com/aeyakovenko/svm-antt deps/svm-antt
git -C deps/svm-antt checkout 0257302fc7e4acd4704ca69f3fd8af4973deaf75
(cd deps/rattle-src/antt && cargo build --release --package antt --package antt-core)
./check.sh
```

`proof/check.sh` does only the proof. It reads svm-antt with one word more, `unfoldable` in front of the definition `putL`, because our proof has to look inside it. That adds no assumption, and the script stops if anything else is different. It starts from nothing, lets the second checker do it again, looks that no theorem rests on an axiom, compares the bytes and instructions in the proof with `swap.so`, and builds the file again.

If you find something, please write to rattlesnake@collider.capital, or open an issue.

## Where the comparison is fair, and where it isn't

- **PumpSwap does more around a trade.** It writes a long event, counts volume and cashback, and pays the creator and its fees at once. Ours writes one line of five numbers into the log and puts the fees into its books. Paying them out is a separate instruction, with 257 units for the project and 265 for the creator, for all trades since the last time.
- **Ours only trades a coin against SOL.** PumpSwap's pools hold wrapped SOL and can hold other pairs too. Ours holds plain SOL, and that's one reason why it can pay a seller without calling another program. Moving the coins costs both the same: 2,976 units as our payment, 2,977 inside PumpSwap's call.
- **The payment counts.** "With everything it needs" has our payment in it: 2,976 units for the coins, 150 for the SOL. For PumpSwap it's the whole call, with all calls inside. "Own code" is what's left on both sides when the work of other programs is taken off. On PumpSwap's side its call to itself, 2,140 units for the event, is taken off too.
- **V2 and V1 are kept apart.** Four of the trades in the first table are V2 sales and eight are V2 purchases. The other 18 use PumpSwap's older calls, which take 73,019 to 99,086 units with everything. There ours is 17 to 31 times lighter, and the program prints those as well.
- **All 30 coins are Token-2022.** With a coin of the classic token program a transfer takes 76 units and not 2,976, but none of the 30 is one.
- **The amounts.** With the same numbers on the same sides, 23 of the 30 trades pay out what PumpSwap paid, to the last unit. In the other 7, PumpSwap counts one lamport less for the price, so ours pays a tiny bit more. Our fees are always in SOL. PumpSwap takes them in the coin when SOL stands on the other side, and in those trades the amounts differ by up to 0.01%.
- **The fees in the 30 trades are PumpSwap's**, so that the amounts can be compared. The test puts each of these pools there ready made. A pool that you open with this program has its own fees, see above.
- **Other swaps are lighter than PumpSwap.** In 42 blocks of the same day, a whole call took about 15,400 units on Raydium v4 and about 15,900 on Meteora DAMM v2 (medians).
- **Units aren't seconds, and they aren't the basic fee.** They are the work that validators have to do for a transaction, and there's a limit of them in every block.
- Ratios are cut off, never rounded up.

## Before anybody uses it for real

- `swap.so` is built for one address, and nobody has a key to it. The address that gets the project's fee is a test address too. To put the program on Solana, you'd build it again with your own values. That's another file, so the proof has to run again with its bytes.
- Payment and trade have to be in the same transaction. The program can't see who paid, so if you send the payment alone, whoever comes next gets it. The same goes for opening a pool: until it's open, anybody could use a vault that lies there. Everything together fits into one transaction, 1,121 bytes of the 1,232 that Solana allows.
- Very large numbers are refused, always before anything moves. A coin with less than 2^50 of its smallest units doesn't come near that, as long as there are less than 1.1 million SOL in the pool, and pump.fun's coins have 10^15, which is less. With more units than that in the vault, large sales are refused from 274 SOL on and every sale from 4,398 SOL on, until some liquidity leaves. Adding and taking out still work.
- Purchases and sales want coin accounts of the usual size (165 bytes, or 170 for Token-2022).

## Where it comes from

The formula and the fee rules are [PumpSwap's](https://github.com/pump-fun/pump-public-docs), from their public documentation. The proof stands on AnTT, the proof assistant that comes with [Rattle](https://github.com/anthropics/rattle) by Anthropic, and on Prog, its compiler and the model of Solana's machine in Toly's [svm-antt](https://github.com/aeyakovenko/svm-antt) (Apache 2.0). That project is wound down, and its living successor is lean-svm. Our launchpad, [The Den](../den), has the same idea with the payment in front.
