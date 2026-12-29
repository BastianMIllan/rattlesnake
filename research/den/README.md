# The Den

**[rattlesnake.codes/den](https://rattlesnake.codes/den)**

The Den is our launchpad on Solana. You launch a coin, people trade it on a curve, and when it's sold out, its SOL and the rest of its tokens move to a pool on Raydium. In this folder you find the whole program, the file that is on the chain, and a proof about where the SOL can go, checked by a computer.

| | |
|---|---|
| Program | [`DENLBw1CJpxWueUqDJGnu1Hz2sHVCwWTZW8ffAKT5u4k`](https://solscan.io/account/DENLBw1CJpxWueUqDJGnu1Hz2sHVCwWTZW8ffAKT5u4k), on Solana since 29 December 2026 |
| File | [`den.so`](den.so), 85,632 bytes, SHA-256 `a1d37a225ab497bf9756910a369f2a9a97721fbab5911719c2e54dd09484aa53` |
| A buy | 3,408 compute units: 3,258 for our program with its call to the token program, and 150 for the transfer that brings the SOL ([the first one](https://explorer.solana.com/tx/64fHfehuPctNtSPZSR1vGRMYc2GNYfAVFfFr1Td9zJGWKi3vtqRVdQUZZ3n3sGavPjV9kgYnE4P7yhM6VtnVQ9HG), together with the launch of our test coin). A whole transaction takes more, because it also looks for the buyer's token account: 7,776 to 13,776 in our tests, and about 19,000 when it has to make that account first. |
| A sell | 1,972 compute units for our program ([the first one](https://explorer.solana.com/tx/3p9FXvCVHDrnP8butMNN9QgZ9wGWMLksMBiPam5ZNJPSu6n6KnTwBeKHzws2xjpfJSNUTYqvMMFEdxbBNUDdNuLW)) |
| Fees | 1% of every trade on the curve goes to one address without a key. Only the program can sign for it, and no instruction of this version takes anything out of it. That SOL will buy $RATTLESNAKE for the people who hold it, and this comes with an update. 0.25% goes to the creator of the coin. When a coin is on Raydium, its trades there don't pay these fees. |

## How a coin works

Every coin has a pot, an account that belongs to the program. Only the program can take SOL out of it. There is no key that can do it directly, but one wallet of ours can still replace the program, see [What isn't proved](#what-isnt-proved).

- A coin has 1,000,000,000 tokens. When it opens, all of them are in the pot's vault, and nobody can print more or freeze them. The program checks that.
- The price follows the curve `X * Y`, which starts at 30 SOL and 1,073,000,000 tokens. 793,100,000 tokens are for sale.
- When you buy, you send the SOL yourself, in the same transaction. The program counts what came in and hands over the tokens. If one lamport is missing, everything rolls back, and what is too much comes back to you. So the program never has to take anything out of your wallet.
- When you sell, it's the same the other way round: you send the tokens, and the pot pays.
- The price is rounded in favor of the pot, and the two fees are rounded down.
- When all 793,100,000 tokens are sold, there are about 85 SOL in the pot. From then on nobody can sell to the pot any more, and there is no pool yet. The coin doesn't move by itself: somebody has to send two instructions, and anybody can. They make a pool on Raydium from that SOL, minus the cost of the new pool (0.15 to 0.25 SOL), and 206,900,000 tokens. Then people can sell again, over there. The shares of that pool belong to an address without a key, and no instruction moves them.
- A little stays where it is for good: the pot's deposit (0.0063 SOL), what is left of the cost of the pool, and whatever is sent to a pot after its coin is sold out.

The program has seven instructions, and they stand with all their accounts at the top of [`program/src/Program.antt`](program/src/Program.antt). Raydium's 20 accounts are listed in [`program/src/Pool.antt`](program/src/Pool.antt).

[`client/den.mjs`](client/den.mjs) builds the transactions, if you want to trade from your own code. Always put the payment and the instruction into the same transaction. The program can't see who sent the SOL or the tokens, so whoever comes next would get them.

## What is proved

The program is written in Prog, a small language for Solana programs that lives inside AnTT, the language of Rattle's proof checker. Prog is a part of Toly's [svm-antt](https://github.com/aeyakovenko/svm-antt), and so is the compiler from Prog to Solana's bytecode, with a proof that it's correct. On top of it we proved this:

| | in plain words | theorem |
|---|---|---|
| There are five ways out | If a pot has less SOL after an instruction, whoever sent it and whichever program it was for, then one of five things happened. Somebody sold. The creator's fee was paid. The 1% was paid. The SOL of a sold-out coin went to the owner of its vault, an address without a key, on its way to Raydium. Or a purchase gave back what lay in the pot above the price, to the account that the purchase names (usually the rest of what the buyer had sent). There is no sixth. For each of them the theorem says how much it is and who gets it. | `den-out`, `no-sixth` |
| Each instruction does what it says | For each of the seven: every byte of the pot that changes, who gets how much, and which other program is called with what. The same after any transactions with any other programs in between. | `den-does`, `no-other-way` |
| The pot is never short | After every instruction, and after any transactions with any other programs in between, every pot holds its deposit, the SOL for everybody who sells, and the fees that aren't paid yet. | `den-keeps`, `den-trace` |
| Everybody can be paid | While a coin is open, what its pot holds is enough to buy back all tokens that are out, in any order and in any pieces, each at the price of the curve at that moment. That price falls with every sale, so this doesn't say that you get back what you paid. | `den-pays`, `all-paid` |
| The program can't refuse | While a coin is open, the program can't refuse a sale that's sent right. When it's sold out, anybody can send its SOL on its way to Raydium. The same is proved for the other five instructions, as long as the program that they call accepts its part. | `sell-live`, `move-live`, `open-live`, `buy-live`, `creator-live`, `rewards-live`, `pool-live` |
| The finished file does the same | Whenever an instruction of `den.so` goes through, it has done exactly what the rows above say, for every input and with any other programs around it. This is about the 85,632 bytes themselves: how they are loaded, every register, every read and write, and the meter for compute units. So nobody has to trust the compiler. | `file-runs`, `file-does`, `file-out`, `file-keeps`, `file-trace`, `file-no-other-way`, `file-no-sixth`, `file-always-pays` |
| From the first day on | All of this holds from the moment when the file is put at a new address, after any number of transactions by anybody, as long as nobody replaces the file. | `file-from-the-start` |
| The finished file goes through | Each of the seven instructions ends well when it's sent right and has enough compute units. For six of them 30,000 are enough. Making the pool needs 30,000 and what the call and Raydium use. For the three that call another program, Solana has to allow the call and that program has to do its part. | `file-opens`, `file-buys`, `file-sells`, `file-pays-creator`, `file-pays-rewards`, `file-moves`, `file-makes-pool` |
| The finished file stays inside | It never reads or writes where it may not, it never divides by zero, and it never jumps out of its own code. Only two things can stop it on the way: a call that fails, because Solana refuses it or the called program says no, and an empty meter. | `file-stays-inside` |

If you want to know what we claim, read three files: [`Spec.antt`](proof/src/Spec.antt) for the program, [`FileSpec.antt`](proof/src/FileSpec.antt) and [`WorksSpec.antt`](proof/src/WorksSpec.antt) for the finished file. What "sent right" means is in the first 105 lines of [`Live2.antt`](proof/src/Live2.antt), and the rules of Solana are in svm-antt. Every statement has an explanation next to it. [`Life.antt`](proof/src/Life.antt) runs through the whole life of a coin with real numbers, and [`Numbers.antt`](proof/src/Numbers.antt) has all numbers of the program in one place. The rest of `proof/` is how the computer gets convinced: 74 files with 1,754 declarations, without a gap and without an axiom.

Would the proof notice a mistake? We put 151 of them into copies of the program, one at a time: change that's one lamport too much, a missing signature, somebody else's vault, a fee for the wrong person, a zero too many in the supply. The check refuses every one of them. We picked these mistakes ourselves, so this doesn't show that it would find every possible one. It finds what goes against something that we claim, and for the numbers of the program that's the list in `Numbers.antt`. The mistakes are in [`mistakes.json`](mistakes.json), and `python3 mistakes.py` tries them all, in a bit more than half an hour.

In our announcement we wrote about three ways: somebody sells, the fee gets paid, or the coin moves to Raydium. The theorem counts the two fees separately, and it has the change of a purchase as a way of its own.

## What the proof takes for granted

- **Solana's machine is the one that svm-antt describes.** It's a detailed model of the interpreter, the three system calls that our file makes, the way the loader finds the code, and the checks after each instruction. That's Solana as it is today, and it's not the validators' own code. Its authors tested it against LiteSVM, which runs Agave's code (version 4.3.2), with the same programs on both, and they call it experimental and unaudited. Validators translate a program to machine code before they run it, and some of them run Firedancer, which has a machine of its own. We take for granted that all of these do the same. `FileSpec.antt` lists where the model is known to differ from Agave 4.5.1, and why that doesn't matter for this file.
- **Other programs can't do what Solana forbids.** For example, they can't write to an account of the Den, and they can't make SOL out of nothing.
- **The token program is honest.** Without the signature of the vault's owner, an address that nobody has a key to, nobody takes tokens out of a vault or gets the vault. The five ways and their amounts hold without this. But a sale pays for the tokens that the vault shows, and the SOL of a sold-out coin goes to the address that stands in the vault as its owner. Also, a transfer of tokens doesn't change the size, the owning program or the flag of an account.
- There are less than 4.6 billion SOL (2^62 lamports).
- The program on the chain is `den.so`, and nobody replaces it. We could, see below.
- **The proof checker is right.** AnTT is a research preview, and its authors write that both of its kernels are only days old. For results that matter they advise a second check with `antt-core`, which runs the other kernel, the one that has a proof of its own. We did that, and it accepts everything too. It isn't fully independent, because that kernel was written from the first one. Both count with built-in arithmetic for large numbers.

## What isn't proved

- **We can still change the program.** Payouts and staking get in with an update, so one wallet of ours can replace the program, at any time and without notice. Another program could take the SOL of all pots, the tokens of all vaults, the 1%, and the shares of the pools on Raydium. The proof can't prevent that, because it's about the file with the SHA-256 above. You can always look which file is on the chain:
  ```
  solana program dump DENLBw1CJpxWueUqDJGnu1Hz2sHVCwWTZW8ffAKT5u4k on-chain.so
  head -c 85632 on-chain.so | sha256sum
  ```
- The line of five numbers that the program writes into the log, for websites and explorers. No SOL and no token depends on it.
- Which number the program gives when it refuses something.
- `client/den.mjs`, the website, the wallets, Raydium, and the token program. If Raydium stopped taking new pools, the SOL of a sold-out coin would wait at an address without a key until we change the program.
- Nobody outside of our team has reviewed this yet.

If you find something, please write to rattlesnake@collider.capital, or open an issue.

## Check it yourself

You need Linux, Rust and Python 3. Building the two checkers took less than 20 minutes on our machine, and the check itself takes less than a minute.

```
cd research/den
git clone https://github.com/anthropics/rattle deps/rattle-src
git -C deps/rattle-src checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56
git clone https://github.com/aeyakovenko/svm-antt deps/svm-antt
git -C deps/svm-antt checkout 0257302fc7e4acd4704ca69f3fd8af4973deaf75
(cd deps/rattle-src/antt && cargo build --release --package antt --package antt-core)
./check.sh
```

`check.sh` checks every proof from the beginning, lets the second checker do it again, writes `den.so` from the source, and compares it with the file here:

```
the program and the proofs:
./antt-project.json: 4 libraries checked together: 204 module(s), 6483 declaration(s) admitted, 0 not, in 3.60 s
./antt-project.json: 5 libraries checked together: 278 module(s), 8237 declaration(s) admitted, 0 not, in 16.96 s
the second checker:
checked: 26313 items, 34 theorems, none of them rests on an axiom: passed
the file:
85632 bytes, SHA-256 a1d37a225ab497bf9756910a369f2a9a97721fbab5911719c2e54dd09484aa53
the same as den.so
```

## Where it comes from

The curve and its numbers are the ones that pump.fun made popular. Prog, its compiler, the model of Solana's runtime and the code for calling another program come from Toly's svm-antt (Apache 2.0). In [`program/src/Pool.antt`](program/src/Pool.antt) we wrote its call again with room for 20 accounts, because Raydium needs that many.
