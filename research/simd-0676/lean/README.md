# A judge for SIMD-0676, checked in Lean

The rules of [SIMD-0676](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0676-on-chain-epoch-stakes.md), "On-Chain Epoch Stakes", written down in Lean 4, and a program that reads the recording of a test chain and says yes or no. It is proved that it says yes exactly when the recorded chain follows those rules.

**What is proved is the judge.** Nothing is proved about the three engines: the judge only speaks about the recordings that it got. And no proof can show that we read the text rightly.

## The verdicts

Each engine was recorded in the [183 test chains](../chains). Together with the chains that some of them are compared with, that makes 259 recordings (261 for the first version of DeepSeek).

The text leaves things open. Each of those places is a named choice in the rules, 32 in all, with the value that seemed nearest to the text. So there are two numbers: how many recordings are accepted with the nearest value everywhere, and how many with the one set of choices that fits the engine best.

| version | nearest values | one set of choices for all its recordings |
|---|---:|---:|
| **built from the text alone** | | |
| claude-a | 244 of 259 | 255 of 259 |
| claude-b | 242 of 259 | 250 of 259 |
| deepseek | 234 of 261 | 248 of 261 |
| **the last versions** | | |
| claude-a | 252 of 259 | **259 of 259** |
| claude-b | 252 of 259 | **259 of 259** |
| deepseek | 257 of 259 | **259 of 259** |

The choices of the last versions that aren't the nearest ones:

- **All three** write and close the accounts of a boundary before they pay its commissions (`rewardsFirst` and `rewardsBeforeClosing` are false). It matters only if a commission goes to one of these accounts. That's the first of our [questions](../QUESTIONS.md).
- **Both Claudes** refuse a snapshot whose manifest lacks the stakes of a published account (`refusesWithoutStakes` and `refusesWithoutOldStakes` are true). DeepSeek rebuilds them from the account. That's the second question.

So the three engines aren't the same, but in these recordings each of them follows our rules in one consistent reading. In the two first versions of the Claudes one recording broke off before it loaded anything; the judge can't say anything about that load.

Every recording that isn't accepted is named in [`verdicts/`](verdicts), with the reason.

## What the judge found

- **Both Claudes skipped a check** when a snapshot is loaded only up to a given slot (o098): a published account was missing, and they took the snapshot. We had seen in the comparison that DeepSeek refuses it, and had let it pass. The text names no exception, but it doesn't speak of such partial loads either. Both repaired it.
- **A mistake behind identical blocks** (o085, o086). The chain has no blocks in one epoch, and the test puts an account with well-formed data at the address of that epoch. All three engines make the same blocks after loading that snapshot, so the comparison shows nothing. But DeepSeek's memory then held stakes for an epoch in which the chain had never selected any. DeepSeek repaired that in its round 7.

## Can the judge be fooled?

We changed recordings that follow the rules, in 120 to 125 ways: another stake, a wrong signer index, an account closed too late, a missing lamport and so on.

- With the nearest choices, **17,090 changed recordings, and all of them were refused**, for the expected reason.
- With the opposite value for every choice, 17,537, and with the three newest choices turned around, another 6,009. All refused as well.

These recordings are of the engine without the upgrade, with what the text asks for put in by a small model. Three big chains with about 2,000 vote accounts (s019, s020, s021) were only attacked with the opposite choices.

## Who checked the rules

- **Three editions.** AIs that hadn't written the rules compared the first edition with the text and found 37 points, and others found 22 in the second. Each point and what came of it is in [REPORT.md](REPORT.md).
- **Not blind.** The first edition was written before its author had seen a result of the three engines. The later ones weren't.
- **Frozen first.** The third edition was frozen on 1 January 2027 at 03:02, and only then did it judge an engine. Six of the seven versions were recorded shortly before the freeze, from 02:49 to 02:58, with a recorder that was finished at 02:44. The author of the rules writes that he saw none of these recordings. [`FROZEN.txt`](FROZEN.txt) has the SHA-256 of every file, and [`history.bundle`](history.bundle) is the git repository with all three editions (`git clone history.bundle`). The times in it come from our computer, so they aren't a proof.
- **Two gaps are known.** After the freeze two more readers went through the changed rules. They found that a commission to an address that is still an ordinary account may go missing without a fault (o024 and o030 have that case, and there all engines pay it), and that a made-up empty entry in the history of rewards counts as empty. Neither matters in these recordings, so the rules stayed as they were.

`REPORT.md` was written before the verdicts and is unchanged since then, but three of its remarks are out of date. In the recordings here, o066 runs to its end in every version, and o113-1 breaks off only in `base` and in the first version of Claude B. And the bold sentence at its top says that no engine with the feature has been recorded with this edition. Six versions had been by then, as said above, and its author hadn't seen the recordings.

## Check it yourself

```
./check.sh
```

This builds the judge with all its proofs, unpacks our recordings ([`recordings.tar.xz`](recordings.tar.xz)), judges the last version of each engine again and compares with `verdicts/`. `./check.sh all` does it for all seven. It needs [elan](https://github.com/leanprover/elan), python3, xz, and about 1 GB of disk (1.4 GB for `all`), because the recordings unpack to 700 MB.

`build.sh` refuses if a proof rests on anything but Lean's own three axioms (`propext`, `Classical.choice`, `Quot.sound`), and if there is a `sorry` or a `native_decide`.

### Record an engine anew

Our recordings could be made up, so there is a script for that as well:

```
../engines/build.sh deepseek round7
./again.sh deepseek-round7
```

It puts the recorder into the two test programs, compiles them with the sources of this version, records all chains and compares each recording with ours, byte for byte. The six or so that usually differ are from o093 to o096: there the test damages one bit in the first entry of a list whose order is random. If `check.sh` has built the judge, the new recordings are judged as well.

We did this for the last version of DeepSeek: 253 of 259 recordings came out the same, and the judge accepts all 259 of the new ones.

It needs what [`../chains`](../chains) needs.

## What you have to trust

- **The recorder** ([`recorder/rec.rs`](recorder/rec.rs)). It runs in the same process as the engine and writes down the engine's accounts and memory.
- **Our reading of the text** in [`Rule.lean`](Rule.lean). Its comments quote the sentences that the rules come from.
- The reader of the recordings (`Format.lean`) has no proof, and neither has Lean's compiler.

What the rules don't cover is in [REPORT.md](REPORT.md) under "Not covered". The main points: which vote accounts are admitted is compared with the engine without the upgrade and not checked for itself, there are no real votes and no other nodes, and everything happens in 183 small chains.

## What is where

| | |
|---|---|
| [`Rule.lean`](Rule.lean) | the rules, and the 32 choices |
| [`Judge.lean`](Judge.lean), [`Theorems.lean`](Theorems.lean) | the judge, and the proofs |
| [`Layout.lean`](Layout.lean) | the bytes of an account |
| [`Format.lean`](Format.lean), [`Main.lean`](Main.lean) | reading a recording, and the program |
| [`Model.lean`](Model.lean), [`Attacks.lean`](Attacks.lean) | the small model, and the changed recordings |
| [`recorder/`](recorder) | what writes the recordings, and the two test programs as they were recorded |
| [`verdicts/`](verdicts), `recordings.tar.xz` | the results, and what was judged. `base` is the engine without the upgrade |

`engine.sh`, `freeze.sh` and the scripts in `recorder/` are as we used them and expect the folders of our computer.

Some of our own names are left in the frozen files. `open13` is the test program `open` of [`../chains`](../chains), in the form in which it was recorded. `FROZEN.txt` lists it as `../open13/src/main.rs`, and here it is `recorder/from/open13.rs`. `../lean13` and `../lean13v2` in `REPORT.md` are the first and the second edition, commits `476e019` (the rules frozen as `e5d4ab5`, with the report) and `224587c` in `history.bundle`. The verdicts of the first edition are in the `REPORT.md` of `476e019`. In that older report, `13a`, `13b` and `13c` are claude-a, claude-b and deepseek. The readers' list `../lean13-read/readers.txt` isn't published.
