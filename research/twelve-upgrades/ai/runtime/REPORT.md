# Four Solana upgrades, built from their texts

SIMD-0268 (eight calls inside of each other), SIMD-0582 (the 65th instruction is noticed at once), SIMD-0596 (96 accounts for v1) and SIMD-0683 (r3, r4 and r5 at the start of a program) are in `fang`. Each has a feature of its own with the address from the brief, inactive until the chain turns it on.

**What the tests showed**

- With the four features off, all 2,200 test transactions give what the untouched engine gives: status, compute units, fee, return data, calls, logs, and the hash of every bank (1,140 lines, identical).
- With them on, in all 16 combinations, switched on at the borders of epochs in several orders, and on a node with limits of its own: 36,800 transactions of 275 kinds, none against the texts.
- The same results, line by line, come out of every way to run programs that I could switch on here: 24 tests, 24 pass.
- 15 deliberate mistakes in a copy of the engine were all noticed.
- **Not shown:** the proved checker of the machine code is not in this box. The machine code of this engine ran here without it. My version has not been compared with another validator that has these upgrades either.

Paths below are relative to `fang/rattlesnake/patch/`.

## 1. What I changed, and why

**The features.** `agave-feature-set/src/lib.rs`: fields 79-82, read from the chain 178-187, handed on to the part that runs programs 342-345, addresses 1574-1589, names and descriptions 2704-2719. `solana-svm-feature-set/src/lib.rs` 47-49 and 98-100: the three that the running part has to know. SIMD-0596 is only needed by the bank.

**SIMD-0268**
- `solana-program-runtime/src/execution_budget.rs` 10-12 and 87-96: the new depth 9 (one instruction of the transaction and eight calls), and the function that chooses between 5 and 9.
- `solana-runtime/src/bank/check_transactions.rs` 225 and 243-248: every transaction gets its depth here, for all ways to run it.
- `solana-program-runtime/src/mem_pool.rs` 107-109, `vm.rs` 446-447: the pools for stacks, heaps and frames hold nine instead of five. Otherwise the deeper calls would allocate and free their memory each time.
- `solana-svm/src/conformance/setup.rs` 136-141 and `conformance/txn/harness.rs` 67-73: the same choice for the conformance interface.

**SIMD-0582**
- `solana-transaction-context/src/transaction.rs` 723-726 and 739-745: `push` gets a switch. With it, all instructions of the transaction plus the calls so far, this one included, must not be more than 64. The check stands where the old one stood, so the order of errors stays what it was: it is the order in the text.
- `solana-program-runtime/src/invoke_context.rs` 294-298 and `cross.rs` 525-526: the usual and the short way to call a program hand the switch over.

**SIMD-0596**
- `solana-accounts-db/src/account_locks.rs` 16-18, `solana-runtime/src/bank.rs` 3934-3947: 96 for v1, still 64 for the other two formats. Block building, replay and simulation all ask this one function.

**SIMD-0683**
- `solana-program-runtime/src/vm.rs` 239-253: what the three registers hold. 294, 304-315 and 413-415: the usual way sets them, but not for the deprecated loader. `cross.rs` 632-635: the short way sets them; it only runs programs of the loaders v2 and v3.

**Tests that were there before.** All callers of `push` in tests got the new argument. Three tests in `solana-runtime/src/bank/tests.rs` turn on every feature and expected depth 5; they now expect 9. Two small ones are new: `execution_budget.rs` 438 and `bank/tests.rs` 5162.

**`fang/rattlesnake/bank`** (an older program): its `Cargo.toml` and `Cargo.lock` now use the two patched crates of the feature set, otherwise it could not be built with the changed engine. I could not build it here, its other crates are not in the box.

## 2. What the texts leave open

### SIMD-0268
1. **The address of the feature.** The text prints `6TkHkRmP7JZy1fdM6fg5uXn76wChQBWGokHBJzrLB3mj`, the brief another one. I took the one of the brief.
2. **Four or five, eight or nine?** The text counts "nesting depth of CPI calls", the engine counts the instruction of the transaction as well. The 4 in the text is 5 in the engine, so 8 is 9.
3. **"This feature should only be activated after SIMD-0219."** It does not say what happens otherwise. I check nothing: "should" speaks to those who turn it on, and the brief says any order. With 0268 on and the new memory mapping off it works, and this is tested.
4. **A node with a depth of its own in its configuration.** The text only knows the 4. If the configured value is the old default 5, it becomes 9; any other value stays. Somebody who wrote 5 on purpose cannot be told apart from the default.
5. **Memory and price.** "would double" is a drawback in the text, not a rule. Nothing is charged for it, and the price of a heap stays. The pools are larger from the start, also while the feature is off; this changes no result.
6. **A call that is too deep stays in the list of inner calls.** The text says nothing. It has always been like this, so now it happens with the ninth call instead of the fifth.

### SIMD-0582
1. **The name of the error.** The list says `MaxInstructionTraceExceeded`, the code example `MaxInstructionTraceLengthExceeded`. Only the second one exists.
2. **"UnsupportedProgramId" first.** In `push` this error means that the instruction has no program account at all, and there it comes first. If the account exists but is not a program, the engine notices it only after the push. Then the 65th instruction gets the error of the number. I left it so: the list is about "the instruction push", and a full trace has given this order before. **This is the place where another validator could most easily read it differently.**
3. **Errors before the push** (rights that the caller does not have, units that do not suffice) are not in the list. They stay in front of it: the units for the call and its data are still charged, as the text demands. Tested to the unit with one transaction: with a limit of 1,238 units the error is the missing budget, with 1,239 it is the number.
4. **Does the check also apply to instructions of the transaction itself?** "if we are not dealing with a top level instruction" says yes. It can never fire there, because more than 64 are refused before.
5. **Is the refused call in the lists and logs?** The text only says that it is not executed. It is not in the inner calls, as with the old check, and the log has no "invoke" line of it.
6. **The old check** is not mentioned. It stays beside the new one. With the feature on it cannot be the first to fire.
7. **Together with SIMD-0268**: if the 65th instruction would also be too deep, the number wins. This follows from the order in the list.

### SIMD-0596
1. **Which error for 65 to 96 accounts before the activation?** The text says "rejected". It is the one from before, `TooManyAccountLocks`.
2. **More than 96 "MUST fail sanitization".** With and without the feature this is `SanitizeFailure`. The check of the format had this 96 before I came (`solana-runtime-transaction/src/transaction_limits.rs` 20), so I changed nothing there.
3. **The same address twice** is not mentioned. In v1 it is refused as `AccountLoadedTwice` before anything is counted, with and without the feature.
4. **A limit from the configuration** of a node is not mentioned. It wins for all formats, as before.
5. **"`increase_tx_account_lock_limit` MUST be removed before"**: this engine does not have it any more. Nothing to do.
6. **What counts?** "all addresses in the transaction's account list". Accounts that the engine loads in addition, such as the data of a program, do not count, as before.
7. **v1 itself** has no switch in the code that I looked at. The feature only changes the number, it does not turn the format on.

### SIMD-0683
1. **SIMD-0449 is not active.** The text "depends on" it, but the brief says any order. Then there is no slice. I set r3 and r5, and r4 is 0. No sentence decides this. A 0 was there before, and no program can take it for a valid address. **Another validator may do something else here**, for example set none of the three. It matters only if 0683 is turned on before 0449.
2. **No accounts.** r4 is the address at which the slice would start, r5 is 0. The text says "the address of the start of the accounts slice", and an empty slice has one as well.
3. **"uninitialized".** In this engine these registers are 0 before the upgrade. They stay 0 for the deprecated loader and while the feature is off.
4. **"all loaders"**: everything but the deprecated one, also in calls between programs, and for SBPFv0 and SBPFv3. Loader v4 takes the same way in the code, but I have no test of it.
5. **"little-endian"** makes no sense for a register. It holds the number.
6. **Only at the start of a program**: afterwards they are ordinary registers.
7. **Price**: the text names none, so none is charged.

## 3. The tests

`fang/runtime-tests/` is a crate of its own. `cargo test --offline` in that folder runs everything, in about two and a half minutes. `program/` holds a small program that does what its instruction data says, with its source, for SBPFv0 and SBPFv3. The transactions and what the texts say about them are in `src/scenes.rs`, the ways to run them in `tests/modes.rs`.

**Careless and hostile transactions**, among others: nine calls inside of each other, in several shapes; stacks and heaps left dirty by others; all units used up on the ninth level; going back to a program at work; the 65th instruction that is also too deep, is no program, or asks for rights that it does not have; units that end just before the refused call; 97, 128 and 200 accounts, one address twice; reading and writing behind the slice; 60 accounts with copies.

**The ways to run a program:** the usual one; simulated before; on a small stack of 2 MB; short calls between programs, also with each one compared with the usual call (415,094 comparisons) and with a check that the memory is empty again; accounts of a block in one table (34,533 transactions), also compared with the bank; the compilers of this engine; machine code from helpers in the background, in turns with the interpreter; several threads, also with random delays. Where the engine has a counter for a way, the test fails if the way was not taken. For the compilers in the modes `own`, `own_lean` and `shape` there is none: that they are used I only know from reading the code.

**Unit tests of the changed crates.** Some of their test tools are not in the box, so I ran copies outside of `fang`, with small stand-ins and small repairs of test code. Left out in the copies: the tests in five files of `solana-runtime` that do not compile with or without my changes, those that need `proptest`, and one in `solana-syscalls` that needs the crate `solana-program`. The scripts that make these copies and the one with the deliberate mistakes are in `/work/log/unit/`, the results in `/work/log/`.

| Crate | Mine | Untouched |
|---|---|---|
| solana-transaction-context | 42 pass | 40 pass, 2 fail |
| solana-program-runtime | 212 pass | 210 pass, 1 fails |
| agave-feature-set | 301 pass | 297 pass |
| solana-syscalls | 83 pass | 83 pass |
| solana-svm | 141 pass | 141 pass |
| solana-accounts-db | 765 pass | 765 pass |
| solana-runtime | 793 pass, 16 fail | 792 pass, 16 fail |

- The three failures of the untouched engine in the first two rows are the tests of SIMD-0582 that were already there.
- The 16 in `solana-runtime` are the same tests in both. 15 need a program file that is not in the box. The last one, `test_bank_hash_deterministic_with_stakes_cache`, compares a bank hash with a fixed value. Its comment says that the value has to be renewed with every new feature, and it was already out of date. I did not renew it.
- `solana-runtime` ran one test at a time. With five at once, some snapshot tests failed at random with "Cannot allocate memory", in both versions.

`cargo check --locked` of the whole engine with the features of the brief: no errors.

## 4. What I did not test
- The whole program, because it cannot be linked here, and no real blocks.
- **The proved checker.** I do not know whether its proof says anything about r3, r4 and r5 at the start of a program. I found no such assumption in the compilers. Please run it on the finished build.
- Loader v4 with SIMD-0683. Real programs of the chain.
- The older program in `fang/rattlesnake/bank`, and the conformance interface: changed, but never run with the new depth.
- Speed.
- The switches for the modes are my own choice; I do not know which ones you use on a node. One older compiler (`RS_SHAPE` with more bits than 3, but not all of them) crashed with my test programs, and with 3 it crashed on chains without the new memory mapping. The untouched engine crashes in the same way, so this does not come from the upgrades.

## 5. Found on the way, not changed
`sbpf/src/aligned_memory.rs` 378: a debug assertion fires for ordinary SBPFv0 programs. It only exists in debug builds. My test crate switches the debug assertions of that one crate off.

## 6. What I knew before about the work of others
- **SIMD-0268:** I remember that Agave has a feature `raise_cpi_nesting_limit_to_8` with the address that the text prints, a constant like `MAX_INSTRUCTION_STACK_DEPTH_SIMD_0268 = 9`, a switch when the default budget is made, and pools with the larger size. I used the names of the feature and of the constant. The 9 follows from the 5 in the code (see above), the pools from the code.
- **SIMD-0582, 0596, 0683:** I remember no implementation.
- **Traces in the code that I was given:** unit tests with `push(fail_early)` and the names `simd_582_disabled` and `simd_582_enabled`, which did not compile because `push` had no argument. They showed the shape of the switch. `account_pointers_offset` was there and unused, a hint for r4. `MAX_V1_ACCOUNTS = 96` was there.
