# SIMD-0706 in Fang, built from the text alone

Commit `88d456cc97561de99771dd2ccc8441b96f0e4034` in `work/fang`. `bin/fang` has the SHA-256
`5745672f66fa9af72c10ed1db88e1e39b3d3f71abd35025ee53616def2256f1e`. Two builds, before and after the last changes to test code, gave the same file.

I don't know how anybody else built this upgrade. Every decision comes from the text and from the code in this folder.

## What the engine does now

With the feature `Ft1oWKGJUqiM7eXqqp5R2NEyqizjvxb5MwqdENpDe1gN`:

1. A program of SBPFv3 or later that contains a call of `sol_alloc_free_` or of a syscall that doesn't exist can't be deployed, upgraded to or extended.
   The log says `Verifier error: Invalid syscall code <number>`, the instruction fails with `InvalidAccountData`, and no account changes.
2. Every call of `sol_alloc_free_` costs `syscall_base_cost`, which is 100 units.

Without the feature nothing is different.

## What I changed, and why

Paths are below `work/fang/rattlesnake/patch/`, unless they say otherwise.

| Place | What | Why |
|---|---|---|
| `agave-feature-set/src/lib.rs` 87, 195, 360, 1621, 2772 | the feature `reject_unknown_syscalls_and_alloc_free` with its id and name | A new copy of the published crate 4.5.1; nothing else in it is changed. This is how all other features of Agave are known. |
| `solana-svm-feature-set/src/lib.rs` 54, 110 | the switch that the programs' runtime sees | also a copy of the published crate |
| `replay/Cargo.toml` 116-117 (below `work/fang`), `replay/Cargo.lock` | the two copies are used | in the lock file only the source lines of these two crates are gone |
| `solana-program-runtime/src/deploy.rs` 32-39, 60-77 | the environment that new programs are checked against can refuse syscalls that it doesn't have | The verifier could do that already (`sbpf-ceil/src/verifier.rs` 429-433), but nothing switched it on. `sol_alloc_free_` has always been missing from this environment, so both cases of the text are one check. |
| `deploy.rs` 147-161 | the macro `deploy_program!` reads the feature itself | The published loader uses this macro for deploying, upgrading and extending, so none of the three can be forgotten. |
| `solana-runtime/src/bank/builtins/core_bpf_migration/mod.rs` 207 | the same switch for programs that the runtime itself replaces | this is the only other caller |
| `solana-syscalls/src/lib.rs` 764-771 | the price, as the first thing that the syscall does | |
| `solana-syscalls/src/lib.rs` 356-359 | the environment for deployments has the switch also when it is made directly | The environment that programs run in stays exactly the same (tested), so nothing has to be loaded or compiled again when the feature begins. |
| `rattlesnake/bank/Cargo.toml` and lock (below `work/fang`) | the two copies there, too | This older harness uses the same crates. It doesn't compile, see below. |

The interpreters, both compilers and the early execution needed no change. They all call the syscall through the same function.

## Where the text leaves something open

1. **What "rejected the same way as any other invalid program" looks like.** I chose the verifier's message in the log and `InvalidAccountData`. That is what the
   loader answers to every other file that the verifier refuses.
2. **Which slot counts in the last slot of an epoch, when the feature begins with the next one.** The feature set of the current slot decides, so such a program
   can still be deployed in that slot. The existing feature against deployments of v0 to v2 is read the same way. But which syscalls exist is asked of the
   next epoch in that slot; that is existing behaviour and I left it. **This is the choice I'm least sure about.** Whoever puts the switch into
   the environment of the next epoch would refuse one slot earlier.
3. **ExtendProgram.** The text says "deployment or upgrade". I refuse there, too: the loader checks the whole program again when it grows and refuses every other
   invalid program. Only old versions are excused there, by a remark in the code; I didn't add a second excuse. So a v3 program that is on the chain
   already and calls `sol_alloc_free_` can't be extended any more. The text says that there is no such program on mainnet.
4. **Programs that the runtime replaces itself when a feature begins.** Also refused; the old program then stays. The code excuses only old versions there.
   If this feature and such a replacement begin at the same border, the check holds already.
5. **Programs of v3 that are on the chain already and contain an unknown syscall.** They keep running and fail when they get to the call, as today. The text
   refuses "upon deployment or upgrade" only.
6. **Which calls cost.** All of them: allocations, frees (which do nothing), and allocations that don't fit. The text says "for each invocation", and it
   lists "Charge CU only when `free_addr == 0`" among the alternatives that were not taken. Its own numbers (4n+2 calls, 600 units for one account) come out exactly.
7. **When the price is taken and what happens without enough units.** First of all, and then `ComputationalBudgetExceeded`, as with the other syscalls. The rest of the units is gone.
8. **For which versions the price holds.** For all. "Any preexisting programs" names no version, and the 209 programs of the text are v2 or older.
9. **Programs of v0 to v2 that call it.** They were refused already where such versions can be deployed at all, with another message
   (`Unresolved symbol (sol_alloc_free_)`). I left that as it is, because the first sentence speaks of v3 or later.
10. **Making a program final** (taking its upgrade authority away). Not checked: it is neither a deployment nor an upgrade.
11. **A call instruction with a source register other than 0 or 1.** Not touched. In v3 only 0 means a syscall, and the verifier's check asks for exactly that.
12. **Code that is never reached.** Refused as well. The text says "containing a call instruction".

## Tests

All in `work/fang/simd0706`, all passed.

- **`tests/parts.rs`, 4 tests.** The number in the text is the hash of the name; v3 and v4; of all syscalls that exist, only `sol_alloc_free_` is refused; the
  environment for running programs is the same with and without the feature.
- **`tests/bank.rs`, 13 tests** with whole transactions on a bank, for 11 different programs, with and without the feature: deployment, upgrade, upgrade through
  another program, extension, replacement by the runtime, the same file that runs already, beginning at the border of an epoch (with and without
  SIMD-0688), exact units, too few units, the Memo program of the proposal with 0 to 9 accounts, unknown syscalls in old programs, programs of v0.
  After a refusal the accounts are compared with those before.
- **`engine.sh`, the whole engine.** 96 made-up blocks with 7,721 transactions, each with a prediction of what the feature changes.
  - Without the feature, Fang with all its switches and Fang without them give the same as published Agave: every receipt and every bank hash, byte for byte.
  - With the feature, five runs of Fang (three with all switches and 8 threads, two with one transaction after the other) are the same, byte for byte.
  - All 7,721 receipts are as predicted: 941 refusals, 2,218 calls that cost more by the exact number, 560 that now run out of units.
  - Two runs that have to fail (feature on against results without it, and the other way round) do fail.
- **A unit test for the price** in `solana-syscalls/src/lib.rs` (`test_syscall_sol_alloc_free_cost`), run with the 82 others of that crate, see below.

## The recorded hour

- **The run that was asked for:** `hour-a --slots=192` without the feature, all switches, 8 threads:
  `RIGHT 192 bank hashes and 47120 receipts are those of the chain`.
- **In these 192 slots the feature changes nothing.** The Memo calls there have no accounts, so they never allocate.
- **So I also took 730 slots** (176,680 transactions), once without and once with the feature. Without it, everything is as on the chain. With it, 6 transactions differ:
  - Four calls of the Memo program with one account cost 600 units more, as the text says.
  - **One real transaction fails.** Slot 484199170, transaction 138 allows itself 1,164 units, used 1,058, and would now need 1,658. The text calls the change
    "effectively transparent to most users"; whoever sets such a tight limit does notice it.
  - One later transaction uses 10 units less (slot 484199176, transaction 84). I believe that is a consequence of the failure: from there on the bank hashes are
    different, and this transaction is given the list of recent bank hashes. I haven't proved it.

## Not tested, and what isn't sure

- **There is no second engine with this upgrade to compare with.** With the feature I could only compare Fang with itself, with my predictions and with the numbers in the text.
- **The beginning of the feature at the border of an epoch** is tested on a bank, not through the whole engine; the recorded hour has no border. In the
  engine the feature was always active from the first block on (`--activate`).
- **Programs of v4** only at the verifier: no v4 program can be deployed on this version.
- **Deployments in the engine test** are made up; I didn't look for real ones in the recording.
- **The whole hour** was not run with the final program.
- **Unit tests of the crates.** `solana-syscalls` doesn't list all the crates that its tests need, and one test needs `solana-program`, which isn't here offline. I ran the
  tests in a copy without that one: 83 passed. In `solana-program-runtime` one line of the tests doesn't compile since an earlier change of Fang. With
  that line repaired in the copy, 148 pass and 69 fail, because files are missing that the published crate doesn't contain. On the commit before mine it is exactly the
  same list. The own tests of `solana-runtime` I didn't run.
- **`rattlesnake/bank`** doesn't compile (`src/main.rs` 200). Without my change it has the same error.
- **The commit can't be built from a fresh checkout.** `.gitignore` leaves out every folder called `agave/`, and with it `sbpf-ceil/src/jit/agave/`. That was so before me. In this folder the files are there.
- The software's own identifier `agave_feature_set::ID` is a different one now, as with every new feature. It isn't part of the state.

## About the rules

- **No network, no agents, no question to anybody.** Cargo only ran with `--offline`, or through `build.sh` with `OFFLINE=1`.
- **Something I saw by accident:** after the restart of Linux I looked for running programs with `ps`. One line showed a program
  `../key/bin/agave-with-0706`, a window `hour-b` and another feature id. I opened nothing of it and learned nothing about how it was built. I also saw names of folders in `/dev/shm`.
- **A run that was cut off:** Linux ran out of memory while I was repeating a run over 1,000 slots, and was restarted (not by me). The first try of that run had been stopped, too. No number in this report comes from those runs.
  Afterwards I ran one replay at a time, each with at least 12 GB free.
- **Outside this folder** I wrote only small scripts in the temporary folder of my session on Windows. When Linux hung, I looked at the state of WSL, at free memory and at the Windows event log.
- `work/agave` is untouched. My working files are in `work/`: `runs`, `e2e`, `unit*`, `base*`, `target`.

## To repeat it

```
cd work/fang/simd0706
cargo test --offline --target-dir ../../target/simd0706
BIN=../../../bin OUT=../../e2e TARGET=../../target/simd0706 ./engine.sh WINDOWS/hour-a
```
