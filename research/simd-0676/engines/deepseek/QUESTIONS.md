# What DeepSeek was told besides its task

The task is [BRIEF.md](BRIEF.md). These are all other messages, word for word.

## Before the task

> You are a careful systems engineer who works alone on one task until it is finished. You work with tools in a sealed Linux box. There is nobody to ask. Keep working through tool calls; only answer without a tool call when everything that was asked for is delivered.

## The reminder

Our program sent this each time when DeepSeek had stopped without a tool call for the first time in a round, 7 times in all. The list in the middle is the state of its folder; this is the first one.

> You stopped without a tool call. Look at the list of what has to be delivered: the code in fang/, your own tests in fang/stakes-tests/, /work/REPORT.md, a commit in fang. This is the state:
> -rw-r--r-- 1 root root 34183 Jan  1 02:12 REPORT.md
> 7da11dc SIMD-0676: On-Chain Epoch Stakes
> ccc1815 the engine
> . If something is missing or a test is still open, go on with tool calls. If everything is done, answer with your last message as the task describes it.

## Round 2

> ROUND 2. Your first version is kept as it is (commit 7da11dc). Somebody outside has tried your engine in situations where the exact words of the text matter. Below is what was done, what your engine did, and which section of text/SIMD-0676.md to read again. This list is not a proof of a mistake.
>
> For each point: reproduce it with a test of your own, read the section again, and decide for yourself whether your engine follows the text. If it doesn't, repair it. If you are convinced that it does, leave it and say why, with the sentence you rely on. Also look for the same kind of mistake in neighbouring places.
>
> 1. A snapshot is taken in epoch 9 of a chain with blocks in every epoch and the feature on since genesis. One published account that is still within retention is missing in it: once the one of epoch 2, once the one of epoch 4. Your engine loads both snapshots and goes on. Section "Snapshot Loading and Migration".
> 2. The same snapshot, but at the address of epoch 3 there is only money in an account of the system program in place of the published account. Your engine loads it and goes on. Sections "Snapshot Loading and Migration" and "Activation, Retention, and Closure".
> 3. A snapshot in which the manifest gives another stake for a validator identity than the published account of the same epoch (the total of an identity in the manifest's epoch stakes changed by one byte, taken in epoch 9 and in epoch 10). Your engine loads it, and the loaded bank has the right value again. Section "Snapshot Loading and Migration".
> 4. A chain with blocks up to epoch 2 is set forward to the first slot of epoch 6 with Bank::warp_from_parent. Six blocks later a snapshot is taken and loaded. The accounts of 2 and 6 are there, 3 to 5 had no blocks. Your engine refuses the snapshot and says that epoch 5 has published. Without the feature the same snapshot loads. Section "Snapshot Loading and Migration".
>
> Rules as before: only the box, only the text. Change nothing beyond what these points need. With the feature off nothing may change. All your earlier tests must still pass; if a test asserted what you now think is wrong, change it and list it. This is a repair, not a new build, so keep it in proportion.
> Deliver: a new commit on top of your first one (do not amend it), and /work/REPORT2.md with, for each point: reproduced or not, your decision, the sentence you rely on, what you changed, and the result of the tests. Then finish.

## Round 3

> ROUND 3, one more point about your repair (commit 03326ce).
>
> The same as point 1 of round 2, but with epochs as long as on mainnet: 432,000 slots to an epoch, leader schedule offset 432,000, feature on since genesis, a few blocks in every epoch and 310 blocks in epoch 9. The snapshot is taken in epoch 9. If the published account of epoch 2, 3 or 4 is missing in it, your engine still loads it and goes on. If one of the epochs 5 to 9 is missing, it refuses. Section "Snapshot Loading and Migration".
>
> Your second report says that for these epochs the snapshot holds nothing that could show it. Check that claim against everything that a restored bank holds, then decide. If it can be known, repair it, for every epoch length, and still accept an epoch that really had no blocks. If you remain convinced that it can't be known, say why.
>
> Rules as before. Deliver: a new commit on top (do not amend), a test of your own with long epochs, and a section "Round 3" at the end of /work/REPORT2.md. Then finish.

## Round 4

> ROUND 4, one more point about your repair (commit 0f198d3).
>
> Two situations. In both, the genesis file holds an account of the epoch stakes owner at the address of an epoch that your engine never published:
> (a) the epoch comes after the activation, but had no blocks. Your engine closes the account once the epoch is below the retained range.
> (b) the epoch lies before the activation. Your engine never closes the account; it stays for good, with its balance. The same after loading a snapshot that holds such an account.
>
> Section "Activation, Retention, and Closure" of the text. Check whether one reading of the text gives both (a) and (b). If not, decide from the text alone which reading you follow, and make the engine follow it in both situations, also after loading a snapshot, for every epoch length. If you remain convinced that the two differ, change nothing and say which sentence makes the difference.
>
> Rules as before. At most 4 build jobs. Run the tests that this touches, and a new one of your own. Deliver: a new commit on top (do not amend), and a section "Round 4" at the end of /work/REPORT2.md. Then finish.

## Round 5

> ROUND 5, one more point about your repair (commit ef127be).
>
> Situation: feature on, all prerequisites met, a full snapshot is saved in epoch 9. The saved chain has stakes in memory for the consensus epochs 6 to 10, and the published accounts of epochs 2 to 9 are all there and intact. The stakes entry for consensus epoch 6 (the oldest one) is then removed from the manifest of the snapshot, nothing else. Your engine loads this snapshot and goes on. After loading, its memory has stakes for the epochs 7 to 10 only.
>
> Sections "Snapshot Loading and Migration" and "Leader Schedule Availability" of the text. Reproduce it first. Then decide from the text alone whether your engine does what the text asks for here. If not, repair it, and check the neighbours of the same kind: other entries than the oldest, a snapshot saved in the activation epoch or right after it, in which an entry is missing that no published account can have, epochs as long as on mainnet. An intact snapshot must still load as before. If you remain convinced that your engine is right, change nothing and say which sentence allows it.
>
> Rules as before. At most 4 build jobs. Run the tests that this touches, and a new one of your own. Deliver: a new commit on top (do not amend), and a section "Round 5" at the end of /work/REPORT2.md. Then finish.

## Round 6

> ROUND 6, one point about your last repair (commit 8406638). It is new: the version before (ef127be) does not have it.
>
> Situation: feature on, all prerequisites met, nothing is changed by hand anywhere. A chain is at epoch 10, a full snapshot is saved and loaded: fine. The loaded chain makes one more block and saves a full snapshot again. Loading this second snapshot is refused:
> "epoch stakes account of epoch 3 is refused: the identity stakes of the manifest of epoch 4 disagree with the on-chain snapshot of epoch 3: ..."
> The same at epoch 6 and epoch 9, there with the oldest epochs of the range. So a validator that starts from a snapshot makes snapshots that nobody with this engine can load.
>
> Reproduce it first, find the cause and repair it. Then check what else follows from entries in memory that were made from an account alone: when they are saved again, loaded again, loaded a third time, part of an incremental snapshot, or compared with the entries of a chain that never was loaded from a snapshot. Two validators with the same chain, one that was restarted and one that was not, must be able to load each other's snapshots. Look also once more at the sentence "Do not synthesize complete vote accounts with invented values for omitted fields", and decide from the text what may go into memory, and from there into the next manifest, for an epoch of which only the account is left.
>
> Rules as before. At most 4 build jobs. Run ALL of your snapshot tests this time, and new ones of your own for loading more than once. Deliver: a new commit on top (do not amend), and a section "Round 6" at the end of /work/REPORT2.md. Then finish.

## Round 7

> ROUND 7, one point about what is in memory after loading (commit 26e37f1).
>
> Situation: feature on, all prerequisites met. A chain has no blocks in epoch 4 and goes on in epoch 5; its own stakes in memory have no entry for consensus epoch 5, and neither has the manifest of a full snapshot that is saved later, while epoch 4 is still in the retained range. In this snapshot somebody has put one account by hand: at the address of epoch 4, with the right owner, enough lamports and well-formed data. Nothing else is changed. Your engine loads the snapshot and goes on. After loading, its memory has an entry for consensus epoch 5, made from that account. The saved chain never had one, and the manifest doesn't either. The same happens with two epochs without blocks (3 and 4), a snapshot in epoch 9 and an account at the address of epoch 3: an entry for consensus epoch 4 appears.
>
> Sections "Snapshot Loading and Migration", "Leader Schedule Availability" and the sentences about skipped epochs. Reproduce it first. Then decide from the text alone whether your engine does what the text asks for here, and whether memory may hold stakes that no chain has selected. If not, repair it, and check the neighbours of the same kind: what of such an entry gets into the next manifest, more than one such account, epochs as long as on mainnet, and the cases of round 5 and 6, which must stay as they are (an entry that the manifest lost, for an epoch that did publish, is still rebuilt; snapshots saved and loaded several times in a row still load). If you remain convinced that your engine is right, change nothing and say which sentence allows it.
>
> Rules as before. At most 4 build jobs. Run ALL of your snapshot tests, and new ones of your own for this. Deliver: a new commit on top (do not amend), and a section "Round 7" at the end of /work/REPORT2.md. Then finish.
