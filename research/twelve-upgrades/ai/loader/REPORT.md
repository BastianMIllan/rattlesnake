# Three upgrades of the loader, built from their texts

SIMD-0648, SIMD-0684 and SIMD-0685 are in `fang/`, each behind a feature of its own. The engine behaves differently in one file only, the loader. Everything else that changed is the list of features.

**Two things to know first**

1. **The text of SIMD-0648 names another feature key than the task.** Its header says `UPbPFtaUVoKZuMEJsDxLfvCNuKavoVapghnzepr1e26`, the task says `4HTm1B9tzg93rPyNdTBuaYXGE23zKuLQgaKKXbjYG3rf`. I took the key of the task, and only that one. A chain that turns on the key of the header would not turn on anything here. (The other two texts leave the key empty.)
2. **I do not remember how anybody else built one of these three upgrades**, neither for Agave nor for Firedancer or another client. All decisions below come from the texts and from the code in `fang/` and `vendor/`. The names of the three features in the code are my own.

## What was changed

Lines are those of the commit. All files are below `fang/rattlesnake/patch/`.

| File | Lines | What | Why |
|---|---|---|---|
| `solana-bpf-loader-program/src/lib.rs` | 49-79, 222-227 | `Write`: the check "16 + payload is not more than 1232" counts only while the feature of SIMD-0648 is off | "instead of aborting on instruction data larger than 1232 bytes, deserialize all the data" |
| same file | 199-200 | a comment only | the general reader of instructions also has a limit in its settings, but no other instruction has a field of variable length, so nothing ever reaches it |
| same file | 351-378 | `DeployWithMaxDataLen`: with the feature of SIMD-0684 it reads the balance of the ProgramData account, works out what is missing, and calls `CreateAccountAllowPrefund` with that; the payer is only a part of the call if something is missing | "MUST invoke `CreateAccountAllowPrefund` instead of `CreateAccount`", "the payer is omitted from the CPI" |
| same file | 885-891 | `ExtendProgram`: with the feature of SIMD-0685 it returns `InvalidInstructionData` before it looks at anything | "MUST fail with `InvalidInstructionData`" |
| `agave-feature-set/src/lib.rs` | 83-85, 187-191, 350-352, 1597-1607, 2739-2750 | the three keys, names and switches, in the same way as the features before them | the chain turns them on one by one |
| `solana-svm-feature-set/src/lib.rs` | 50-52, 104-106 | the same three switches for the part that runs programs | the loader reads its features there |

**Why one place is enough for all ways of this engine.** I read the paths past the usual code: the table of accounts (`RSX_FLAT`), the engine's own calls (`RSX_CROSS`), its own compiler, the scheduler with several threads (`replay/src/stream.rs`), and the threads that prepare programs. All of them short-cut how *programs of users* are entered and how accounts are loaded and stored. An instruction for the loader itself goes through the loader's own function on each of them, and that function asks for the features of the bank each time. Nothing there assumes a longest instruction, or that `ExtendProgram` can succeed. The tests below run on all of these ways.

## SIMD-0648: long writes. Where the text leaves something open

1. **Which key.** See above: the one of the task.
2. **Writes by a call from another program.** The text says that writes "up to almost 10KiB via CPI" become possible. In this engine (and in Agave 4.5.1, whose code this is) a program cannot call `Write` at all: the system call for calls lets only `Upgrade`, `SetAuthority`, `SetAuthorityChecked` and `Close` of loader v3 through, everything else ends with "program not supported by inner instructions" (`solana-program-runtime/src/cpi.rs`, 218-241). I left that as it is. "Detailed Design" speaks only of how the loader reads its instructions, and the row "Virtual Machine" in the table of affected components is empty. If somebody opens that call as well, he comes to other results for such a transaction. The loader itself would take these lengths: tested up to 65,519 bytes.
3. **What exactly was limited.** The text says that the loader aborts "if instruction data exceeds 1232 bytes". The code does something else: it limits the 16 bytes in front plus the payload, and ignores whatever stands behind them. An instruction with 100 bytes of payload and 1500 useless bytes behind it was accepted before, and still is, with and without the feature. Nothing starts to fail because of the upgrade.
4. **Useless bytes behind a long write.** Also ignored, as for every other instruction of the loader.
5. **A length that is wrong.** The text asks for care that it "does not over-allocate". The payload is not copied while the instruction is read, it stays where it is, so nothing is allocated for any length. A length that promises more than is there gives `InvalidInstructionData`, without a log, as before.
6. **A new upper limit.** None. The text allows an implementation to use 10,240, but prefers no bound; the outcome differs only for lengths that no transaction can bring today.
7. **Which error comes first.** A long write used to fail while it was read. Now it gets as far as the checks of accounts, and fails there in the same order and with the same words as a short one. Its price stays 2370 compute units; the text says so ("a fixed CU cost").
8. **System and Vote program** keep their limit of 1232 bytes, the text says so.

## SIMD-0684: lamports on the ProgramData account. Where the text leaves something open

1. **When the balance is read.** "The programdata account's balance before the CPI", and before that "the buffer's lamports are drained to the payer". I read it after the draining, directly before the call. It matters in one case only: somebody names the ProgramData account itself as payer. Then the lamports of the buffer arrive there first and count, so this deployment can succeed without anybody's signature for the payer. Whoever reads the balance before the draining comes to another result here.
2. **The least amount.** The text writes `required_lamports = minimum_balance(programdata_len)`. The loader has `1.max(..)` around it, here and for `Upgrade`. I kept that. It differs only on a chain whose rent is zero, where an account without any lamport would vanish.
3. **The buffer in the list of accounts of the call.** The text lists the ProgramData account and the payer. The loader has always put the buffer behind them ("to avoid the overly strict UnbalancedInstruction error"), and that is still needed: the buffer has just lost its lamports, and the sum before and after the call must fit. So the list is `[ProgramData, payer, buffer]` or `[ProgramData, buffer]`. This is visible in the recorded inner instructions.
4. **With an empty ProgramData account, too,** the new instruction is used, always. The outcome is the old one (same lamports, same accounts, same 2520 units), but the recorded inner instruction is another one: number 13 instead of 0, and other places of the accounts.
5. **The payer does not sign, but something is missing.** The call fails with `PrivilegeEscalation` and the usual log line, as before.
6. **The payer is not writable.** `ReadonlyLamportChange` when the lamports of the buffer should arrive, as before, also when no top-up is needed.
7. **The payer cannot pay** (it has data, belongs to another program, or has too little). The system program decides, and its words change with its instruction: `CreateAccountAllowPrefund` first gives the ProgramData account its space and then takes the lamports. Without a top-up none of this matters any more, because the payer only receives.
8. **The ProgramData address is taken by more than lamports** (data, or another owner). The text speaks only of lamports. `CreateAccountAllowPrefund` refuses such an account with error 0, and so does the deployment.
9. **SIMD-0312 is not active.** The text says that it is active everywhere, and "MUST invoke". So there is no way back to the old instruction: on a chain without it, every deployment fails with `InvalidInstructionData`.
10. **Log lines.** The text asks for none, so the loader says nothing new.

## SIMD-0685: no ExtendProgram any more. Where the text leaves something open

1. **When it fails.** Before any check of accounts, number of accounts or amount, so there is one error for every form of the instruction. "MUST fail with `InvalidInstructionData`" has no exception. The loader's 2370 units are used up by then, as for an instruction that cannot be read; with fewer units than that it is still `ComputationalBudgetExceeded`.
2. **Log line.** The text names none, and an instruction that cannot be read has none either. So there is none, only "invoke" and "failed: invalid instruction data".
3. **By a call from another program.** That ends as before, before the loader sees it, with "not supported by inner instructions" and not with `InvalidInstructionData`. "No other Loader V3 instruction changes", and nothing in the text speaks of calls.
4. **SIMD-0433 is not active.** The text depends on it but does not say what happens without it. I took the MUST literally: `ExtendProgram` fails then as well. On such a chain no program could get a longer file any more, so the order of the activation is important. Test: `also_without_simd_0433`.
5. **"Its discriminator MUST NOT be reused."** Number 6 stays known and refused; 7 (`SetAuthorityChecked`) and the unknown numbers do what they did.
6. **Too few bytes behind the 6.** That was `InvalidInstructionData` already, nothing changes.
7. **The hand-off of the authority** that the text describes for authorities of programs needs nothing new. I ran it as a whole transaction (call to `SetAuthority`, `Upgrade` by more than 10 KiB, `SetAuthority` back), it works with every combination of the three features.

## What the tests show

`fang/loader-tests/` is a crate of its own (`cd fang/loader-tests && cargo test --offline`; everything together took 15 minutes with 8 threads, nearly all of it in the file `ways`; JOBS=n sets how many threads that file uses). It makes real banks from a genesis with all older features (without Alpenglow), sends signed transactions through them, and writes down for each transaction the result, logs, compute units, inner instructions, return data, fee and loaded sizes, after each block all accounts, and the hash of each bank. Around each transaction stand two others that have nothing to do with it and must succeed.

**Last full run: 44 tests, 44 passed, 0 failed.** I ran all of them twice: in the usual build for tests (with debug assertions) and in an optimised one without them (`cargo test --release`). Both gave 44 of 44.

| File | Tests | What they check |
|---|---|---|
| `tests/simd_0648.rs` | 8 | every kind of length up to the largest that a transaction can carry (1012 bytes of payload in a legacy transaction, 3864 in a V1 transaction, the same numbers as in the text) and up to 65,519 bytes handed to the bank directly; wrong lengths up to the largest 64-bit number; the memory that is asked for; errors in the accounts; writes past the end of the buffer; writes by a call; a program of 30,608 bytes uploaded in 9 transactions, deployed and run |
| `tests/simd_0684.rs` | 12 | 1764 deployments (balances, payers, signatures, places of the accounts), each compared with a calculation that I wrote from the text and not from the loader: with the feature 500 succeed and 1264 fail, without it 22 succeed. Nobody who had not signed had less afterwards. Also: taken addresses, no rent, no SIMD-0312, lamports that arrive in the same transaction or block, the largest program, a whole life from deployment to closing |
| `tests/simd_0685.rs` | 8 | 24 forms of `ExtendProgram`. Without the feature they end in 11 different ways, 7 of the 24 succeed; with it all 24 end the same: same error, 2370 units, no log line of the loader, nothing changed. Also: the numbers around it, a longer file by `Upgrade` alone, too few units, no SIMD-0433 |
| `tests/activation.rs` | 3 | real feature accounts, turned on at the start of an epoch: 24 times one after the other, in all 6 orders, and all 8 sets of them together, from the first block on or later. Before that moment the old behaviour, from it on the new one |
| `tests/ways.rs` | 13 | the two comparisons below |

**Without the features nothing has changed.** 653 scenarios ran on the engine of the commit before mine (taken from git, `recorded/make.sh`), and their records are kept in `recorded/before.txt`. The engine of now gives the same 653 records, down to the hash of each bank.

**Every way gives the same.** The 653 scenarios with all 8 sets of features are 5224 records for each way. These ten ways gave the same records as the usual one: batches of three, simulated first, the table of accounts, the engine's own calls, its own compiler with all short cuts (alone, simulated first, in batches of three), the scheduler with four threads, and its own compiler and the scheduler once more with programs prepared by a thread beside. The two ways with the scheduler have 5184 records, because 5 scenarios do not fit into a transaction. Each run also reports whether the way was really taken (own calls made, own code entered, programs prepared), and the test fails if not. 9 sequences of activation gave the same on every way, too.

**Each feature changes only its own.** A record with several features is always the one with those of them that concern the scenario. Alone, 0648 changes 75 of the 653 scenarios, 0684 changes 229, 0685 changes 86.

**Do the tests notice a mistake?** `mistakes.sh` puts 12 mistakes into a copy of the loader, one at a time (another limit, a feature that is always on, one lamport too much, the payer always in the call, a check of accounts before the error, an additional log line and so on), and runs the first four files there. All 12 were noticed, each by one to eight tests; without a mistake all 31 pass.

**Agave's own tests**, as far as they can be built here: 304 in `agave-feature-set`, 6 in `solana-runtime/tests/bpf_loader.rs`, 8 in `solana-runtime/tests/program_cache.rs`. All passed; the 14 of `solana-runtime` pass on the untouched engine, too. They ran in a copy, not in the commit: the box lacks some crates that they want (`test-case`, the logger) and the program files that they load, so I rewrote the cases of `test-case` as plain tests, left the logger out, and built small programs of my own in place of the files.

**What failed on the way.** No failure led to a change in the engine. All of these were in my tests:

- The model of the text in `simd_0684.rs` had two errors in the wrong order, and several expectations about sizes, signers and log lines were wrong. I corrected them after reading in the code why the engine answers as it does. For these places the tests confirm my reading; they did not find it on their own.
- The ways with "simulated first" failed once, because I compared "no log" with "empty log".
- The planted mistake "allocates what the length says" was not noticed at first. The test counted only the largest allocation; now it counts all large ones.
- The first version of `tests/ways.rs` was stopped: its memory kept growing (I stopped it with about 15 GB still free), and with several threads in each of up to 9 processes it also went over the limit of 10 jobs for some minutes. Now each process does a small part, threads are counted as jobs, and at least 31 GB stayed free.

**Something I found that does not belong to the task, and did not touch:** the untouched engine and mine both stop with "attempted to shrink AlignedVec" when they load certain programs of the old format (version 0, with read-only data in the middle of the file) in a build *with* debug assertions. The engine's own `truncate` (`sbpf/src/aligned_memory.rs`, line 57, called in `sbpf/src/elf.rs`, line 256) shortens a buffer, and a `debug_assert` 320 lines further down forbids that. In a build without these assertions, such as a release build, the check is not there, and Agave's tests that load such a program pass. The 8 tests of `program_cache.rs` therefore ran without debug assertions.

## What I did not test

- **The finished program.** It cannot be linked here. `cargo check --locked` with the three features of `features.txt` (`overlap`, `later`, `footer`) passes; the tests link the same crates and the same `stream.rs`, but not `main.rs`, `overlap.rs`, `serial.rs` or the reader of blocks.
- **The proved checker.** It is not in the box. So the engine's own compiler ran with `RS_CHECKED=0`, that is, without its check. As far as I can see the change does not touch it: it contains no code of programs.
- **Several blocks at once** (`overlap`), the footers of blocks, the graphics card, and Alpenglow. The scheduler ran with four threads, block by block.
- **Real blocks from a cluster.** There are none here, and a chain with these features active does not exist in the box either.
- **Another implementation.** I had none to compare with. Where the texts are open, my choices stand above; a test cannot show that others chose the same.
- **Version 0 transactions with address tables.** The tests use legacy and V1 transactions. Payloads over 3864 bytes fit into neither of them; these were handed to the bank directly, and the scheduler, which only takes bytes, did not see them (5 scenarios).
- **The other tests of Agave.** Those inside `solana-runtime` (`src/bank/tests.rs` and others) cannot be built here, because `test-case` and `proptest` are not in `vendor/`. `tests/vote_account.rs` I did not run. The copy of the loader comes without its own tests.
- **Speed.** Not measured.
