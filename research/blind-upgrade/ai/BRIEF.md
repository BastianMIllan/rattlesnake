# Your task: build a Solana upgrade from its text

`BLIND/text/SIMD-0706.md` is a proposal for a change of Solana's protocol. Build it into the engine Fang, so that a validator with
your version comes to exactly the same results as every other validator that follows the text. The text is all you get. Other people have built the same upgrade for
another program; you'll be compared with them in every result: success or error of each transaction, the exact error, compute units, logs, account data, state hashes.

## The rules of the blind test
- Work only inside `BLIND` (WSL, distro Ubuntu). You may read the crates that the build uses already
  (`~/.cargo/registry/src/*/`, versions as in the lock files) and the Rust standard library.
- No network: no web search, no web fetch, no curl, no git fetch, no cargo without `--offline`. Don't open other folders below `OUR-FOLDERS` or `OUR-REPOSITORY`,
  no notes, no transcripts, no memory files. Don't ask other sessions or agents, and start no agents.
- If you already know how somebody else built this upgrade, say so in your report, and still derive every decision from the text and the code in front of you.
- Your commands are read afterwards to check these rules.

## What is there
- `work/fang/` : the sources of Fang and its replay program, a git repository of its own with one commit. `rattlesnake/patch/*` are the crates of Agave 4.5.1 that Fang changes,
  `rattlesnake/bank`, `complete`, `link` and `patch/sbpf*`, `patch/rsflat` belong to its own compiler and runtime; `replay/` is the program. Crates that aren't in `patch/` come from
  crates.io as published. If you have to change one of those, copy it to `rattlesnake/patch/` and add it to `[patch.crates-io]` in `replay/Cargo.toml` (and to the lock file, offline).
- `rattlesnake/` : the repository around it. `rattlesnake/fang/checker` is the proved checker of Fang's machine code, `rattlesnake/research/nasdaq-day/build.sh` builds the program.
- `work/agave/` : the same replay program with Agave 4.5.1 as published. Leave it as it is.
- Build: `cd rattlesnake/research/nasdaq-day && OFFLINE=1 SOURCES=0 WORK=BLIND/work BIN=BLIND/bin JOBS=12 ./build.sh fang`.
  **SOURCES=0 matters**: without it your sources are overwritten. A build of the unchanged engine may still be running there when you start; wait for it (cargo's lock does that).
  For quick checks use `cargo check --offline` or the profile `quick` in `work/fang/replay`.
- Run: `blind/bin/fang WINDOW --engine=overlap ...`, options with `--help`-like text when started without arguments. A recorded hour of the chain is in
  `WINDOWS/hour-a` (read only, never write there), with `--slots=192` for a short run. Look at `rattlesnake/research/nasdaq-day/day.sh` and
  `rattlesnake/research/one-hour/replay/contestants.txt` for the switches (`RS_...`) that Fang wants. New: `--activate=ID` makes a feature active from the first block on.

## What to deliver
1. The upgrade in `work/fang`, behind a feature of its own. The proposal has no id yet, so use `Ft1oWKGJUqiM7eXqqp5R2NEyqizjvxb5MwqdENpDe1gN`, in the same way as the other features
   of Agave (known to the feature set, inactive until the chain turns it on). While it's inactive nothing may change. It has to hold on every way that Fang runs or deploys a program.
2. Tests of your own that show both: with the feature the text is fulfilled, without it nothing changed. Include deployments and upgrades, not only units of the parts.
3. `blind/bin/fang` built from your sources with `build.sh`, and one run over `hour-a --slots=192` without the feature that still agrees with the chain in every receipt and state hash.
4. `blind/REPORT.md`, in plain words: what you changed and why (file and line), each place where the text leaves something open, what you chose there and which sentence or which
   existing behaviour made you choose it, and what you did not test.
5. A commit in the repository `work/fang` (author `builder <builder@localhost>`). No push, no other repository.

## The PC
- It's shared. Keep 6 GB of memory free, use at most 12 build jobs, never use drive D:, and stop only programs that you started yourself.
- Start tests that may crash with `prlimit --core=1:1`.
- Keep commands short: split test suites into independent parts and run them side by side in one call, aim for a minute or less for each script. Skip no check because of that.
- From Git Bash: `MSYS_NO_PATHCONV=1 wsl.exe -d Ubuntu --exec bash -lc '...'`.
