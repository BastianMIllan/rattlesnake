# Your task: build a Solana upgrade from its text

`/work/text/SIMD-0670.md` is a proposal for a change of Solana's protocol. Build it into the engine in `/work/fang`, so that a validator with your version
comes to exactly the same results as every other validator that follows the text. The text is all you get. Other people have built the same upgrade for another program.
You'll be compared with them in every result: success or error of each transaction, the exact error, compute units, logs, inner instructions, return data, account data, state hashes.

## The rules of the blind test
- You work in a sealed box: a Linux folder system that has only `/work` (yours), `/rust` and `/sbf` (compilers, read only) and the system's programs. There is no network.
- **Every command goes through the box**, from Git Bash:
  `box 0670 'COMMAND'`
  Each command starts in `/work`. Nothing keeps running between two commands, and `/tmp` is empty each time.
- You may also use your tools for reading, searching and editing files, but only below `[folder of the box]`, which is `/work`.
- Nothing else: no other folder, no web search, no web page, no notes, no memory files, no transcripts, no other agents or sessions, no questions to anybody.
- If you know or remember how somebody else built this upgrade, say so in your report, exactly what, and still derive every decision from the text and the code in front of you.
- All your commands are read afterwards to check these rules.

## What is there
- `fang/`: the sources, a git repository with one commit. `fang/rattlesnake/patch/*` are the crates of Agave 4.5.1 that this engine changes; `fang/rattlesnake/bank`, `complete`, `link`
  and `patch/sbpf*`, `patch/rsflat` belong to its own compiler and runtime; `fang/replay/` is the program that replays blocks. `card/` belongs to it, too.
- `vendor/`: all other crates, read only. If you have to change one of those, copy it to `fang/rattlesnake/patch/` and add it to `[patch.crates-io]` in `fang/replay/Cargo.toml` and to the lock file.
- Check that everything compiles: `cd fang/replay && cargo check --locked -j 12 --features "$(cat /work/features.txt)"`. It has been run once already, so only what you change is compiled again.
- The whole program can't be linked in the box, it needs a part that isn't here. We build it from your sources afterwards.
- For programs that run on the chain there's Solana's compiler in `/sbf` (`/sbf/rust/bin/rustc`, `/sbf/llvm/bin`), or you write their bytes yourself.

## What to deliver
1. The upgrade in `fang/`, behind a feature of its own with the id `GzNCNwQRTZdmHuhgfQ7PYFYX57Sd6Y2is1f5JeDDJTeZ`, in the same way as the other features of Agave
   (known to the feature set, inactive until the chain turns it on). While it's inactive nothing may change. It has to hold on every way in which this engine runs a program.
2. Tests of your own in a new folder `fang/simd0670/` (a crate) that run whole transactions on a bank, and show both: with the feature the text is fulfilled, without it nothing has changed.
   Don't only test the good case: test what a careless or hostile program could hand over.
3. `/work/REPORT.md`, in plain words: what you changed and why (file and line), **each place where the text leaves something open**, what you chose there and which sentence or which existing
   behaviour made you choose it, and what you did not test.
4. A commit in `fang` (author `builder <builder@localhost>`).

## The PC
- It's shared, and other people compile on it right now. Use at most 12 jobs, and keep 6 GB of memory free.
- Split long test runs into parts that run side by side, aim for a minute or less for each command, and skip no check because of that. A command that takes longer than two minutes runs in the background.
- Your last message: the commit, what the tests showed, and the open places of the text in a short list.
