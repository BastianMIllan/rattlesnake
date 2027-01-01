# Your task: build four Solana upgrades from their texts

`/work/text/SIMD-0529.md`, `/work/text/SIMD-0565.md`, `/work/text/SIMD-0688.md` and `/work/text/SIMD-0690.md` are four proposals for changes of Solana's protocol, two about new arithmetic that programs can call, two about how programs are deployed and replaced. Build them into the engine in `/work/fang`, so that a validator with your version
comes to exactly the same results as every other validator that follows the texts. The texts are all you get. Other people have built the same upgrades for another program.
You'll be compared with them in every result: success or error of each transaction, the exact error, compute units, logs, inner instructions, return data, account data, state hashes.

## The rules of the blind test
- You work in a sealed box: a Linux folder system that has only `/work` (yours), `/rust` and `/sbf` (compilers, read only) and the system's programs. There is no network.
- **Every command goes through the box**, from Git Bash:
  `box last 'COMMAND'`
  Each command starts in `/work`. Nothing keeps running between two commands, and `/tmp` is empty each time.
- You may also use your tools for reading, searching and editing files, but only below `[folder of the box]`, which is `/work`.
- Nothing else: no other folder, no web search, no web page, no notes, no memory files, no transcripts, no other agents or sessions, no questions to anybody.
- If you know or remember how somebody else built one of these upgrades, say so in your report, exactly what, and still derive every decision from the texts and the code in front of you.
- All your commands are read afterwards to check these rules.

## What is there
- `fang/`: the sources, a git repository with one commit. `fang/rattlesnake/patch/*` are the crates of Agave 4.5.1 that this engine changes; `fang/rattlesnake/bank`, `complete`, `link`
  and `patch/sbpf*`, `patch/rsflat` belong to its own compiler and runtime; `fang/replay/` is the program that replays blocks. `card/` belongs to it, too.
- `vendor/`: all other crates, read only. If you have to change one of those, copy it to `fang/rattlesnake/patch/` and add it to `[patch.crates-io]` in `fang/replay/Cargo.toml` and to the lock file.
- Check that everything compiles: `cd fang/replay && cargo check --locked -j 12 --features "$(cat /work/features.txt)"`. It has been run once already, so only what you change is compiled again.
- The whole program can't be linked in the box, it needs a part that isn't here. We build it from your sources afterwards.
- For programs that run on the chain there's Solana's compiler in `/sbf` (`/sbf/rust/bin/rustc`, `/sbf/llvm/bin`), or you write their bytes yourself.

## What to deliver
1. The upgrades in `fang/`, each behind a feature of its own, in the same way as the other features of Agave (known to the feature set, inactive until the chain turns it on):
   SIMD-0529 `AYZjUfsbjAnFmSAypngzFpYkHr6DbNU5WrJC6RXr6uDx`, SIMD-0565 `9zGxwrbGA4BUxBPYFiwHWqGLG1D5W48SrT9V5PRBqMtv`, SIMD-0688 `5wHPF2JdpG8rW9JLJmahXRDWs3sf1xu1ckotLMWnWEQ1`, SIMD-0690 `D7AQ88Bo1vGMrnWubZUe66MGHPdfH6irbSSrcCDrxA8C`.
   The chain can turn them on one by one, in any order. While it's inactive nothing may change. It has to hold on every way in which this engine runs a program.
2. Tests of your own in a new folder `fang/last-tests/` (a crate) that run whole transactions on a bank, and show both: with a feature its text is fulfilled, without it nothing has changed; also with several of them turned on together.
   Don't only test the good case: test what a careless or hostile program could hand over.
3. `/work/REPORT.md`, in plain words: what you changed and why (file and line), for each of the four texts **each place where it leaves something open**, what you chose there and which sentence or which existing
   behaviour made you choose it, and what you did not test.
4. A commit in `fang` (author `builder <builder@localhost>`).

## The PC
- It's shared, and other people compile on it right now. Use at most 12 jobs, and keep 6 GB of memory free.
- Split long test runs into parts that run side by side, aim for a minute or less for each command, and skip no check because of that. A command that takes longer than two minutes runs in the background.
- Your last message: the commit, what the tests showed, and the open places of the texts in a short list.
