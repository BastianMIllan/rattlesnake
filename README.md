<p align="center">
  <img src=".github/logo.svg" width="220" alt="A rattlesnake's tail, drawn in pixels">
</p>

<h1 align="center">rattlesnake</h1>

<p align="center">A Solana sBPF virtual machine whose interpreter is proved correct.</p>

rattlesnake is written in [Rattle](https://github.com/anthropics/rattle), and its entry point
carries a theorem: for every program, input and compute budget, the interpreter stops exactly
where a formal specification of sBPF says it should, in the same state. Every build checks the
proof again. The specification is then tested against Agave, Solana's validator client, on
millions of runs with no difference. On every program we benchmark, the proved interpreter is
also faster than Agave's own interpreter.

**New, and experimental:** [Fang](#fang), a compiler for sBPF programs and faster code around them.
In a replay of 128 mainnet blocks on one core, with all programs compiled before the clock and the
same small memory allocator for both, it was 4.4 times as fast as Agave, its compiler alone 1.7
times. With Agave's own allocator and signature checks in both, and without our account table, it
was 2.2 times. When Fang runs a program itself, every instruction is done by machine code that a
[proved](fang) checker has accepted, or by a proved interpreter. This holds if the Rust code around
keeps twelve promises. They are tested, not proved, and so is the rest of Fang. The engine of that
race ran without the checker, and the one of the [hour](#one-hour-on-several-cores), on several
cores, ran with it. The engine with all proved parts is newer than both, in
[`fang/library`](fang/library). [The results page](https://rattlesnake.codes/race).

## The theorem

From [`vm/src/lib.rt`](vm/src/lib.rt):

```rust
pub fn run(
    v3: bool, prog: &[u8], text: u64, funcs: &[Func], sys: &[u64],
    budget: u64, entry: u64, regs: [u64; 11], mem: Vec<Region>,
) -> Outcome
    ensures { result ≡ sbpf.run v3 prog.now text funcs.now sys.now budget entry regs mem }
```

`sbpf.run` is the specification, [`vm/specs/Spec.antt`](vm/specs/Spec.antt): about 900 lines of
AnTT, Rattle's logic, written from Anza's `solana-sbpf` and Agave's syscalls. The contract says
that the machine code returns the same `Outcome` as the specification: whether the program exits
or faults and why, and its registers, every byte of memory, the call frames, the compute units
used and the log.

The crate is `#![total]`, so the proof also shows that `run` always returns, never panics and
has no undefined behavior. `run_table` carries the same theorem for a function table that is
searched by halves, and `verify`, the load-time verifier, is proved against the specification's
verifier in the same way.

## What it covers

- sBPF versions 0 and 3: 64- and 32-bit arithmetic, byte swaps, `lddw`, jumps, loads and stores
  on memory regions with Agave's access checks, calls and returns with their frames, `callx`,
  and exact compute metering. Version 3 adds 32-bit jumps, relative calls, static syscalls and
  `callx` on `dst`.
- The verifier, for both versions.
- Eleven syscalls, with Agave's costs and checks: `abort`, `sol_panic_`, `sol_log_`,
  `sol_log_64_`, `sol_log_compute_units_`, `sol_log_pubkey`, `sol_memcpy_`, `sol_memmove_`,
  `sol_memset_`, `sol_memcmp_` and `sol_sha256`. A run that reaches any other syscall stops with
  `NotModeled`, and the tests compare it only up to this call.

## Tested against Agave

A proof shows that the code matches the specification. It cannot show that the specification
matches Solana. So the bug hunt runs every case on Agave 4.5.1's interpreter, on Agave's JIT (which
validators run) and on rattlesnake. It compares the result or the kind of error, the compute units,
the call depth, a hash of all memory and every log line. Agave has the features that were active on
mainnet on 21 December 2026, the day of the blocks in the [race](research/block-race).

The latest full check, with fresh seeds:

| Check | Cases | Differences |
|---|---:|---:|
| Bug hunt, generated programs, sBPF v0 | 8,000,000 | 0 |
| Bug hunt, generated programs, sBPF v3 | 8,000,000 | 0 |
| Bug hunt, ten real programs on generated instructions | 1,000,000 | 0 |
| 6,000 whole generated programs with loops, deep calls and long copies, sBPF v0 and v3 | 1,080,000 | 0 |
| Every kind of access at the ends of every memory region, sBPF v0 and v3 | 361,664 | 0 |
| Smaller scripts, generated programs, without the JIT | 179,072 | 0 |
| ELF loader on damaged copies of real programs and test ELFs | 114,522 | 0 |
| lean-svm's nine example programs, compiled from Lean 4 to sBPF v3 | 18,000 | 0 |

In about 45 % of the generated cases of the bug hunt the verifier refuses the program, and the
comparison ends there. In 210,983 cases of the hunt the program calls a syscall that the
specification does not have. They are compared up to this call. In 44,104 cases Agave's JIT panics,
because the generated table of functions names a place behind the end of the program. No loader makes
such a table. There only the two interpreters are compared. The smaller scripts check 60,000 of their
cases against `solana-sbpf` 0.32's interpreter, and all others against Agave 4.5.1. Not in the table
are 51 damaged ELF files that have become sBPF version 1 or 2: Agave loads them, and our loader
refuses them. [`difftest/`](difftest) has every script.

**One rule of mainnet is missing in the specification.** When a program stores right behind the end
of an account's data, Agave can make the account longer. The specification stops there with an
error. These tests do not show it, because the accounts of their cases cannot grow. Fang's theorem
allows both, the error and the longer account ([more](fang/README.md#what-has-to-be-believed)).

## Speed

Millions of compute units per second, best of 7, on an AMD Ryzen 9 7950X3D under WSL2. "vs
interpreter" is rattlesnake's time over Agave's interpreter's, so below 1 is faster. Agave is
version 4.3.2 in this table.

| Program | rattlesnake | Agave interpreter | Agave JIT | vs interpreter |
|---|---:|---:|---:|---:|
| SPL p-token | 138.7 | 105.8 | 198.0 | 0.76x |
| SPL Token-2022 | 118.6 | 115.2 | 238.3 | 0.97x |
| Stake | 118.2 | 115.6 | 259.7 | 0.98x |
| SPL Memo 3 | 286.3 | 223.5 | 675.7 | 0.78x |
| SPL Associated Token Account | 157.3 | 126.5 | 388.3 | 0.80x |
| Config | 182.4 | 142.6 | 298.3 | 0.78x |
| lean-svm Counter (v3) | 126.1 | 115.0 | 222.3 | 0.91x |
| lean-svm Vault (v3) | 217.3 | 157.1 | 269.4 | 0.72x |
| lean-svm Amm (v3) | 141.5 | 110.3 | 252.9 | 0.78x |
| lean-svm Lending (v3) | 148.3 | 110.0 | 246.2 | 0.74x |
| lean-svm DutchAuction (v3) | 146.3 | 111.2 | 244.0 | 0.76x |
| lean-svm BondingCurve (v3) | 145.5 | 108.8 | 247.2 | 0.75x |

Every speedup is in the proved code, and each one kept the theorem.
[`bench/README.md`](bench/README.md) has the method, the loops and what changed in each round.
The JIT compiles programs to native code, which no interpreter is meant to match.

## Fang

Fang is a separate engine and the next step of this project: a compiler from sBPF to x86-64 machine
code, and new code for the work around the programs, which is calls between them, loading accounts,
system calls and signature checks. Most of it is written in Rust, as changes to Agave 4.5.1 and
solana-sbpf 0.27.0. Three pieces are written in Rattle: a checker that reads the machine code, an
interpreter for what this code leaves over, and the functions that prepare a run and read its result.
They share some functions with the interpreter of this page, for example the one that decodes an
instruction. **Fang is a prototype. How it runs a program has a proof of its own, with conditions. The
compiler, the scheduler and most of the code are tested, not proved.**

The proof is in [`fang/`](fang). We did not prove the compiler. Instead, a checker reads the machine
code of a program next to the program, before the code is used, and accepts it or refuses it. The
checker is proved: whatever it accepts does what the specification of this repository says. What the
machine code does not do itself goes to a proved interpreter. The program ends with the same result,
the same memory and the same compute units, or it fails with the same error. One case is left to
Rust: a store right behind the end of an account's data, which Agave allows and the specification
refuses. The first published version of the checker accepted the machine code of all 622 mainnet
programs for which Fang writes code in the 16 blocks that Fang was tuned on, the 128 blocks of the
race and the 64 blocks before them. The theorem supposes that the Rust code around keeps twelve
promises, and [the page](fang/README.md#what-has-to-be-believed) lists them, with all the rest that
has to be believed. Signature checks, the loading of accounts and system calls have no proof. With
the checker in front, a newer version of the engine
([`fang/engine`](fang/engine)) was as fast on the raced blocks as without it: 4.27 times as fast as
Agave with the checker (95 % interval 4.11 to 4.45), 4.25 times with the checker turned off (4.09 to
4.40, [table](research/block-race/results/after-the-race/with-checker.txt)). Programs are compiled and
checked before the clock starts, and much of the speed comes from the code that has no proof.

On 22 December 2026 we replayed 128 consecutive mainnet blocks, 28,868 transactions, with Fang,
with Agave and with three other engines, on one core of an AMD Ryzen 9 7950X3D under WSL2. All
engines in the chart ran inside the same replay program, built from Agave 4.5.1. The rules, the
code and the settings were fixed before we replayed these blocks for the first time.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/block-race-dark.svg">
  <img src=".github/block-race-light.svg" width="860" alt="Seconds for the transactions of 128 mainnet blocks on one core. Agave 4.5.1: 6.66. solana-sbpf 0.32.0: 5.59. lean-svm-jit (lazy mode, our adapter): 5.37. trjitt: 4.77. Fang, compiler only: 3.91. Fang: 1.51. All programs were compiled before the clock, with the same small memory allocator for all. With Agave's allocator and signature checks in both and without our account table Fang was 2.2 times as fast as Agave. Fang raced without a proof.">
</picture>

Fang was 4.38 times as fast as Agave (median of 10 rounds, 95 % interval 3.90 to 4.54), its
compiler alone 1.69 times. Every result we compared matched the chain: status, fee, compute units,
logs, balances and the bank hash of every block. What the numbers mean:

- The clock covers signature checks, loading, execution and commit. The accounts were in memory
  and all programs were compiled before (lean-svm-jit compiled some code again inside the clock).
  It is not a whole validator.
- With Agave's own memory allocator in both, Fang was 3.7 times as fast. With Agave's own
  signature checks in both, it was 2.8 times. Without our account table, which Agave's validator
  does not use without a patch, it was 3.5 times. With all three at once, it was 2.2 times (95 %
  interval 1.5 to 2.4).
- Fang used two small files with facts about programs, learned from 16 older blocks. Without them
  it was 4.1 times as fast.
- Much of the gain comes from the work around the compiler. Agave could adopt most of that, but
  not the account table as it is.
- [Emberdancer](https://github.com/emberian/emberdancer), a replay engine in C built on Firedancer,
  replayed the same blocks in its own harness, in a separate series. It was 3.2 times as fast as
  Agave, and Fang was 1.3 times as fast as Emberdancer. Its fastest mode needs functions that the
  trjitt version in this race did not have, so it is not measured here. On 23 December Emberdancer's
  author repeated this race on another PC, with two newer versions of it and the Fang that had raced
  ([their page](https://github.com/emberian/trjitt/blob/main/docs/running-block-race.md)).
  With Emberdancer `1513406` Fang was 1.10 times as fast as Emberdancer (1.10 to 1.14) and 4.6 times
  as fast as Agave. With `96eff5e`, whose native code is laid out by what ran in the blocks before,
  the two are level: after it had replayed the same blocks once, as in our race, Emberdancer was
  1.02 times as fast as Fang (1.00 to 1.04); on its first replay Fang was 1.04 times as fast.

[`research/block-race`](research/block-race) has the rules, the code, every raw result, what the
race does not show, and the steps to repeat it.

### One hour on several cores

We also replayed 16,384 consecutive slots, 59 minutes and 15 seconds of mainnet with 7,770,941
transactions, with Agave 4.5.1, Fang and Emberdancer, on 16 of the PC's 32 hardware threads. This is
a newer Fang, for several cores. This time nothing was compiled before the clock, and the whole way
of a block was on it: reading it from the disk, checking, running, hashing, making it final.

**In three rounds by day, with the best setting for Agave that we have found, Fang needed 88.2
seconds for the whole hour and Agave 4.5.1 needed 609.7.** So Fang was 6.93 times as fast as Agave:
the median of 3 rounds, the smallest 6.74, the largest 6.95. **In the race, with the rules and
settings that were frozen before anybody replayed this hour, Fang needed 84.8 seconds for the same
hour, Emberdancer needed 188.2 and Agave 4.5.1 needed 697.6.** So Fang was 8.23 times as fast as
Agave as we had set it then: the median of 3 rounds, the smallest 8.20, the largest 8.24. In a
second hour, with lighter blocks, which was opened after the race, Fang was 5.19 times as fast as
Agave with the best setting, and 5.71 times as fast as Agave as we had set it before the race, one
run each. Every run over the raced hour was right: 16,367 bank hashes and 7,770,941 receipts in
each. For Emberdancer a receipt means error, fee and units.

**The newest engine calls all proved functions of Fang. After the race it replayed the same hour in
80.8 seconds**, its housekeeping behind the replay included. By the same clock, in turns in the same
three rounds, the engine that raced needed 87.3 seconds, and Agave 4.5.1 with the best setting that we
have found 594.8. So the newest engine was 7.36 times as fast as Agave: the median of 3 rounds, the
smallest 7.24, the largest 7.41. Proved functions prepare each run, and Fang's machine code runs only
when a proved checker has accepted it. All of this holds under twelve promises of Rust code, which are
tested, not proved. The compiler, the scheduler, the system calls and the newest part, which changes
the vote accounts of a block on several threads, have no proof.
[`fang/library`](fang/library/README.md#times) has the code, every run, and what this does not show.

The 188.2 seconds of Emberdancer are its best series with nothing compiled before. Later runs of the
same version took 189.1 to 203.5 seconds, and four more 203.8 to 213.5: beside three of them another
program of ours searched through files; in the fourth the free memory of Linux was in small pieces, as
by day. How much of the difference comes from that we do not know. In three more rounds, in turns in
the evening of 23 December, Fang was 2.18 times as fast as this Emberdancer (2.14 to 2.26) and 2.15
times as fast as a newer version, commit `96eff5e` of that day (2.13 to 2.19), which needed 188.9
seconds.

The machine code that Fang's compiler made was read by the proved checker before it ran. In the
raced hour 830 to 836 of 1,527 to 1,544 programs got it, depending on the round, and it ran 98.8 %
of all instructions that on-chain programs executed; the code of Agave's compiler ran 0.9 %, the
interpreter 0.3 %. The rest of Fang, also what spreads the transactions over the cores, is tested,
not proved.

This is the replay of recorded blocks, not a validator. They lay ready on the disk, and Fang starts
on the next blocks before their turn; the others only take them apart. In a control over this hour
every block was read only when the previous one was finished: there Fang was 5.57 times as fast as
Agave with the best setting that we have found. Not in it: network, shreds, votes, snapshots, RPC,
the accounts that the hour does not touch, the end of an epoch.
[`research/one-hour`](research/one-hour) has the rules, the code, the tools that build the hour from
public archives, and every run of the race.

### Inside Agave's validator

On 23 and 24 December 2026 we put Fang's crates into the validator of Agave 4.5.1 and ran it for 3
hours and 15 minutes in a private cluster on one PC, beside three unchanged validators with the
same stake. Fang's node and at least one unchanged node finished 63,790 slots, and every bank hash
was the same. Fang's node voted, and 16,210 blocks that it made were replayed by the others and
became final. The unchanged `agave-ledger-tool` replayed the 63,791 blocks in its ledger and came
to the same hashes.

This is a test of correctness, not of speed. In Agave's own replay stage the parts of Fang that
stay on in a validator were 1.36 times as fast as Agave's crates, over 64 blocks: most of the
difference in the hour above comes from the replay program around them, which a validator does not
have. The cluster reached nobody outside. Nothing here makes Fang fit for a public network.
[`research/validator`](research/validator) has the patch, the scripts, the results, and what this
test does not show.

## What is trusted

- **The specification.** It is checked against Agave by the tests above, not by proof.
- **Rattle.** Its proofs are about the compiler's intermediate representation, and its backend
  theorem carries them to the executable; its front end and proof checker are trusted. A
  program can still run out of stack or heap. Rattle's
  [threat model](https://github.com/anthropics/rattle/blob/main/rattle/docs/THREAT_MODEL.md)
  lists the rest.
- **The runner around the VM.** [`runner/`](runner) reads test cases and ELF files and prints
  the answers. It is written in Rattle's Rust dialect, so it is proved memory safe, but its ELF
  loader is not proved to match Agave's; the differential tests compare the two loaders instead.
- **For the proof in [`fang/`](fang):** also Rattle's model of the x86-64 processor, and what
  [this list](fang/README.md#what-has-to-be-believed) names, first of all twelve promises of Rust code.
  [`fang/memory`](fang/memory/README.md#what-is-not-proved) says what this model supposes.

## Layout

| Folder | What it holds |
|---|---|
| [`vm/`](vm) | The interpreter (`src/lib.rt`), the specification (`specs/`) and the proofs (`proofs/`) |
| [`runner/`](runner) | The command-line runner: ELF loader, test-case reader, timing |
| [`agave/`](agave) | `agave-run`, a harness that runs the same cases on Agave 4.5.1's interpreter and JIT |
| [`difftest/`](difftest) | The case generators, the differential tests and the bug hunt |
| [`bench/`](bench) | The benchmarks |
| [`fang/`](fang) | The proof of how Fang runs a program: the checker, the interpreter behind the machine code, the functions before and behind a run, the theorem about all of it, and the engine that uses them |
| [`research/block-race/`](research/block-race) | Fang, the experimental engine, as it raced on 128 blocks on one core, without the checker |
| [`research/one-hour/`](research/one-hour) | One hour of mainnet (59 minutes and 15 seconds), replayed with Agave 4.5.1, Fang and Emberdancer on several cores: the tools for the data, the replay program, the patch of the engine, every run of the race |
| [`research/validator/`](research/validator) | Fang's crates inside the validator of Agave 4.5.1, in a private cluster on one PC: the patch, the scripts, the load, the results |
| [`research/quantum-signatures/`](research/quantum-signatures) | ML-DSA-44 signature verification, proved in Rattle against FIPS 204 as the library rattle-mldsa writes it down, and compared with five libraries: the patch on that library, the cases, the scripts, the results |
| [`research/quantum-finality/`](research/quantum-finality) | The post-quantum finality rule of SIMD-0772, a draft, as a program with proofs in Rattle: what it prints is the rule's answer, for every input, and two complete runs from the same first record never print conflicting blocks if the four assumptions of the SIMD's argument hold. The statements, the proofs, the tests, the results |
| [`research/durable-nonces/`](research/durable-nonces) | Who still needs durable nonces, which SIMD-0723 will remove: 17,834,227 transactions of recorded mainnet, the 1,648,136 that landed only because of a nonce, how old it was, two programs that count, the results |
| [`research/old-formats/`](research/old-formats) | What breaks when Solana ends its two old transaction formats, as SIMD-0646 proposes: 8,275,365 transactions of recorded mainnet written again in the new format and run again, the 5,042,359 that stop working if only their own settings are carried over, the 32,915 that fail without their compute budget instructions, and why |
| [`research/popcorn/`](research/popcorn) | A Solana program on [popcorn](https://github.com/sujayakar/popcorn), a microkernel that is proved in Rattle: the 202 bytes to paste, how they are made from Fang's machine code, and what is not proved about them |
| [`research/solana-in-solana/`](research/solana-in-solana) | Our VM as a Solana program: it runs other Solana programs on the chain, among them Solana's token program and itself. How the file is made from the proved source, three transactions on a node of Agave 4.5.1, 345,261 runs compared with Agave, and what is not proved |
| [`research/doom/`](research/doom) | DOOM as a Solana program: the real game, compiled with Solana's own compiler, running in our VM. [Play it](https://rattlesnake.codes/doom). With the sources, the program, and the comparison with Solana's engine over 10,000 pictures. This folder has its own license, the GPL-2.0 |
| [`research/den/`](research/den) | [The Den](https://rattlesnake.codes/den), our launchpad on Solana: the whole program, the file that is on the chain, and a proof about that file, all 85,632 bytes of it: the five ways in which SOL can leave a coin, and that there's no sixth. With a script that checks everything again |
| [`research/swap/`](research/swap) | An experiment: how light can a swap on Solana get? A sale takes 177 compute units of our own code, where PumpSwap's own code takes about 47,000. With 30 real PumpSwap trades that anybody can run again, and a proof about the finished file, down to its bytes: a trade pays what the formula gives or it doesn't go through, and whoever has put money in can always take it out. It isn't live. With a script that checks everything again |
| [`research/nasdaq-day/`](research/nasdaq-day) | As many swaps as Nasdaq's stocks had trades on 28 December 2026: 44,018,916 signed swaps in 2,516 blocks, run by Fang on one gaming PC in 40.1 seconds, with every signature checked. With the program that makes the blocks, the patch of the engine, the state hash of every block compared with Agave, all runs, and what is real and what is made up. It's an experiment, not a validator |
| [`research/pocket-signer/`](research/pocket-signer) | A Solana signer for the Game Boy Color: it reads a transaction, shows everything that's in it, and signs it with a test key when you hold A. With a proof in Lean that its reading program gives exactly what the specification says, and a comparison with Solana's own parser on 310,073 messages |
| [`research/blind-upgrade/`](research/blind-upgrade) | A Solana upgrade, SIMD-0706, that AIs built from the text of the proposal alone: one into Fang, one into a copy of Toly's Lean engine lean-svm-jit, and one as a rule in Lean with a proven check. In Fang all 6,399,265 transactions of recorded mainnet end as with Anza's version, and the test blocks show a rule that the text leaves out. With the tasks, the AIs' reports, the patches and the tests |
| [`research/twelve-upgrades/`](research/twelve-upgrades) | Twelve Solana upgrades for which Anza has public code, built by four AIs from the texts, joined in one engine and compared with that code, which may have been in the AIs' training data. Ten match in every test of something that can happen on mainnet. One lacks a log line, and one differs in four special cases that the text doesn't name, three of which change the state |
| [`research/simd-0676/`](research/simd-0676) | SIMD-0676, "On-Chain Epoch Stakes", which isn't active on any network, built three times from its text alone, by two Claudes and a DeepSeek. All 535 blocks of 53 test networks for the ordinary cases are the same in all three, from the first versions on. The author of the proposal has a public prototype that we've read and haven't run; as we read it, it would come to other state hashes in 44 of the 53, because the text leaves a question open there. With 130 networks for unusual situations, a judge with a proof in Lean, every mistake that was found, and four questions about the text |

## Building

You need x86-64 Linux with AVX2, [Bazelisk](https://bazel.build/install/bazelisk) installed as
`bazel`, Rust 1.99.1 or later, and Python 3.

1. Clone Rattle next to this repository, check out the commit we build with, and build its
   compiler as [its README](https://github.com/anthropics/rattle/blob/main/rattle/README.md)
   says:

   ```sh
   git clone https://github.com/anthropics/rattle
   git -C rattle checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56
   ```

2. In this repository, check every proof and build the runner:

   ```sh
   bazel build //vm:vm //vm:vm.tests //runner:runner
   ```

   The build fails if any proof does not check. The proofs in [`fang/`](fang) are targets of their
   own: `bazel build //fang/...`.

3. Build Agave's harness and the case generator. `cargo fetch` also brings the prebuilt Solana
   programs and the test ELFs that the scripts read:

   ```sh
   (cd agave && cargo fetch && cargo build --release)
   (cd difftest && cargo fetch && cargo build --release)
   (cd agave/4.3 && cargo fetch && cargo build --release)    # Agave 4.3.2, only for bench/
   ```

4. Compare with Agave, and time it:

   ```sh
   difftest/run-v3.sh 3000 1        # 3,000 generated sBPF v3 programs
   difftest/hunt.sh 1 10000 8       # a short bug hunt on 8 cores
   difftest/demo.sh                 # token transfers on all three VMs, side by side
   bench/bench.sh 3000 7            # the speed table above
   ```

## Status

rattlesnake is a research project. It builds on Rattle, which is itself a research preview. The
proofs cover the interpreter and the verifier in `vm/`. Fang is a prototype. How it runs a program
has a proof, with the conditions that [`fang/`](fang) names, and most of its code has none. The
project is not affiliated with Anthropic, Anza or the Solana Foundation, it has not been audited,
and it is not meant to run in production.

## License

Apache License 2.0: see [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
