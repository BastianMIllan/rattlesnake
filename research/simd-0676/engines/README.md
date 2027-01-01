# The three engines

Three AIs each built [SIMD-0676](https://github.com/solana-foundation/solana-improvement-documents/blob/eeeeb966deb9169b19a81cb03368b981b8d1cb31/proposals/0676-on-chain-epoch-stakes.md), "On-Chain Epoch Stakes", into a copy of Fang, our Solana engine (Agave 4.5.1 with our changes). They had the official text, and we gave them no code for it. This folder has what each of them built, every later change, their tests and reports, and what they were told.

| folder | builder | built from the text alone | last version |
|---|---|---|---|
| [`claude-a`](claude-a) | Claude Opus 5.6 | `first`, commit `3185be1` | `round4`, `5a86017` |
| [`claude-b`](claude-b) | a second Claude Opus 5.6, apart from the first one | `first`, `86383c1` | `round3`, `053f022` |
| [`deepseek`](deepseek) | DeepSeek-V4.1-Flash-1214 | `first`, `7da11dc` | `round7`, `433d0bc` |

## Make the sources

```
./build.sh deepseek first
./build.sh all
```

`build.sh` takes the public engine of [`research/nasdaq-day`](../../nasdaq-day), puts the patches of this folder on it, and compares the mode, the path and the SHA-256 of every file with the commit. It prints for example:

```
deepseek first: 547 files, every one as in commit 7da11dc
```

`all` does it for the 17 versions and takes a second or two. Nothing is compiled. The commits are from the builders' own repositories, which aren't public, so the check shows that the patches are complete. It doesn't show when they were written.

`./build.sh test deepseek last` also runs the builder's own tests.

## They didn't all start from the same engine

- **DeepSeek** started from our public engine. [`base.patch`](base.patch) only tells cargo to use two published crates of Agave from the folder, because the upgrade changes them. Twelve other proposed upgrades are in this engine as Anza wrote them, switched off.
- **Both Claudes** started from the same engine, but without Anza's code for those twelve. Other AIs had built them again from their texts: SIMD-0268, 0529, 0565, 0582, 0596, 0648, 0670, 0683, 0684, 0685, 0688 and 0690. That's [`base-claude.patch`](base-claude.patch), 41 files. [`base-claude-tests.patch`](base-claude-tests.patch) has the four test crates of that work. Neither of them has anything for SIMD-0676.

The reason is that DeepSeek should only get code that was public already. We ran our 53 test chains with both starting engines, so without SIMD-0676, and with all their features on. Both printed the same, byte for byte. So a difference between the three in those chains comes from SIMD-0676. For places that the 53 chains don't reach, we don't know that.

## The versions

Changed lines are those in the engine itself, without tests.

| version | commit | engine lines | what changed |
|---|---|---:|---|
| `claude-a first` | `3185be1` | +835 −12 | the upgrade, from the text alone |
| `claude-a round2` | `1b56a7f` | +26 −25 | closes every expired account of the owner, also those of skipped epochs and from before the activation. Takes a good snapshot that holds one |
| `claude-a round3` | `50ca3a2` | +27 −21 | checks the accounts also when a snapshot is loaded with a limit for its slots, and at the start of the replay program |
| `claude-a round4` | `5a86017` | +13 −10 | fills up an account that the genesis has put there with the right data and too little money |
| `claude-b first` | `86383c1` | +715 −13 | the upgrade, from the text alone |
| `claude-b round2` | `9cf3ce4` | +57 −45 | asks for SIMD-0357 as well, and leaves nothing of the owner below the retained epochs. Takes a good snapshot that holds such an account |
| `claude-b round3` | `053f022` | +21 −17 | checks the accounts in every way of loading |
| `deepseek first` | `7da11dc` | +774 −1 | the upgrade, from the text alone |
| `deepseek round2` | `03326ce` | +93 −17 | refuses a snapshot in which an old account is missing, or the manifest has another stake for an identity. Loads the one of a chain that was set forward by hand |
| `deepseek round3` | `0f198d3` | +46 −22 | the same for epochs as long as on mainnet |
| `deepseek round4` | `ef127be` | +10 −4 | closes expired accounts from before the activation, too |
| `deepseek round5` | `8406638` | +343 −138 | rebuilds stakes that are missing in the manifest from the published account |
| `deepseek round6` | `26e37f1` | +31 −24 | repairs a mistake that round 5 had brought in: the snapshot of a chain that was itself loaded from a snapshot was refused |
| `deepseek round7` | `433d0bc` | +21 −1 | when a snapshot is loaded, an account at the address of an epoch without blocks isn't taken for published stakes any more. The judge in [`../lean`](../lean) had found it |

**Only `first` is blind.** After it we told each builder about situations in which its own engine did something that didn't seem to fit the text. Each message had the situation, what its engine did, and the section to read again, and nothing about the other engines. The builder decided whether it was a mistake. So the later versions show what an AI does with a hint, and not what it finds alone.

## How blind was it?

- **What each of them got:** the task (`BRIEF.md`), SIMD-0676 and the ten texts that it refers to ([`text.sha256`](text.sha256), `./build.sh text` downloads them), the sources of its engine, the other crates, and the compilers. DeepSeek's task differs from that of the Claudes: it has other tools and fewer compiler jobs, and it doesn't say that the others have the same engine.
- **Both Claudes are the same model.** They can misread a sentence in the same way.
- **What they know from before can't be checked.** There is public code for SIMD-0676, a prototype by the author of the proposal ([where it is](../README.md)). We searched on 31 December 2026, before they started, and missed it. None of the three was given it, and their boxes had no network. Versions of it have been public at least since October 2026, and something of it may have been in their training data. All three write in their reports that they know no code for it.
- **A wrong sentence in their task.** Each `BRIEF.md` says that nobody has built this upgrade yet and that, as far as we could find, there is no public code for it. That was our mistake. We left these sentences as they were sent.
- **The box.** The commands of the Claudes ran in [`box/box`](box/box), except those with which `claude-b` read the output of its own commands (see the next point). Those of DeepSeek ran in [`box/boxs`](box/boxs). Both boxes shut out the network, other processes, the home folder, the drives and the other boxes; a command sees only its own folder and, read only, the system, the crates and the compilers. `boxs` also takes away the old file system instead of only hiding it, all rights that could bring it back, and the names of the PC and its users.
- **Where the box ends.** The Claudes also had tools for reading and editing files, and those didn't go through the box. They were told to use them only in their own folder. We checked every call in the logs of both afterwards, in all rounds and with the file tools: 315 of `claude-a` and 269 of `claude-b`. Neither used the web or opened a file of another builder. `claude-a` stayed in its folder. `claude-b` left it only to read the output of its own commands. Once, when its code was finished, this also printed the last lines of other programs' output by accident. Nothing in them was about SIMD-0676, and [its report](claude-b/REPORT.md) describes it. Before its last round, one of our tools had fetched a commit of DeepSeek's into the git folder of `claude-b`. No command in its log reads it, and its first version was finished before. DeepSeek had three tools, and all of them went through its box.
- **An earlier run.** We first started another model, deepseek-v4-pro, and stopped it after 31 turns, because we wanted the newer one. It had only read, and its box was unchanged.

[`box/try.sh`](box/try.sh) makes an empty box of each kind and tries to get out. The scripts are those that we used, but for three things: our paths are settings now, Solana's platform tools are optional, and a box below `/tmp` is refused, because it never worked there. In the first rounds, core dumps were turned off in another way.

## The reports

`REPORT.md` is about the first version: what was changed, every place where the text leaves something open, and what wasn't tested. `REPORT2.md` has one part for each later round. They are word for word as the AIs wrote them. What they say about their work and about the existing engine is theirs, and we haven't checked each sentence. `/work` in them is the builder's folder in the box.

In the `BRIEF.md` of the two Claudes we shortened the paths of our PC in two lines; `13a` and `13b` in there are the names of their boxes. DeepSeek's task and the messages to it are word for word ([`deepseek/QUESTIONS.md`](deepseek/QUESTIONS.md)). Those to the Claudes are summaries.

## Their own tests

We ran the tests of each last version from a clean copy of this folder, with `./build.sh test NAME last` and without network. All of them passed:

| | tests | with compiling, 4 jobs |
|---|---:|---:|
| `claude-a` | 75 | 336 s |
| `claude-b` | 64, and one that only measures time is left out | 257 s |
| `deepseek` | 53 | 123 s |

Those of both Claudes contain chains that were recorded with the starting engine. With the feature switched off, the last versions still come to the same results there. Each builder wrote its tests from its own reading of the text, so they can't show that the reading is right.

## What isn't tested here

- **The whole replay program.** `build.sh` makes only the sources. `research/nasdaq-day/build.sh` compiles them, and it needs Bazel and Rattle as its page says. We did that with the last version of each builder, but not from this folder. The command would be `SOURCES=0 WORK=$PWD/work/deepseek-round7 BIN=$PWD/bin ../../nasdaq-day/build.sh fang`.
- **Agave's own unit tests** of the changed crates. Both Claudes write that they couldn't compile them in the box. DeepSeek's reports don't mention them.
- **The key of the feature,** `2cuCgLgm8oGdMYMJquJQrCqPNCvsipCPibgAXWHuFLuR`, is made up for this test. The proposal has none yet.

## What is where

| | |
|---|---|
| `NAME/first.patch`, `NAME/round2.patch` ... | what the builder changed, one patch for each commit, in this order |
| `NAME/tests/` | its own tests as they are in its last version (the folder `stakes-tests` of the sources). The patches have them, too |
| `NAME/BRIEF.md`, `NAME/QUESTIONS.md` | what it was told |
| `NAME/REPORT.md`, `NAME/REPORT2.md` | what it wrote about its work |
| [`base.patch`](base.patch), [`base-claude.patch`](base-claude.patch), [`base-claude-tests.patch`](base-claude-tests.patch) | from our public engine to the two starting engines |
| [`versions.txt`](versions.txt) | the commits, and one SHA-256 over the list of files of each |
| [`box/`](box) | the sealed boxes |
