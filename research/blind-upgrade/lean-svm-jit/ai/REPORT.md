# SIMD-0706 in `lean-svm-jit`

`svm.engine.simd_0706 = true` switches the upgrade on. It is `false` in `new()`, and then nothing changes.

With it, two things are different:

1. The loader refuses an sBPF v3 program that contains a call of `sol_alloc_free_` or of an unknown syscall. The
   transaction fails with `InvalidAccountData`, like for any other invalid program.
2. Every call of `sol_alloc_free_` costs 100 compute units more, in every program that is already there.

## What I changed

All paths are below `engine/crates/lean-svm-jit`.

| Where | What | Why |
|---|---|---|
| `src/runtime.rs:358-361`, `:394` | The public field `simd_0706`, `false` in `new()` | Asked for |
| `src/runtime.rs:942`, `:1038` | A program runs with `syscall_trampoline_simd_0706` if the field is set, otherwise with `syscall_trampoline` as before | Both JIT modes and calls from other programs go through this one place. The engine has no plain interpreter, and `LiteSVM` uses the same engine |
| `src/syscalls.rs:396-407` | `syscall_trampoline_simd_0706`: takes 100 compute units for `sol_alloc_free_`, then does what `syscall_trampoline` does | "an additional `syscall_base_cost` CUs for each invocation". Existing tests build `SyscallState` field by field, so I added no field to it |
| `src/syscalls.rs:266-275` | `may_be_deployed`: which syscalls a deployed program may call | The rule about `sol_alloc_free_` and unknown syscalls |
| `src/builtins.rs:1478-1498` | `check_program` also looks at every call instruction of a v3 program | This is where every other invalid program is refused. Deploy, upgrade and extend all call it |
| `src/builtins.rs:1599-1603`, `:1789-1793`, `src/runtime.rs:720-740` | If a program is refused after the loader has called the System Program, the 150 compute units of that call are charged | See point 7 below |
| `src/builtins.rs:213-239`, `:1502-1510` | The field is passed on to the loader. The public functions `execute_builtin*` have no field and pass `false` | Needed for the above |
| `tests/simd_0706.rs`, `Cargo.toml:118-120` | 11 tests | Asked for |

## Where the text leaves something open

1. **What is an "unknown" syscall?** The text does not say. I took: one that a validator on mainnet does not have.
   That is what the engine supports, plus `sol_curve_decompress` and `sol_curve_pairing_map`. The engine cannot run
   these two, but their feature is active on mainnet (`litesvm` 0.18.2, `features.rs:705`), so a validator would accept
   such a program. `sol_blake3`, `sol_big_mod_exp`, `sol_remaining_compute_units` and `sol_get_fees_sysvar` count as
   unknown, because Agave does not register them with mainnet's features. `sol_sha512` counts as known, because the
   engine already runs it. The list is fixed: if mainnet gets a new syscall, it has to be added.
2. **Does a call count that is never reached?** Yes. The text says "programs containing a call instruction".
3. **Is freeing charged too, and a failed allocation?** Yes, both. The text says "for each invocation", and lists
   "Charge CU only when `free_addr == 0`" under the alternatives that were not chosen.
4. **How much is `syscall_base_cost`?** 100, from Agave 4.3.2 (`execution_budget.rs:219`). It fits the text's example:
   one account means 6 calls and 600 units. The charge comes before the work, as in Agave's other syscalls.
5. **Extending a program.** The text only names "deployment or upgrade". I refuse there too: the loader checks the
   whole program again when it is extended, and "the same way as any other invalid program" then applies. In Agave
   4.3.2 the same `deploy_program!` with the same rules is used for all three. So a v3 program that is already there and
   calls `sol_alloc_free_` still runs, but cannot be extended.
6. **`add_program`, `add_program_bytes`, `add_raw_program`.** They still accept such programs. They put a program in
   place without the loader, like `litesvm`'s `add_program`, which does not use the rules for deployment either. It is
   also the only way to have a "preexisting program" in the engine, and the text wants those to keep running and pay.
   Whoever reads these functions as a deployment would expect an error here.
7. **What does the refusal cost?** The text says nothing about compute units. A validator charges the loader's 2,370,
   plus 150 if the loader has called the System Program before the check (always when deploying, when extending only if
   rent is missing). The engine left out these 150 for every refused program. With the field on it charges them, also for programs that
   are invalid for another reason, so that all are refused "the same way". With the field off it stays at 2,370, because
   nothing may change there. That is a difference from Agave which existed before.
8. **sBPF v0 to v2.** Not checked at deployment, because the rule names "sBPFv3 (or later)". Their calls of
   `sol_alloc_free_` do cost 100 more, since "any preexisting programs" pay. The engine already lets the loader deploy
   v0 to v2, which mainnet refuses. Its own comment says so, and I left it.
9. **A program that is there with an unknown syscall.** It keeps running and fails only when it reaches the call. The
   text refuses it "upon deployment or upgrade" and says nothing about running.

## Tests

`tests/simd_0706.rs` sends whole transactions to the engine, in both JIT modes, and to `litesvm` 0.18.2 with real
Agave 4.3.2. That Agave does not have this upgrade, so it cannot be asked directly. I compared in two ways:

- A program that has to be refused must end exactly like one of the same length that Agave refuses today: same error,
  same compute units, same fee.
- A call of `sol_alloc_free_` must cost what Agave takes for `sol_log_64_`, which costs exactly `syscall_base_cost`.

They cover:

- deploy, upgrade, upgrade called by another program, and extend with and without payment
- 9 programs that must be refused and 6 that must still work
- all of Agave's syscall names, compared with what Agave really knows
- 0 to 8 calls (allocations, failed ones, frees), directly and called by another program
- budgets around the point where the units run out
- sBPF v0 to v3
- the Memo program with 0 to 3 accounts: +0, +600, +1,000, +1,400
- a program over the moment of activation

With the field off, the same transactions give the same result as `litesvm`: error, compute units and accounts.

To see whether the tests notice mistakes, I put six into a copy: charging only allocations, not refusing
`sol_alloc_free_`, not knowing the two curve syscalls, leaving out the 150 units, field always on, no check at an
upgrade. Each of them makes at least two of the 11 tests fail.

**Existing tests:** 267 passed and 1 was ignored before my change
(`replay_1000_mainnet_blocks_parity_and_cow_benchmark`, it needs recorded blocks). After it the same 267 pass and the
same one is ignored, plus my 11.

Four test files need programs built from the Lean part (`conformance_and_safety`, `diff_fuzz_litesvm`,
`self_compiled_so`, `translation_validator_test`). They are missing in the folder as I got it, and in my first run 7 tests failed
before I changed anything: `diff_fuzz_self_compiled_so_against_litesvm`, the three of `self_compiled_so`,
`runtime_validator_live_lean_cli_bridge`, `negative_mutation_12_...` and `negative_mutation_15_...`. The last two build
the missing programs themselves, several tests at once, and that build failed. I then built the Lean programs once in
a copy below `BLIND/tmp`, without changing anything in them. The two complete runs above were made in such copies, one without my
change and one with it. In `engine` itself the Lean programs are still not built, so there these tests fail again.

## Not tested, and what to know

- No validator with this upgrade was available, so "the same as a validator" rests on the text and on today's Agave.
- `Memo1Uhk...` belongs to the oldest loader. The engine does not write that loader's input, so whole Memo transactions
  with accounts fail here, before my change too (`AccessViolation`). I ran its machine code with the engine's JIT and syscalls on an
  input written by the test. Only the case without accounts is a whole transaction in the engine.
- Agave has two errors for running out of units, `ProgramFailedToComplete` at an instruction and
  `ComputationalBudgetExceeded` at a syscall. The engine has only `OutOfCompute`. I left that, and the tests treat them as equal.
- Not run: sBPF v4 and ARM. The change is the same code there. The build without default features was only checked by the compiler.
- `FixedBatchJitCache`, `TxWorkspace` and similar parts are not used by `SvmEngine` and take the syscall function from
  their caller. Whoever uses them has to pass `syscall_trampoline_simd_0706`.
- The first run of the old tests started several Lean builds at once and used more than the 10 jobs that were allowed, for some
  minutes. I stopped it and kept everything after that to 10 cores.

## Lean

No Lean file mentions `sol_alloc_free_`. `LeanSvmJit/Sbpf.lean:497` accepts every syscall number when it checks a
program. That still describes how a program is loaded, but with the field on it is no longer the whole rule for a deployment.
`LeanSvmJit/SbpfSem.lean:352` (an unknown syscall ends the program) and the model of `consume_cu` in
`LeanSvmJit/CleanRoomPddProofs.lean:302` are still right.

## What I knew before

I know no implementation of SIMD-0706. I remembered that older versions of `solana-sbpf` checked static syscalls in
their verifier, and the unused error `InvalidSyscall` is still in 0.23.0. The decisions above come from the text and the code.
