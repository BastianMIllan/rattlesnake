# SIMD-0670, "ABIv1 invoke signed V2 syscall": what was built

A program can now call another program and name the accounts by their place in its own list (4 bytes each) instead of handing over two long tables.
The new system call is `sol_invoke_signed_v2`. It is behind the feature `GzNCNwQRTZdmHuhgfQ7PYFYX57Sd6Y2is1f5JeDDJTeZ` and does not exist until the chain
turns that on.

It was built from `text/SIMD-0670.md` and the code of this engine only. I do not remember code of anybody else for this SIMD. (The start of my session showed
an index of notes of the person I work for, one line each. One line says that upgrades have been built from their texts before; none is about this SIMD. I have
opened none of them.)

## What I changed

All in `fang/rattlesnake/patch/`; 294 lines more, 2 changed.

| File | What | Why |
|---|---|---|
| `agave-feature-set/src/lib.rs` 86, 193, 355, 1612, 2759 | the feature `enable_invoke_signed_v2_syscall`: field, look-up, passed on to the runtime, id, name in the list | the same five places as every other feature |
| `solana-svm-feature-set/src/lib.rs` 53, 108 | the switch for the runtime | the same |
| `solana-syscalls/src/lib.rs` 333, 455-460 | registers the call only if the feature is active | without it the table of system calls is the old one, byte for byte |
| `solana-syscalls/src/cpi.rs` 93-134 | the call itself: three arguments, handed to `cpi_common` as the C and the Rust call do | "The CPI logic in the runtime remains unchanged" |
| `solana-program-runtime/src/cpi.rs` 105-132 | `CpiInstruction` (40 bytes) and `CpiAccount` (4 bytes), sizes and places checked by the compiler | the two structs of the text |
| same, 581 | `from_serialized_account`: finds lamports, owner, length and data of an account where the runtime itself has put them into the input of the caller | instead of the pointers of an `AccountInfo` |
| same, 879 | `translate_instruction_v2`: like the C variant, but the key comes from the index | |
| same, 939 | `translate_accounts_v2`: like the common part of the other two, but there is nothing to search | |

Everything after that (rights, seeds, which programs may be called, depth, the way changes go there and back) is the existing code, not a copy.

The engine has a shorter way for calls (`RSX_CROSS`, `cross_cpi.rs`). It knows the two older layouts only. The new call says "no known layout" (`LAYOUT` stays
0) and takes the usual way, also when that switch is on. The results are the same; it is not faster there.

`rattlesnake/bank/src/cpi_native.rs` is a separate prototype for one fixed program that uses the Rust call. `replay` does not use it; I left it as it is.

## What the text leaves open, and what I chose

1. **Is the charge for the account information (80 bytes per account, in steps of 250) still taken?** This is the most important one: a wrong choice gives
   other units in every call with four accounts or more. The text says "the CU charge remains based on 34 bytes per account", which could mean that only the 34
   are left. But it also says "The same input validation and CU metering apply" and "All other costs of a CPI remain the same". The table of measurements
   decides it. With both charges its four numbers for the new call are exactly 1163 + n + 34n/250 + 80n/250 (each rounded down, 12 more from two-digit counts
   on): 1174, 1198, 1221, 1267. The numbers for the old call fit in the same way with 25 per account: 1376, 1592, 1999, 2813. Without the 80 there is no whole
   number per account that fits. **Chosen: it is taken**, at the same moment as today, for each `CpiAccount` (repeated ones, too).
2. **An index that the caller does not have.** The text names no error. Chosen: `MissingAccount`, the error that the runtime gives today for an account that is
   not there (`get_key_of_instruction_account`). No line in the log, as there is none in that function.
3. **Flags other than 0 and 1.** The text has them as `u8`. Chosen: `InvalidArgument`, as for the C call today ("The same input validation").
4. **The order of these checks** (it decides which error a transaction gets and how much it has paid). Chosen: that of the C call: struct, program id, list,
   data, size limits, charge, then account by account first the flags, then the index; after that seeds, permitted programs, rights.
5. **Which length does an account have?** Today the caller gives it in the `AccountInfo`. Here there is none. Chosen: the length that stands before the data in
   the input of the caller. That is where a program writes a new length, and where the runtime writes it after a call. Too long: `InvalidRealloc`, as today.
   So all changes that the caller has made in its input are seen by the called program ("reading the account information through the instruction account
   index").
6. **Do keys in the memory of the caller still count?** Chosen: no. If a program has overwritten a key in its own input, the older calls do not find the
   account (`MissingAccount`), the new one does: the index decides, and the key comes from the runtime.
7. **Which list does the index mean?** Once the text says "the index of an account in the transaction" (alternative 3), but in the struct "Index of the account
   in the current instruction", and so in the design. Chosen: the current instruction. An account that is there twice can be named by either place.
8. **May the new structs lie in the input area?** Today account infos must not (`InvalidPointer`), because such a table could be written over by its own call.
   Chosen: they may. The new structs are read once, before anything is written, and today the instruction itself may lie there, too.
9. **Alignment.** Chosen: as for the other structs: 8 for `CpiInstruction`, 2 for `CpiAccount`, not checked for programs of the oldest loader.
10. **Registers 4 and 5.** The call has three arguments. Chosen: the other two are not looked at. The result is 0, as for the other calls.
11. **Executable accounts in the list.** Chosen: as today: their length is paid for, nothing is copied.
12. **Name and activation.** The text has no feature name. Chosen: `enable_invoke_signed_v2_syscall`. Programs of SBPF v0 with the new call can not be deployed
    before the activation; programs of SBPF v3 can, and fail when they come to the call. Both is what the engine does with any unknown system call.

## What was tested

`fang/simd0670/` (see its README). Whole transactions on a bank, by a program that can do everything by a list of steps, compiled for the loaders 1, 2 and 3
and for SBPF v0 and v3, on three kinds of chains (with and without the newer memory rules). A comparison is about everything: result, error, units,
log, inner instructions, return data, all accounts. (Exceptions: calls inside of calls have other instruction data by nature, so their list of inner
instructions is left out there; and at the size limits with few units only the errors are compared.)

* **Rules**: the layout; costs in 13 sizes up to 255 accounts and 10,240 bytes, to the unit; wrong indexes and flags; pointers into nothing, unaligned, too long;
  256 accounts and 10,241 bytes; rights that the caller does not have; seeds; forbidden programs; changes in both directions, growing and shrinking; calls
  inside of calls up to the limit; too few units, at many places.
* **By chance**: the same transaction once with an older call and once with the new one must leave the same behind. One larger run: 144,000 transactions in each
  of three ways (interpreter, compiler of Agave, own compiler), 42,700 of them successful, no difference. (Together with the rules: 22 kinds of errors.) The usual test takes 100 pairs per
  group instead of 4,000.
* **Blocks**: 450 transactions with the older call and the same with the new one: equal state hashes.
* **Activation** at the start of an epoch: nothing before, everything from the first slot on, for programs that were deployed and compiled before; deployment
  before and after.
* **Without the feature**: 5,400 transactions, state hashes included, give exactly the lines that the untouched engine (commit 13bfa09) has written.
* **Every way in which the engine runs a program**: all of that in 24 settings: interpreter, compiler of Agave, own first compiler, generator 1, generator 2,
  helpers, code made on the spot, by chance; most of them also with the shorter ways, two also with the self-checks of those. All the same. The test also checks that the
  right one was at work: in the ways that compile at once, which code every program has; in the ways "on the spot" and "helpers", how many units each of them
  has really run (generator 2: more than half, where chance does not decide).
* **Do the tests notice mistakes?** I built 17 mistakes into a copy, one at a time. 16 are noticed. One of them (size limit checked after the charge) was not at
  first; there is a rule for it now. The 17th (writing back accounts that were handed over as read-only) changes nothing that can be seen.
* The existing unit tests of the three changed crates that can be built here: 456 passed.
* `cargo check --locked` of `replay` with the usual features: passes.

## What was not tested

* The whole program (`replay`) and real blocks: it can not be linked in the box. The same goes for generator 2 with its proof check: here only the part without it
  could run (`RS_CHECKED=0`), and without that switch the engine takes the compiler of Agave.
* Nothing was compared with another implementation. Points 1 to 12 are my reading.
* SBPF v1, v2 and v4, and loader 4.
* Many threads running transactions at the same time (the helpers do run beside the test).
* Speed.

## Noticed on the way, not from this upgrade, not changed

* The options `RS_OPT=516` without a generator (also 548, 772, 1540: blocks counted at once and the fast stack, but no address cache) crash the own first compiler.
  Generator 1 (`RS_SHAPE` 3, 7, 1023, 2047) crashes with some programs on a chain without the newer memory rules. The untouched engine does the same. So generator 1
  is tested on two of the three kinds of chains.
* With `RS_SETUP` 1, 2 or 256 generator 2 leaves every run to the interpreter. The results are right.
* A debug check in `aligned_memory.rs` ("attempted to shrink AlignedVec") fires for some programs when `solana-sbpf` is built with debug checks, because `elf.rs` shortens
  such a vector. The test crate switches the debug checks of that one crate off.
* The unit tests in `solana-program-runtime/src/loaded_programs.rs` do not compile in this engine (an `Arc` is missing in them), and those of `program_cache_entry.rs`
  need them. `test-case` and `solana-program` are not in `vendor/`; for the 456 tests above I used a small stand-in in a copy and left out the one test that needs
  `solana-program`.
