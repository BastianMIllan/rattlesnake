# Twelve proposals that Anza has already built

Before we gave three AIs [SIMD-0676](../simd-0676), a proposal that isn't active on any network, we wanted to know how good this works where we can compare with Anza's code. So four AIs built twelve proposed upgrades of Solana into Fang, our engine, from the official texts alone. Then we joined what they had built in one engine and compared it with Agave 4.5.1 as published, which has Anza's code for all twelve, switched off.

- **Ten of the twelve** gave the same result as Anza's code in every test of something that can happen on mainnet.
- **SIMD-0685** lacks one log line.
- **SIMD-0670** differs in four special cases. Three of them change the state, so two validators would disagree there. The text names none of the four, it only says that the same input validation applies. In two of them Anza's version does what the older calls do, and the AI's doesn't.
- **These five places explain every difference in the test blocks.** When we set them as Anza did, all 84,930 results and all 331 state hashes of the test blocks are the same.

**The public code of these twelve may have been in the training data of the AIs.** So this is an exam with some of the answers in reach, not a blind test. [How blind was it?](#how-blind-was-it) says what we know about that.

| proposal | what it changes | tests | same as Anza's | what differs, and why |
|---|---|---|---|---|
| [0268](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0268-raise-cpi-nesting-limit.md) | programs may call each other 8 levels deep instead of 4 | `runtime`: 8,640 transactions, and 20 chains | yes | - |
| [0529](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0529-big-integer-modexp-syscall.md) | a system call for modular exponentiation with big numbers | `math`: 7,200 | yes | - |
| [0565](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0565-secp256r1-syscalls.md) | the curve secp256r1 in the system calls for curves | `math`: 7,200 | yes | - |
| [0582](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0582-instruction-cpi-limit.md) | the limit of 64 instructions counts all top-level instructions from the beginning, so a transaction that goes over it fails earlier | `runtime`: 8,640, and 20 chains | yes | - |
| [0596](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0596-increase-txv1-account-lock-limit-to-96.md) | up to 96 accounts instead of 64 in a transaction of version 1 | `runtime`: 8,640, 506 of them with more than 64 accounts | yes | - |
| [0648](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0648-loaderv3-unbounded-instruction-data.md) | instructions of the upgradeable loader may be longer than 1,232 bytes | `loader`: 8,377 | yes | - |
| [0670](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0670-abiv1-invoke-signed-v2.md) | a system call to call another program with 4 bytes for each account instead of 90 | `invoke`: 50,400, and `price`: 39 | **no**, 48,824 of 50,400 | four special cases, see [below](#simd-0670) |
| [0683](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0683-input-metadata-vm-registers-r3-r5.md) | a program finds the length of its data, the list of its accounts and their number in the registers r3 to r5 | `runtime`: 8,640, and 20 chains | yes, where it can happen on mainnet | only while the older SIMD-0449 is off: then every program except those of the oldest loader fails in Anza's version, and runs with r4 = 0 in the AI's. The text only says that it needs 0449. Mainnet has had 0449 since slot 476,064,000 |
| [0684](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0684-loader-v3-allow-prefunded-programdata.md) | a program can be deployed although its data account has received money before | `loader`: 8,377 | yes | - |
| [0685](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0685-loader-v3-remove-extend-program.md) | `ExtendProgram` always fails | `loader`: 8,377 | all but one log line: 7,567 the same, and 810 in all but the logs | Anza writes "ExtendProgram has been disabled" before the error, the AI nothing. The text names no log line. State and error are the same |
| [0688](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0688-single-program-runtime-environment.md) | a deployment is checked against the rules of its own slot, not of the next one | 60 chains around the change of an epoch | yes | - |
| [0690](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0690-hash-validation-in-program-upgrades.md) | when the runtime itself replaces a program, the new file must have the expected hash | 135 chains around the change of an epoch | yes | - |

"The same" means the same error or success, compute units, fee, logs, inner instructions, return data and balance of the payer for each transaction, and the same state hash (Solana calls it the bank hash) for each block. All twelve were switched on together. In the 20 chains for 0268, 0582 and 0683, 16 are the same, and the 4 others are the case without SIMD-0449.

Do the test blocks reach the upgrades at all? [`tools/reach.sh`](tools/reach.sh) switches them on one by one in Agave. Each of nine changes between 557 and 3,922 transactions ([numbers](results/reach.txt)), and the 506 transactions with more than 64 accounts can't be in a block without 0596. For 0688 and 0690 we didn't count that.

With all twelve switched off, 10,274 of 10,274 results and 78 of 78 state hashes are those of Agave.

**Recorded mainnet:** 300 blocks with 128,281 transactions, from slot 487601029 on.

| | results | state hashes |
|---|---:|---:|
| all twelve off, against what happened on the chain | 128,281 of 128,281 | 300 of 300 |
| all twelve on, against Agave with all twelve on | 128,280 of 128,281 | 300 of 300 |

The one that isn't the same lacks the log line of 0685. These blocks say little about the other upgrades: only two of the twelve change anything in them. With 0683 one transaction costs 6 units more, and with 0685 one `ExtendProgram` fails that worked on the chain. 15 more change after that one, when the state isn't the recorded one any more.

## SIMD-0670

The test blocks are full of mistakes on purpose, so 48,824 of 50,400 isn't a rate for real transactions. [`tools/causes.sh`](tools/causes.sh) counts each case alone:

| | Anza's version | the AI's version | results | changes the state |
|---|---|---|---:|---|
| a program of the oldest loader makes the new call | refuses it (`UnalignedPointer`) | allows it | 850 | yes |
| the instruction can't be read | fails before the 946 units are charged | fails after that, as the older calls do | 480 | no |
| the caller has overwritten the address of an account in its own memory | `MissingAccount` | goes by the index of the account | 227 | yes |
| the list of accounts lies in the input area | `InvalidPointer` | allows it | 19 | yes |

The text names none of them. It says "The same input validation and CU metering apply". Taken at its word, that speaks for Anza's version in the last two rows, where the older calls do the same, and for the AI's in the first two. The case with the oldest loader has a hint: the title of the proposal says "ABIv1", and programs of that loader have an older interface. The AI's [list of places that the text leaves open](ai/0670/REPORT.md) touches all four (numbers 9, 4, 6 and 8), the one with the oldest loader only in half a sentence.

What the AIs of 0683 and 0685 did differently was also on their lists before the comparison ([0683](ai/runtime/REPORT.md), [0685](ai/loader/REPORT.md)).

## How blind was it?

- **What each AI got:** its task (`BRIEF.md` in each folder of [`ai`](ai)), the texts, and the sources of the engine without Anza's code for its upgrades. We took that out with [`engine/without`](engine/without), before they started. The texts are from commit `eeeeb96` of the proposals, [`ai/text.sha256`](ai/text.sha256) has their checksums, and `./build.sh text` downloads them.
- **What the model may know from its training:** all four are Claude Opus 5.6, whose knowledge ends in October 2026. Some of Anza's code for the twelve is older than that. For 0670, Anza opened the pull request on 11 October 2026.
- **What they say they remembered:** the AI of 0268 knew the name of Anza's feature, one of its constants, and that some pools have to be larger. The one of 0529 and 0690 remembered an older system call of the same name that was never switched on, with its alignment check and its error for a length that is too long, and chose the same error. For 0690 it remembered an older function of Agave that does what the text asks: cut off the zeros at the end, take the SHA-256, compare. Its own function has the same shape and the same name for the error ([its report](ai/last/REPORT.md)). For the other nine they say that they remembered nothing. We can't check that.
- **What we had left in the sources by mistake:** Anza's own unit tests for 0582. They show its switch, when the error comes and which one, and the AI ran them on its version. So 0582 wasn't blind.
- **What was in the sources anyway,** in crates that we didn't change: the number 96 for accounts in a transaction of version 1, an unused field that 0683 needs, the field for the hash of 0690, the name of the system call of 0529, and some constants of the curve of 0565.
- **The feature ids** came from us, and are those of Anza's code. The texts of 0268, 0529 and 0648 have other ones in their heads.
- **The rules:** a sealed box without network, and no folder but their own. We went through all their tool calls afterwards (219, 224, 288 and 250), and all of them stayed in their own folder. The commands ran in the box. The tools for reading and editing files ran outside of it and were limited only by the task. The AI of 0670 says in [its report](ai/0670/REPORT.md) that the start of its session showed it an index of our notes, one line each, and that none is about this proposal. The others don't mention it.
- **The order:** each report was finished before we compared that AI's work with Anza's for the first time. The test blocks are ours, and the AIs didn't get them.

All four are the same model, so they may well make the same mistakes.

## What isn't tested

- **Firedancer.** We don't know which choices it has made in the five places, or for 0683 without 0449.
- **The change of an epoch in the whole engine.** `epochs.sh` tests it on chains with a few transactions, and the recorded blocks have none.
- **Where both share code.** Fang is Agave 4.5.1 with our changes: a compiler of its own, a checker for its machine code in [Rattle](https://github.com/anthropics/rattle), and a faster runtime around them. A mistake in the shared part wouldn't show here.
- **The upgrades aren't proven.** All of this is a comparison of results.

## Check it yourself

```
./build.sh
./check.sh all
./epochs.sh
```

`build.sh` builds Agave 4.5.1 as published and our engine with the twelve. It needs what [`research/nasdaq-day`](../nasdaq-day) needs. `check.sh` makes the test blocks, lets both engines run them, and compares. Without `all` it takes only a part of them. It printed here:

```
== twelve
off      results 10,274 of 10,274 the same, state hashes 78 of 78
runtime  results  8,640 of  8,640 the same, state hashes 72 of 72
math     results  7,200 of  7,200 the same, state hashes 36 of 36
loader   results  7,567 of  8,377 the same, state hashes 72 of 72
              810  only logs
invoke   results 48,824 of 50,400 the same, state hashes 13 of 72
              509  units +946
              113  ProgramFailedToComplete -> ok
              108  ProgramFailedToComplete -> ComputationalBudgetExceeded
               76  MissingAccount -> ok
               71  units +1207
               58  ProgramFailedToComplete -> MissingAccount
               55  ProgramFailedToComplete -> InvalidInstructionData
               44  units +1091
               32  ProgramFailedToComplete -> InvalidArgument
               32  only logs and return data
               29  MissingAccount -> ComputationalBudgetExceeded
               27  ProgramFailedToComplete -> Custom
price    results     39 of     39 the same, state hashes  1 of  1
```

"units +946" and the lines after it are the twelve most frequent kinds of differences of 0670, 1,154 of 1,576. To see that the five places explain everything ([what it printed here](results/check-all-choices.txt), [each place alone](results/causes.txt)):

```
./build.sh choices
./check.sh all choices
./tools/causes.sh
```

`epochs.sh` builds one small test program twice, with each of the two engines, and compares what it prints:

```
twelve env  60 of 60 chains the same (19,464 lines)
twelve move 135 of 135 chains the same (4,308 lines)
twelve run  16 of 20 chains the same (72,076 lines)
  different: run: SIMD-0449 off, 0683, nest 0
  different: run: SIMD-0449 off, 0683, nest 1
  different: run: SIMD-0449 off, all three, nest 0
  different: run: SIMD-0449 off, all three, nest 1
```

For the recorded blocks you need a recorded window. [`research/one-hour/data`](../one-hour/data) says how to make one. Ours starts after the snapshot of slot 487601028.

```
./recorded.sh WINDOW
```

`./build.sh ai-loader` and `./check.sh all ai-loader` take what one AI handed in, before it was joined with the rest. The others are `ai-0670`, `ai-runtime` and `ai-last`. Their numbers are in [`results/check-each.txt`](results/check-each.txt), and are the same as in the joined engine. `./build.sh tests` runs the tests that the AIs wrote themselves, 127 in all, and they pass ([`results/tests.txt`](results/tests.txt)). Two of their scripts, `recorded/make.sh` and `mistakes.sh` in `loader-tests`, need things from the box and don't run from this folder.

## What is where

| | |
|---|---|
| [`ai/0670`](ai/0670), [`ai/loader`](ai/loader), [`ai/runtime`](ai/runtime), [`ai/last`](ai/last) | for each AI its task, its report, its patch and its tests. `loader` built 0648, 0684 and 0685, `runtime` 0268, 0582, 0596 and 0683, `last` 0529, 0565, 0688 and 0690. The reports are word for word as they were written. In the tasks the paths of our PC are shortened |
| [`engine/without`](engine/without) | takes Anza's code for the twelve out of the public engine, in four steps. After step 1 it's the engine that the AI of 0670 got, after step 2 the one of `loader`, and so on |
| [`engine/joined.patch`](engine/joined.patch) | what the four AIs built, in one engine. We joined the patches, and only lists of features, imports and a test module collided |
| [`engine/choices.patch`](engine/choices.patch) | a test copy with five choices of Anza as switches, written by us |
| [`tools`](tools), [`programs`](programs) | the generators of the test blocks, the comparison, and the small on-chain programs that they use, with their sources |
| [`epochs`](epochs), [`epochs.sh`](epochs.sh) | the test program for the change of an epoch |
| [`results`](results) | what our runs printed |

Anza's code is in the published crates of Agave 4.5.1. [`results/features.txt`](results/features.txt) has the name that each of the twelve has there.
