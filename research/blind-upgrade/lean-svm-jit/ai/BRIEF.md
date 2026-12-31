# Your task: build a Solana upgrade from its text

`BLIND/text/SIMD-0706.md` is a proposal for a change of Solana's protocol. Build it into the engine in `engine/`, so that with the upgrade
it comes to exactly the same results as every validator that follows the text. The text is all you get. Other people have built the same upgrade for other programs; you'll be
compared with them in every result: success or error of each transaction, the exact error, compute units, account data.

## The rules of the blind test
- Work only inside `BLIND` (WSL, distro Ubuntu). You may read the crates that the build uses already
  (`~/.cargo/registry/src/*/`, versions as in the lock file) and the Rust standard library.
- No network: no web search, no web fetch, no curl, no git fetch, no cargo without `--offline`. Don't open other folders below `OUR-FOLDERS` or `OUR-REPOSITORY`,
  no notes, no transcripts, no memory files. Don't ask other sessions or agents, and start no agents. Don't list running programs with their command lines (`ps`): others work here too.
- If you already know how somebody else built this upgrade, say so in your report, and still derive every decision from the text and the code in front of you.
- Your commands are read afterwards to check these rules.

## What is there
- `engine/` : lean-svm-jit, a Solana VM with a compiler of its own and a runtime for single transactions, as a git repository with one commit. `crates/lean-svm-jit/src` is the Rust
  code that runs; `LeanSvmJit/` has the Lean models and proofs about parts of it. The engine models mainnet; its loader follows `solana-bpf-loader-program` 4.3.2, which is in the registry.
- Its tests compare with `litesvm` 0.18.2, which runs Agave's code (without this upgrade).
- Build and test: `cd engine/crates/lean-svm-jit && CARGO_TARGET_DIR=BLIND/target cargo test --offline --release -j 10 --test loader_diff`. This one is built
  already. The other tests are in `tests/`; the ones that need files in `/tmp` skip themselves.

## What to deliver
1. The upgrade in `engine/crates/lean-svm-jit/src`, behind a public field `simd_0706: bool` of `SvmEngine` that is `false` in `new()`. While it's `false` nothing may change. When it's `true`, the
   text has to be fulfilled on every way that the engine runs or deploys a program: every JIT mode, calls from other programs, the plain interpreter if there is one, and `LiteSVM`.
   Users set it with `svm.engine.simd_0706 = true` before they add accounts or programs.
2. Tests of your own that show both: with the field the text is fulfilled, without it nothing changed. Include whole transactions, not only units of the parts.
3. The existing tests of the crate still pass as before your change. If one failed before, say which.
4. `BLIND/REPORT.md`, in plain words: what you changed and why (file and line), each place where the text leaves something open, what you chose there and which sentence or which
   existing behaviour made you choose it, and what you did not test. If a Lean file describes something that your change makes different, say so; you don't have to change or build the Lean part.
5. A commit in the repository `engine` (author `builder <builder@localhost>`). No push, no other repository. Change nothing in the engine that the upgrade doesn't need: if you notice something else,
   leave it alone and don't go looking for more.

## The PC
- It's shared. Keep 12 GB of memory free, use at most 10 build jobs, never use drive D:, and stop only programs that you started yourself.
- Start tests that may crash with `prlimit --core=1:1`.
- Keep commands short: split test suites into independent parts and run them side by side in one call, aim for a minute or less for each script. Skip no check because of that.
- From Git Bash: `MSYS_NO_PATHCONV=1 wsl.exe -d Ubuntu --exec bash -lc '...'`. Scripts that you write outside of WSL belong into your scratchpad folder.
