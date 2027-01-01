# A Solana upgrade, built three times from its text alone

Every change of Solana's protocol starts as a text, a SIMD. Each validator team then turns that text into code, and all of them have to arrive at exactly the same result. If two teams read one sentence differently, their validators compute different state hashes, and the network can split.

So we tried to find such sentences before the proposal is switched on anywhere. We gave the text of [SIMD-0676 "On-Chain Epoch Stakes"](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0676-on-chain-epoch-stakes.md) to three AIs, two Claudes (Opus 5.6) and one DeepSeek (V4.1-Flash-1214). Each built it alone into a copy of Fang, our engine, which is Agave 4.5.1 with our changes. DeepSeek started from the public version, which has Anza's code for the twelve upgrades described below, and the two Claudes from one in which other AIs had built those twelve from their texts. None of them was shown the others' code. Then we ran all three on the same chains and compared every block.

- **53 chains for the ordinary cases (535 blocks),** 25 of them with a snapshot changed in one place: every state hash is the same in all three, already in the versions built from the text alone. The same doesn't mean right. In 44 of these chains the feature is on from the genesis block, and all three engines publish epoch 0 there. As we read the author's prototype, it doesn't, so its hashes would differ from the first block on ([question 3](QUESTIONS.md)).
- **130 chains for unusual situations:** the first versions of all three agree in 99, counting hashes, money and decisions. After the repairs described below it's 120, and the two Claudes agree in all 130.
- **[Four questions](QUESTIONS.md) about the text** that we would ask its author. The rules in Lean name 32 places that can be read in more than one way, and these four seem to matter most. Two of them can matter on a live network: whether the commissions of a boundary are paid before or after these accounts are written and closed, and how many epochs of stakes a snapshot has to carry.
- **[A judge in Lean](lean):** the rules of the text, and a program that is proved to say yes exactly when a recorded chain follows them. The last version of each engine is accepted in all 259 recordings, each with the one reading of the open places that fits it best. The versions built from the text alone came to 255 of 259, 250 of 259 and 248 of 261 in the same way. With the reading that seemed nearest to us, the last versions come to 252, 252 and 257.

There is public code for SIMD-0676, and we missed it. The author of the proposal, sam0x17, has a prototype in his fork of Agave. He links it in the description of the proposal's own pull request [676](https://github.com/solana-foundation/solana-improvement-documents/pull/676) ([91ed2dc](https://github.com/sam0x17/agave/commit/91ed2dc51fc93308ef0363fb3d3c1ededa8838e1), 2 December 2026) and in that of pull request [768](https://github.com/solana-foundation/solana-improvement-documents/pull/768) ([4049709](https://github.com/sam0x17/agave/commit/4049709d0067b38ac50a9f87f94b507cf346453d), 14 December 2026, with the entries of 248 bytes that today's text has). His comments on pull request 676 link earlier versions, back to October 2026. We searched on 31 December and on 1 January, and missed it each time. None of the three AIs was given it, and their boxes had no network. Whether something of it was in their training data can't be checked. As far as we know, it isn't merged into Agave.

We have read the prototype, and we haven't run it against our engines yet. It does several things differently from all three of them. Two change the accounts of a chain: it pays the commissions of a boundary before it writes and closes the accounts, and with the feature on in the genesis block its first account is that of epoch 1, not of epoch 0. As we read it, it also refuses a snapshot with only five epochs in the manifest once there are more than five accounts, and it treats accounts of this owner that it didn't publish differently ([questions 1 to 4](QUESTIONS.md)).

There may be private code as well, which we can't see. A related project with another approach is Blueshift's [epoch-stakes-program](https://github.com/blueshift-gg/epoch-stakes-program): an on-chain program to which anybody can publish the stakes of the current epoch, without a change of the protocol.

**What is proved and what isn't.** The proof is about the judge: it follows the rules that we wrote down. Nothing is proved about the three engines, and no proof can show that we read the text rightly. AIs that hadn't written the rules checked them against the text, and nobody outside of our team has reviewed any of this. It's an experiment, not code for a validator.

## What we tried before: twelve upgrades with a known answer

Before that, AIs built twelve proposals for which Anza has public code, each one once, and we compared with that code. This tests the step from the text to the code, not the comparison of three builds and not the judge. Ten of the twelve are the same in every test that can happen on mainnet. SIMD-0685 lacks one log line that the text doesn't name. SIMD-0670 differs in four edge cases that the text doesn't name, and three of them change the state, so two validators would disagree there. Anza's public code may have been in the training data of the AIs. The prototype of SIMD-0676 is public too, so the same can be true for the three engines here. Everything is in [`twelve-upgrades`](../twelve-upgrades).

## What went wrong, and what noticed it

The first versions weren't perfect. Each AI was told a situation in which its own engine seemed to go against the text, and the section of the text, but never what another engine did. It decided for itself whether to change something. Both stages are here as separate patches. The table is in the order in which it happened.

| noticed by | what |
|---|---|
| comparing the three engines | 11 places in which at least one engine went against the text: two in Claude A, seven in Claude B, four in DeepSeek. In two of them both Claudes had made the same mistake, and only DeepSeek followed the text |
| chains with epochs as long as on mainnet | DeepSeek loaded a snapshot in which a published account was missing, if the epoch was long enough ago |
| the rules in Lean, first edition | both Claudes skipped a check when a snapshot is loaded only up to a given slot. We had seen that difference in the comparison and let it pass. The text names no exception, but it doesn't speak of such partial loads either |
| the rules in Lean, first edition | an account of the owner that the engine itself hadn't published: DeepSeek closed it if it belonged to an epoch without blocks, but never if it came from before the activation. Asked about it, DeepSeek chose to close both. Today we count this as an open place ([question 4](QUESTIONS.md)) and not as a mistake. Three chains agree since then |
| AIs that checked the Lean rules | DeepSeek lost older stakes that the manifest didn't have any more, although an account had them |
| chains written after that | Claude A took an account with the right bytes from the genesis file for one that it had published itself |
| all chains again after every repair | one of DeepSeek's repairs brought a new mistake: a chain that was loaded, saved and loaded again was refused |
| the rules in Lean, third edition | all three made identical blocks, and still DeepSeek's memory held stakes that its chain had never selected. They came from an account at the address of an epoch without blocks |

Each of these checks found something new. So we don't claim that nothing is left.

All three AIs also noticed a weakness in existing code: `StakeHistory::get` returns the entry of another epoch if an epoch had no blocks. It was public already, with a proposed fix by somebody else ([solana-sdk#1145](https://github.com/anza-xyz/solana-sdk/pull/1145), 25 December 2026), which says that clusters don't skip epochs. The new code of all three avoids that function.

## Limits

- **All three sit on the same engine.** A mistake in Agave or in our changes would be in all three. An independent build, for example on Firedancer, would say more.
- **Two of the three are the same model.** They can misread a sentence in the same way. In two places they did, and in a third one both had skipped the same check.
- **Our own chains only.** SIMD-0676 isn't active on any network. The two proposals that it needs are: Alpenglow (SIMD-0326) has been active on mainnet since 21 October 2026 (epoch 1064), and SIMD-0357 since epoch 1006. With the new feature switched off, all three reproduce 300 real mainnet blocks: 300 of 300 state hashes and all 128,281 transactions, byte for byte ([the output](engines/real-blocks.txt)).
- **The boxes weren't perfect.** The commands of the AIs ran in a sandbox without network and without the others' files. The tools with which the two Claudes read and edit files ran outside of it and were limited only by their instructions, and Claude B also read the output of its own commands from outside. We checked every call in the logs of both, those of the repairs as well: neither of them used the web or opened a file of another builder. Two things went wrong: Claude B once printed 15 lines of the output of other tasks (nothing about this proposal), and before its last repair one of our own tools had fetched a commit of DeepSeek's into the object store of its git repository. Its log has no command that reads it. Its first version was finished before that.
- **The rules in Lean are the third edition.** AIs that checked the first two found gaps. The first edition was written before its author had seen a result of the three engines, the later ones weren't. The third was frozen before it judged an engine. Two small gaps are known, and neither matters in these recordings ([details](lean#who-checked-the-rules)).

## What is where

| folder | |
|---|---|
| [`engines/`](engines) | the three builds as patches, first version and every repair, with the AIs' own tests and reports, and a script that makes the sources again and checks them |
| [`chains/`](chains) | the 183 chains, what each of them does, and the results of the first and the last versions |
| [`lean/`](lean) | the rules, the judge, the proofs, the attacks, the recorder and the verdicts |
| [`../twelve-upgrades/`](../twelve-upgrades) | the twelve proposals with a known answer |
| [`QUESTIONS.md`](QUESTIONS.md) | the places where the text leaves a choice |

## Times

All on 31 December 2026 and 1 January 2027, UTC-6. Commits and sha256 of every report are in [`TIMES.txt`](TIMES.txt).

| | |
|---|---|
| 19:32, 19:49 | the two Claudes start, then DeepSeek |
| 20:12, 20:34, 21:50 | DeepSeek, Claude B and Claude A hand in their first version, after 24 minutes, 1:02 and 2:18 hours |
| 21:53 to 00:59 | repairs |
| 23:05 | the first edition of the Lean rules is frozen |
| 03:02 | the third edition is frozen. After that it judges the engines |
| 03:20 | DeepSeek's last repair, of what this edition had found |
| 03:28 | the last verdict |
