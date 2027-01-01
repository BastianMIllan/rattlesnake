# Your task: build a Solana upgrade that nobody has built yet, from its text

`/work/text/SIMD-0676.md` ("On-Chain Epoch Stakes") is a proposal for a change of Solana's protocol. As far as we could find, there is no public code for it. Build it into the engine in `/work/fang`, so that a validator
with your version comes to exactly the same results as every other validator that follows the text. Another builder gets the same text and the same engine, and neither of you sees the other's work. Afterwards both versions run the same chains
and are compared in everything: the bytes, balance and owner of every account, the capitalization, the state hash of every block, whether a snapshot loads or is refused. Where you two differ, the text is probably not clear enough, and we tell its authors. So your list of open places is as important as your code.

The other texts in `/work/text/` are the ones that 0676 refers to. They are there for their definitions. Build only 0676. Where a text describes something that this engine doesn't have (for example a newer format of vote accounts), follow what 0676 says for the formats that the engine has, and say so in your report.

## The rules of the blind test
- You work in a sealed box: a Linux folder system that has only `/work` (yours), `/rust` and `/sbf` (compilers, read only) and the system's programs. There is no network.
- **Every command goes through the box**, from Git Bash:
  `MSYS_NO_PATHCONV=1 wsl.exe -d Ubuntu --exec OUR-FOLDER/box 13b 'COMMAND'`
  Each command starts in `/work`. Nothing keeps running between two commands, and `/tmp` is empty each time.
- You may also use your tools for reading, searching and editing files, but only below `\\wsl.localhost\Ubuntu\OUR-FOLDER\box-13b\`, which is `/work`.
- Nothing else: no other folder, no web search, no web page, no notes, no memory files, no transcripts, no other agents or sessions, no questions to anybody.
- If you know or remember code for this upgrade or an earlier form of it, say so in your report, exactly what, and still derive every decision from the texts and the code in front of you.
- All your commands are read afterwards to check these rules.

## What is there
- `fang/`: the sources, a git repository with one commit. `fang/rattlesnake/patch/*` are the crates of Agave 4.5.1 that this engine changes; `fang/rattlesnake/bank`, `complete`, `link` and `patch/sbpf*`, `patch/rsflat` belong to its own compiler
  and runtime; `fang/replay/` is the program that replays blocks. `card/` belongs to it, too. This engine keeps some things in memory that Agave reads from accounts again (`solana-runtime/src/bank/known_votes.rs`, `.../flat*`): make sure that what you add holds there, too.
- `vendor/`: all other crates, read only. If you have to change one of those, copy it to `fang/rattlesnake/patch/` and add it to `[patch.crates-io]` in `fang/replay/Cargo.toml` and to the lock file.
- Check that everything compiles: `cd fang/replay && cargo check --locked -j 10 --features "$(cat /work/features.txt)"`. The first run takes a few minutes.
- The whole program can't be linked in the box, it needs a part that isn't here. We build it from your sources afterwards.

## What to deliver
1. The upgrade in `fang/`, behind a feature of its own, in the same way as the other features of Agave (known to the feature set, inactive until the chain turns it on): `2cuCgLgm8oGdMYMJquJQrCqPNCvsipCPibgAXWHuFLuR`. The proposal has no key yet, this one is made up for the test; name the feature `on_chain_epoch_stakes`.
   While it's inactive nothing may change, not one byte. The feature can be active from genesis on or be turned on at any later epoch.
   Publication, funding, retention, closure, the checks at activation and the loading of snapshots all belong to it. Keep everything in the snapshot's own format as it is (the text allows that), but use and check the accounts when loading, as the text demands.
2. Tests of your own in a new folder `fang/stakes-tests/` (a crate) that run whole chains over many epochs on a bank, and show both: with the feature the text is fulfilled, without it nothing has changed.
   Don't only test the good case: accounts that were funded beforehand with too little, enough or too much; transfers to published, expired and future addresses; epochs without blocks and jumps over many epochs; validators that share an identity or a BLS key or have none; equal stakes;
   the same start of an epoch made twice on two forks; snapshots taken in the middle of an epoch and loaded again, also damaged ones; programs and transactions that try to change the accounts.
3. `/work/REPORT.md`, in plain words:
   - what you changed and why (file and line);
   - **each place where the text leaves something open, contradicts itself or another text, or can be read in two ways**, numbered, each with: the sentence or the section, the ways in which it can be read, what you chose, which sentence or which existing behaviour made you choose it, and what another validator would get that chose differently. Put **(!)** before those where a different choice would lead to a different state hash or a refused snapshot;
   - what you did not build or not test.
4. A commit in `fang` (author `builder <builder@localhost>`).

## The PC
- It's shared, and other people compile on it right now. Use at most 10 jobs, and keep 6 GB of memory free. Keep your folder below 12 GB (delete old build output).
- Split long test runs into parts that run side by side, aim for a minute or less for each command, and skip no check because of that. A command that takes longer than two minutes runs in the background.
- Your last message: the commit, what the tests showed, and the open places of the text in a short list, the ones with (!) first.
