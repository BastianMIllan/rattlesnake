# Four upgrades for Fang, built from their texts alone

SIMD-0529, SIMD-0565, SIMD-0688 and SIMD-0690 are in the engine, each behind its own feature. Without the features nothing changes: the
original engine and this one give the same results, line for line.

The commit is in `/work/fang`, author `builder <builder@localhost>`. Paths below are relative to `/work/fang`; `P/` stands for
`rattlesnake/patch/`.

## What I knew before

I worked from the four texts and the code in the box. Two things I remember from older public Agave code. I give them here because the
brief asks for it:

1. **SIMD-0690.** Agave once had a function `SourceBuffer::new_checked_with_verified_build_hash`. It looked for the last byte that is not
   zero, took the SHA-256 of everything up to it and returned an error `BuildHashMismatch`. My function is called `new_checked_with_hash`, but
   its shape and the name of the error are like that. The text prescribes the same steps (trim the zeros, SHA-256, compare), and the
   engine already held the expected hashes in fields called `verified_build_hash` and `BUILD_HASH`.
2. **SIMD-0529.** Agave once had a `SyscallBigModExp` for an earlier proposal that was never turned on. I remember that its record was read
   with the usual check of the alignment, that a length above 512 gave `SyscallError::InvalidLength`, and that its price was another formula.
   I chose the same error for the length; the reason is in the table of open places. Name of the struct, of the module and of the field in the feature set
   (`enable_big_mod_exp_syscall`) are also as I remember them from there.

I don't remember any implementation of SIMD-0565 or SIMD-0688, and no implementation of the new versions of the other two.

## What I changed

### The features
- `P/agave-feature-set/src/lib.rs`: four fields of the snapshot (75-78), filled from the feature set (170-173), the first two handed on to
  the runtime (326-327), the four ids (1540-1554), their names (2654-2669).
- `P/solana-svm-feature-set/src/lib.rs`: the two switches that the virtual machine needs (45-46).

### SIMD-0529, `sol_big_mod_exp`
- `P/solana-syscalls/src/big_mod_exp.rs` (new): the syscall (32-105) with the nine steps of the text in their order; the price (107-142); the
  arithmetic (144 to the end): schoolbook division for the reduction, Montgomery multiplication for the power. I wrote it myself, so no new
  crate came in and nothing had to be added to the lock file.
- `P/solana-syscalls/src/lib.rs`: module and export (3, 57), registration under its name if the feature is active (334, 513-519). A program
  that is loaded without the feature doesn't find the name, exactly as today.

### SIMD-0565, the curve secp256r1
- `P/solana-syscalls/src/secp256r1.rs` (new): the arithmetic (1-571), the curve ids with their switch (573-586), the four operations as the
  syscalls call them (588-705).
- `P/solana-syscalls/src/lib.rs`: each of the four existing curve syscalls asks first whether the curve is this one and active (1080, 1213,
  1329, 1809). If not, it goes on as before.
- `P/solana-program-runtime/src/execution_budget.rs` (193-208, 263-269) and `P/solana-compute-budget/src/compute_budget.rs` (142-157, 240-246,
  314-320): the prices, next to those of the other curves.

### SIMD-0688, one environment
- `P/solana-runtime/src/bank.rs` 2119-2127: in the last slot of an epoch the bank got a second environment for deployments. It doesn't any more
  once the feature is active. This is the only place where a second environment comes from; the engine's other ways of running
  transactions take it from there and fall back to the one for execution. So one condition is enough for all of them.

### SIMD-0690, the hash of the buffer
- `P/solana-runtime/src/bank/builtins/core_bpf_migration/source_buffer.rs` 50-92: the check.
- `.../core_bpf_migration/mod.rs`: all three procedures use it: native program to Core BPF (231-234, hash from the configuration of the
  migration), upgrade of a Core BPF program (324, 331) and loader v2 to v3 (407, 416), the latter two with a new parameter for the hash.
- `.../core_bpf_migration/error.rs` 48-56: the error.
- `P/solana-runtime/src/bank.rs` 6539: the migration of the associated token program hands over its `BUILD_HASH`, which was already there.
- `.../core_bpf_migration/mod.rs` 500-543: three small functions so that tests in another crate can start the procedures. They only exist with
  `dev-context-only-utils`, so not in the real program.

### The tests
`last-tests/` is a crate of its own: `cargo test --locked` in this folder. It doesn't need anything outside of the repository except for the
crates.

## Where the texts leave something open

What could make a difference to another implementation stands first in each table. "Visible" means: another choice would give another
result of a transaction.

### SIMD-0529

| open | my choice | why |
|---|---|---|
| Which error for a length above 512 | `SyscallError::InvalidLength`, log `InvalidLength`. 50 units are charged. Visible in the log | the text only says "abort". The curve syscalls and the other syscalls with a limit return this error for a list that is too long |
| Which error for a modulus that is 0, 1, even or empty | `SyscallError::InvalidAttribute`. 50 units and the full price are charged. Visible in the log | the text only says "abort". It's the existing error for a value that a syscall doesn't accept |
| `params` at an address that is not a multiple of 8 | aborts with `UnalignedPointer` after 50 units. Visible | the list of reasons to abort doesn't name it. But every syscall of this engine that reads a struct checks it (`translate_type`), and "readable VM memory range" is decided by the same function. As everywhere, programs of the oldest loader are exempt |
| Id of the feature | the one from the brief (`AYZj...`) | the head of the text names another one, `expHkk...` |
| `base` and `modulus` both unreadable | the error of `base` | step 7 names `base` first |
| Empty range with a pointer to nowhere | accepted for `base` and `exponent` | "Zero-length base and exponent inputs are valid", and the existing function accepts an empty range everywhere |
| Value of register r0 | 0 | "returns no value on success"; all syscalls without a value leave 0 |
| Result address not writable and modulus invalid | the error of the modulus | step 8 comes before step 9 |
| Order inside step 9 | arithmetic first, then the address of the result | the text allows both. The result is complete in a buffer of its own before the address is looked at, so overlaps with the inputs or with `params` do no harm |
| Price beyond u64 | everything that is left is consumed | as the text says. With lengths up to 512 it can't happen |
| Extra price per syscall | none | "compute_units = BIG_MOD_EXP_BASE_CU + operation_cost" |

### SIMD-0565

| open | my choice | why |
|---|---|---|
| More than 512 points | `SyscallError::InvalidLength`, nothing charged, feature or not. Visible in the log and the units | the text says "charged before its inputs are read". But this check stands in front of the curve id in the existing syscall, and the text wants to "extend" it. At 368 points and more the price is above what a transaction may have, so such a call fails either way and only the error and the units differ |
| Identity (64 zero bytes) as an input of ADD, SUB, MUL and MSM | accepted, counts as the neutral element. Visible | the text says so only for the validation and for results. "Full validation (field check, curve equation check)" alone would reject it, because (0, 0) is not on the curve. But it calls the 64 zero bytes the canonical encoding of the point, its own validation accepts them, and without it a result could not be used as the next input |
| MSM of no points | returns 0 and writes the identity; 9,000 units; the two pointers may be anything. Visible | the text names the price for "zero or one point", so zero is allowed. An empty sum is the identity |
| A scalar of `n` or more that belongs to the identity | returns 1 | "Every scalar ... must be validated" |
| Unknown operation (group_op) with this curve | `SyscallError::InvalidAttribute`, nothing charged | the text doesn't say; that's what the other curves do |
| The ids 7 and 0x87 without the feature, and in the pairing syscall | `InvalidAttribute`, as today | nothing may change; the text doesn't name the pairing |
| Which operand of MUL is the scalar | the left one | the text doesn't say; that's so in the other curves |
| Result address if the operation returns 1 | not looked at | for the MSM the text says "without writing"; the other curves only look at it on success |
| Result address not writable | abort, after the charge | as in the other curves |
| An unreadable second input, when the first is invalid | abort, not 1 | both are translated before either is checked, as in the other curves |
| `result` of `sol_curve_validate_point` | ignored | existing behaviour of the syscall |
| Overlap of inputs and result | allowed | the existing syscalls do so, and the result is complete before it is written |
| Alignment | none needed | points and scalars are arrays of bytes, as in the other curves |
| Infinity in `sol_curve_decompress` | prefix 0 returns 1, whatever follows | "explicitly unsupported", and the prefix isn't 2 or 3 |
| "should leverage sub-linear algorithms (e.g. Pippenger)" | Straus: the doublings are shared by all points | only the result counts for the chain. A further point takes about a third of what a separate multiplication would |

### SIMD-0688

| open | my choice | why |
|---|---|---|
| From which slot on | from the first slot of the epoch in which the feature becomes active. In the last slot of the epoch before, when it is only pending, the old rule holds | "After the activation of the associated feature key" |
| What becomes of a program that was deployed in the last slot and that the next epoch doesn't accept | nothing special: it is loaded with the environment of the new epoch like every other program. If that refuses it, its transactions fail. If only a syscall is gone, a program of the old format is loaded and ends at the call | the text names the first consequence, the second is existing behaviour when an old program is loaded |
| Programs that call a syscall that is not there yet | as today: a program of the old format is rejected at the deployment, one of the newest format is accepted with and without the feature, and the call aborts | existing behaviour of the loader. The text speaks of the environment, not of what the verifier looks at |
| The switch `disable_sbpf_v0_v1_v2_deployment` | unchanged, it always followed the current slot | it's no part of the environment |
| The migrations of built-in programs | unchanged, they already use the environment of their own slot | the text names three instructions of the loader |
| The recompilation of programs in the cache before the end of an epoch | stays | it only prepares the cache and has no influence on results |

### SIMD-0690

| open | my choice | why |
|---|---|---|
| "When the feature activates": which one | the check holds as soon as 0690 is active, for every migration that starts from then on. The migration itself is started by its own feature, as before | "adds a hash validation step to the migration and upgrade procedures" |
| 0690 and a migration become active in the same epoch | the check already holds | the bank knows all new features before it starts a migration |
| Place among the other checks | after: the program to be replaced is right, the buffer exists, belongs to the loader and is a `Buffer`. Before: the comparison of the authority and everything else. Not visible on the chain, only in a log of the validator | "after verifying that the buffer account exists, is owned by the Upgradeable Loader, and deserializes"; then "the remaining checks and steps are unchanged" |
| Where the ELF begins | behind the fixed 37 bytes, also if the buffer has no authority | there the loader writes it, and there the migration reads it |
| Zeros that belong to the ELF | are cut off, too. The expected hash has to be made in the same way | "excluding trailing zero bytes" |
| A buffer with only zeros or without any ELF | its hash is that of no bytes. If that is the expected hash, the migration goes on and fails later, as before | follows from the rule |
| What is copied | everything, with the zeros, as before | "the remaining checks and steps are unchanged" |
| After a mismatch | a warning in the log of the validator, the feature stays active, no account changes, the migration isn't tried again | "the feature is still marked as activated, but the program data remains unchanged" |
| Where the expected hash comes from | `verified_build_hash` of the configuration, `BUILD_HASH` of the associated token program, a parameter for the third | "must be supplied alongside the feature gate in accordance with the validator implementation". The first two were already there, but nobody compared them |

Two consequences for the upgrades among each other, both tested:
- An old-format program that uses `sol_big_mod_exp` can be deployed in the last slot before 0529 becomes active today, because that slot already
  verifies against the next epoch. With 0688 it can't; one slot later it can.
- 0565 doesn't change the environment: the curve syscalls are registered with or without it, only what they answer is different. So 0688 makes
  no difference for it.

## What the tests show

`cargo test --locked` in `last-tests`: 57 tests, all passed (13 arithmetic, 21 calls of the new operations, 8 deployments, 6 migrations,
9 comparisons with the original engine). Three things are done in the same way in all files with transactions:

- **Whole transactions.** On-chain programs of my own (`last-tests/programs`, old and newest format) hand over whatever a test wants. Status,
  exact error, compute units, logs, inner instructions, return data, accounts and the hash of the state are written down.
- **Every way of running.** Each file runs again in 15 combinations: three ways through the bank (Agave's, one table per bank, the table that
  several threads share) times five ways to execute a program (Agave's compiled code, interpreter, the engine's own compiled code, changing over
  in the middle of a run, chance). All lines have to be the same.
- **Without the features.** The notes of the original engine (commit `95b5375`, built in the box; I have deleted that copy again) are in
  `last-tests/tests/before/`, as a hash of each line.

| file | transactions | lines, the same in all 15 combinations |
|---|---|---|
| `transactions.rs` (0529, 0565) | 1,648 | 26,553 |
| `upgrades.rs` (0688, all four together and in four orders) | 417 | 9,104 |
| `migrations.rs` (0690) | 368 | 6,776 |
| `before.rs` (features off; a part of it also on) | 3,875 | 63,830 |

Of the last row, 2,475 transactions with 40,336 lines are compared with the original engine: no difference. The other 1,400 are 700 calls
made by chance, once without and once with the four features: every call that doesn't ask for something new has the same result.

What a careless or hostile program hands over in these tests: lengths of 513 and of almost 2^64; addresses that overflow, don't exist, can't
be written or reach over the end of a region; results on top of the inputs; read-only accounts and accounts of others as the place for a
result; every kind of wrong modulus; coordinates and scalars equal to their limit and above it; valid points with the prime added to a
coordinate; points next to the curve; the wrong byte order; unknown curves and operations; one compute unit too few at every charge; calls
through other programs and in a loop.

**The arithmetic** is compared with two independent implementations: modular exponentiation with `num-bigint` (every length of the modulus
and of the exponent up to 512 bytes, all small numbers, quotients that are hard for the division), the curve with OpenSSL.

**Do the tests notice mistakes?** I put 26 deliberate faults into the engine, one after the other: a price wrong by 1, a missing check, a
feature that is always on or never, and so on. At first two stayed unnoticed: the price of zero bytes at the end of a long exponent, where the
transaction test took the expected price from the engine itself, and a y-coordinate of `p` or more. The engine was right in both places, the tests
were too weak. I added the cases, repeated both faults, and now all 26 are noticed.

**Agave's own unit tests** can't be built here directly, because some crates are missing. In a scratch copy with small stand-ins for
them I ran those next to my changes: 24 of the migrations, 71 of the syscalls, 2 of the compute budget, 297 of the feature set. All passed.
Those of the migrations run with 0690 active, and several of them go through a real activation with the right hash; the program file they need
is missing, so I put in one of mine with its hash. Cases that are written with an expected result or as a matrix were left out. The copy is
deleted.

**Speed** of the arithmetic alone, one thread of this PC while others were using it. The limits named in the texts (20 million units per account
in 200 ms) mean that a unit may take about 10 ns:

| operation | time | per unit |
|---|---|---|
| RSA-2048, exponent 65537 | 26 us | 1.1 ns |
| 512 bytes, exponent of 64 ones | 505 us | 5.3 ns |
| 512 bytes modulo 256 bytes, exponent 1 | 1.8 us | 5.6 ns, the highest of modexp |
| validate | 0.07 us | 3.4 ns |
| decompress | 2.9 us | 4.7 ns |
| add, subtract | 3.1 us | 5.9 ns |
| multiply | 45 us | 5.0 ns |
| sum of 367 products | 5.0 ms | 3.6 ns |

`cargo check --locked` of `fang/replay` with the features of the brief passes, before my changes and after them.

## What I did not test

- **The whole program.** It can't be linked in the box. My tests use the bank and the crates below it, not the code in `replay/src`.
- **The next block early.** When blocks are replayed, this engine can start with a block before its parent is done (`replay/src/stream.rs`).
  I tested only its guess of the environment: in the last slot of an epoch that changes the environment the guess is never right today, so
  the bank says that it can't be used. With 0688 it is right.
- **The proved checker of the engine's own compiled code.** It isn't in the box, so my tests run that code without it. With 0529 the table of
  syscalls has one more entry. Please look whether the checker has a list of its own: then `sol_big_mod_exp` has to be added there.
- **Other machines.** Only x86-64 and only the compiler of the box. The new arithmetic is plain Rust without special instructions.
- **The real programs behind the migrations.** The file that belongs to the `BUILD_HASH` of the associated token program isn't here, nor are
  those of the other migrations. With the engine's own hashes I only tested that a wrong program is refused; the right case is tested with
  programs of mine.
- **`upgrade_core_bpf_program`** still has no caller in the engine, because no upgrade is configured. Only tests call it.
- **Other implementations** of the four texts. Where the tables above say "visible", they may differ from mine.
- **`rattlesnake/bank`** can't be checked on its own here, a crate is missing. I searched it for uses of what I changed and found none.
