# Pocket Signer: a Solana signer for the Game Boy Color

It reads a Solana transaction, shows you everything that's in it, and signs it when you hold A. It's made for the Game Boy Color, so it should run on the ModRetro Chromatic too. The program that reads the transaction is written and proven in Lean.

![The cartridge opens a transaction that sends 1.5 SOL, shows all of it, and signs it](pictures/clip.gif)

On 30 December 2026 toly [asked](https://x.com/toly/status/2138350766436094401) for a "Modretro game boy signer with full tx parsing in lean". This is ours.

> **It only signs with a test key that everybody knows**, the bytes 0, 1, 2 and so on up to 31. Never send anything of value to its address. There's no way to put your own key in, and that's on purpose: this is an experiment, and nobody outside of our team has reviewed it.

| it shows what a call does | it warns you | it signs | and gives you the signature |
|---|---|---|---|
| ![SEND SOL, 1.5 SOL, from, to](pictures/send.png) | ![WARNING, GIVES UP CONTROL](pictures/warning.png) | ![SIGNING, with the snake](pictures/sign.png) | ![SIGNED, with the signature](pictures/signed.png) |

## Get it

[`signer.gbc`](signer.gbc), 2 MB. It's a normal Game Boy Color file (MBC5, no save memory). Write it onto a cartridge that you can write to, or open it in an emulator.

We ran it in [SameBoy](https://github.com/LIJI32/SameBoy) 1.0.5 and in the small emulator that's in this folder. **We haven't run it on a real device yet.** If you do, please [tell us](https://github.com/BastianMIllan/rattlesnake/issues) how it went.

| | |
|---|---|
| Up, down | one line |
| Left, right | one page |
| Hold A for two seconds | sign, but only after the last line has been on the screen |
| B | refuse |

Six transactions are built in: sending SOL, sending a token, a swap with lookup tables, a payment in the new v1 format, a "free airdrop" that quietly takes your token account, and a broken one. Any other one comes in over the link port, and the signature goes back the same way. [`link.py`](src/ui/link.py) makes and checks what goes over the cable. There's no program for a USB adapter yet.

## Check it yourself

You need Linux, [Lean](https://lean-lang.org) through elan, Python 3 and gcc.

```
cd research/pocket-signer
./build.sh
```

That checks every proof, lets Lean write the reader, and puts the cartridge together from the sources. It takes about 20 seconds, and you get the same `signer.gbc` as ours, byte for byte.

```
./test.sh
check/solana/run.sh
```

The first one plays the cartridge like a person would, from the title to the signature, and takes about a minute. It needs Python's `cryptography` package. The second one compares our reader with Solana's own code. It needs Rust and takes about a minute, too. `./test.sh all` goes through the rest: the buttons, every byte of a message, the signatures, the assembler and the emulator.

## What's proven

All of this holds for every possible message, not just for the ones we tried. It's plain Lean 4.36.0 without Mathlib, and it rests on Lean's three standard axioms only.

| in plain words | theorem |
|---|---|
| The reader takes a message exactly when it's a well-formed Solana message. Nothing is left over, so nothing can hide behind the end. | [`parse_iff`](src/lean/Reader/ParseProof.lean) |
| The same bytes never have two meanings. | [`one_meaning`](src/lean/Reader/ParseProof.lean) |
| The text of an amount, read back, is the amount in the message, for every number and every count of decimals. With the same decimals, two different amounts never look the same. | [`dec_value`, `dec_inj`](src/lean/Reader/Amount.lean) |
| The reading program on the cartridge gives exactly the answer and the text that the specification says. So it takes exactly the well-formed messages, too. | [`reader_correct`, `accepted_iff`](src/lean/Reader/Check.lean) |

The last one needs a word. The reader isn't written in the Game Boy's machine code. It's a program of 16 KB for a tiny reading machine that is defined in Lean, and Lean itself writes its bytes for the cartridge. On the Game Boy, a small interpreter runs them.

What a well-formed message is stands in [`Spec.lean`](src/lean/Reader/Spec.lean), written after the source of `solana-message`, which Agave uses, and what the screen says about it in [`Show.lean`](src/lean/Reader/Show.lean) and [`Table.lean`](src/lean/Reader/Table.lean). A computer can check the proofs, but only a person can see that these three files say the right thing. So that's the place to look first.

## What isn't proven

- **The interpreter** that runs the reader on the Game Boy ([`reader.asm`](src/lean/reader.asm), about 1,500 lines). It also does the compact numbers, base58 and the decimals, and the proof takes those for granted. The same goes for the step from the program to its bytes and for cutting the text into lines of 20 characters. All of that is tested.
- **The size of numbers.** Lean counts as far as it likes, the cartridge up to 65,535. A short message can claim to have 65,535 addresses, and 32 bytes for each of them is too much for the cartridge. It notices that and refuses, but that's tested and not proven.
- **The signing, the screens and the link port.** They're tested too.
- **The words.** That an instruction called SEND SOL really sends SOL comes from our table.

The key isn't protected against somebody who has the device in their hands, either. With a key that everybody knows that's no loss, but it's one more reason not to use this for real money.

## What we tested

| | |
|---|---|
| The reader against Solana's own parser, the one in Agave 4.5.1 | 10,073 messages, 3,000 of them real ones from mainnet, and 300,000 randomly damaged ones. Ours is stricter in two points: it refuses bytes behind the end, which 11,277 of them had and which Solana's parser ignores when it's called on its own, and it refuses two that are longer than 4,096 bytes. For all the others both say the same. |
| The words of our reader against what that parser reads | All 86,105 messages that both take: the format, the signers, every account and what it may do, the lookup tables, the limits, the blockhash, and the data of every instruction that we don't know. All the same. |
| Is every byte visible? | We changed one byte at a time, every byte of 90 real transactions and of the five built-in ones that can be signed, and 38,581 places in others. Each time the reader refused the message or showed something else. |
| The cartridge against the Lean specification | 10,073 messages, 1.3 million lines of text, no difference |
| The whole way, from the title to the signature | 660 runs with the buttons and the link port. The words are read off the pictures. In no run did it sign what the reader refuses, however long we held A. In 8 more runs, a second message that came in over the cable didn't take the place of the one on the screen. |
| The signatures against the `cryptography` library | 3,200 messages with 1,600 keys, the first three examples of RFC 8032, and 300 real transactions with the test key put in as the first signer. All the same, byte for byte. |

## What it knows

All three formats: legacy, v0 and v1. The usual calls of Compute Budget, System, Token, Associated Token, Memo and Stake are shown in plain words, and so are the ones that Token-2022 shares with Token. For everything else it says UNKNOWN PROGRAM or UNKNOWN CALL and that it can't tell what it does, and then it shows all accounts and all the data.

- Accounts from a lookup table are shown as "TABLE 1 ENTRY 23" with a warning, because their address isn't in the message and the cartridge can't know it.
- Token amounts have a decimal point only if the message says how many decimals there are. If it doesn't, you see the raw number and a warning.
- Calls that hand something over, like a new owner for your token account, get a warning of their own.
- If the transaction uses a durable nonce, it warns you that your signature may never expire.
- The priority fee is shown as its price per unit. We don't work out the total, so a very high one doesn't get a warning.
- Legacy and v0 messages can be longer here than the 1,232 bytes that fit through the network.
- A text in a memo can't pretend to be one of our headings. Everything that isn't a plain character is shown as its code.

Reading takes about a third of a second, and up to 2.6 seconds with hundreds of accounts from lookup tables. The first signature of a small transaction takes 5.4 seconds, because the cartridge works out the public key too, and later ones take 3.3.

## What's in here

| | |
|---|---|
| [`src/lean`](src/lean) | the specification, the reader, the proofs, and the interpreter for the Game Boy |
| [`src/sign`](src/sign) | SHA-512 and Ed25519 for the Game Boy's processor, which can't even multiply |
| [`src/ui`](src/ui) | the screens, the snake, the link port, the built-in transactions |
| [`src/tools`](src/tools) | the assembler and the emulator that we wrote for this |
| [`check`](check) | the tests |

Game Boy is a trademark of Nintendo. This is a hobby project, and Nintendo, ModRetro and the Solana Foundation have nothing to do with it.
