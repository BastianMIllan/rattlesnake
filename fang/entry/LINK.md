<!-- Copyright 2026 The rattlesnake Authors, SPDX-License-Identifier: Apache-2.0 -->
# The seam before and behind a run

Before a run the engine makes a list of the memory regions of the program and calls `block_prepare`. It writes the tables, the registers, the units and all other words that the
machine code reads into the state block. If it answers 1, the engine calls the machine code. Behind the run `block_finish` reads how it has ended, and writes 0 over what the
program has left in its stack and its heap. The checker of the code has an interface of its own (`check_shared`, `check_program`), and so has the interpreter (`LINK.md` of the
crate `steps`). All are parts of one library.

```c
void     block_start  (struct Block *block);                                                             // once, for a new block whose memory is all 0
uint32_t block_prepare(const struct Program *program, const struct Call *call, struct Block *block);     // before each run. 1: go, 0: the machine code must not run

// behind each run, with the same call
void     block_outcome(const struct Call *call, uint64_t meter, const struct Block *block, struct End *end);
void     block_clear  (const struct End *end, struct Memory *memory);
void     block_finish (const struct Call *call, uint64_t meter, const struct Block *block, struct End *end, struct Memory *memory);   // both in one call

// while the program runs, from the handlers that the machine code calls
void     block_written(uint64_t stack, uint64_t low, uint64_t high, struct Block *block);                // somebody else than the code has written to the stack or the heap
uint32_t block_moved  (uint64_t start, uint64_t host, uint64_t size, struct Block *block);               // one region lies elsewhere, or has another right. 0: call block_refill
uint32_t block_refill (const struct Areas *areas, struct Block *block);                                  // the regions have changed. 1: go on
uint64_t block_grow   (uint64_t address, uint64_t bytes, struct Block *block);                           // a store found no row: the distance of the heap if it lies there, or 0
uint64_t block_closed (uint64_t address, uint64_t bytes, const struct Block *block);                     // the row of the closed region in which it lies, or 0
uint64_t block_opened (uint64_t row, uint64_t host, struct Block *block);                                // this region lies at `host` now and is open: its new distance
```

- The caller owns all memory. The functions keep no pointer and no state, take no memory from the system, and come to an end for every input. Several threads may call at the same
  time, each with its own block.
- No pointer is null. A list without entries has any other address.
- All functions work on the parts of the block that `struct Block` names. From `block_start` on, as long as the block lives, only these functions and the machine code write there.
  Words 0 to 11 are the exception: they hold the registers and the units, and the handlers write them.

## The structures

A `T[]` is two words: address, number of entries (in Rattle `&[T]`). `struct Program` is the one that `check_program` has read (`checker/src/door.rt`), and it has to be the very
same numbers: hand over the same structure.

```c
struct Area  { uint64_t start, host, size; };       // the program's address, the host's, and 2 * bytes + 1 if the program may write the bytes where they lie, 2 * bytes if not
struct Areas { struct Area[] areas; };              // Agave's order: read-only bytes of the program, stack, heap, then the input. A region without bytes stays in the list

struct Call {
  struct Area[] areas;
  uint64_t      table;                              // address of `entries` of the program: program->entries once more, as a number
  uint64_t      units;                              // that the program may use
  uint64_t      depth;                              // frames that it may have (max_call_depth), 1 to 64
  uint64_t      heap;                               // so many bytes at the start of the heap may be written at once. 0: only what the code writes without a check.
                                                    // UINT64_MAX: all of it (for a runtime that always clears the whole heap)
  uint64_t      registers[11];                      // r0 to r10, r10 as the program's address
};

struct Block {                                      // six addresses inside of the state block; rdi is what the machine code gets, the address of word 48
  struct Area   (*kept)[620];                       // rdi - 54984
  struct Row    (*rows)[620];                       // rdi - 40064    struct Row { uint64_t start, delta, loads[3], stores[3]; }
  uint64_t      (*words)[63];                       // rdi - 384
  uint32_t      (*guess)[4194304];                  // rdi + 124
  uint32_t      (*first)[2621440];                  // rdi + 16777344
  struct Counts *counts;                            // rdi - 55032    struct Counts { uint64_t rows, pages, constants; }
};

struct End {
  uint64_t value;                                   // r0, and
  uint64_t used;                                    // the units that were used, if `ended` is 1
  uint64_t due;                                     // the units that Agave's meter has to count yet (due_insn_count)
  uint64_t stack;                                   // what may be another number than 0: the first `stack` bytes of the stack,
  uint64_t low, high;                               // the first `low` bytes of the heap, and the heap from byte `high` on
  uint32_t ended;                                   // 1: the program has ended with `value`. 0: its units were used up (ExceededMaxInstructions)
};

struct Memory { uint8_t stack[]; uint8_t heap[]; }; // the host's bytes of regions 1 and 2 of the call, all of them, as bytes that may be written
```

## A new block

Memory that is all 0 (as from `mmap`), then `block_start`. It writes the rows, the entries of both indices for stack and heap, word 21 and the counts. All other fields of the
engine's structure stay with the engine.

## Before the run

`block_prepare` writes the tables and these words:

| Word | What | from |
|---|---|---|
| 0 to 9 | r0 to r9 | `registers` |
| 10 | r10 as an address of the host | `registers[10]` + word 33 |
| 11 | units that are left | `units` |
| 18 | the table for calls through a register | `table` |
| 19, 20 | address of the code, the program's address of its text | `at`, `text_at` |
| 22 | r10 of the last frame that is allowed | word 10 + 4096 * (`depth` - 1) |
| 28 | number of instructions | length of `text` / 8 |
| 29 | where the code begins | `at` + `first` |
| 32 | r10 of the deepest frame so far | word 10 |
| 33, 34 | distance of the stack, address of the heap | `areas` |

It answers 0 for: 2^31 units or more; another r10 than 0x200001000; `depth` 0 or above 64; fewer than three regions; read-only bytes that may be written, begin at 8 GB or later, or
reach over a multiple of 4 GB; another stack than 64 frames of 4 KB at 0x200000000 that may be written; a heap that is not at 0x300000000, may not be written, or has less than 32
KB or more than 4 GB; input regions out of order, overlapping, below 0x400000000 or reaching behind 0x500000000; more than 612 input regions, also if some have no bytes; `heap_end`
behind the end of the heap. The block is in order behind an answer of 0 too: it can be used for the next program.

Two parts of the heap may be written at once, and the code asks once before it writes elsewhere. One is the front: its length is the largest one of `heap_end`, `heap` and 1,
rounded up to a multiple of 64, and not more than the heap has. The other is the end: the last 1,024 bytes that are not in front, because the usual allocator of a program begins
there.

## Behind the run

`block_outcome` gets the `Call` of `block_prepare` once more. If no handler has ended the run, `ended`, `value` and `used` are its outcome.

**The units.** `meter` is what Agave's meter had left when it has counted last: `previous_instruction_meter` as it is behind the run. That is `units`, or what a system call has
left there. `due` is what Agave has to count yet, and goes into `due_insn_count` as it is. It is `meter` minus the units that are left if the program has ended, and all of `meter`
if its units were used up. `counted` in `lemmas/Ends.antt`: if the meter has not counted more than the program has used, then what it has counted before (`units` - `meter`) and
`due` are together what the program has used, or all that it had.

**The memory.** `stack`, `low` and `high` are right in every case, also when a handler has ended the run. Every byte of the two regions that they do not name is as it was when the
machine code was called, and the numbers never leave the two regions: `stack` is at most 262144, and `low` <= `high` <= length of the heap. That is a part of the theorem (`Named`).
If the state block names another place for the stack or the heap than the call, all bytes of both are named.

`block_clear` writes 0 over the bytes that `End` names and changes no other byte. So the memory is all 0 again if it was all 0 before the run (`clears` and `blank_again` in
`lemmas/Next.antt`), and the next program finds zeros in it, whatever the length of its heap (`finds_zeros`). It may be told of more than `block_outcome` has named, never of
less. Two things are left to the caller: `struct Memory` has to be the memory of regions 1 and 2, and nobody may write there between two programs.

**The next run.** Behind every run the lists in the state block are in order, however it has ended, so `block_prepare` may be called for the next program (`in_order` in `Finished`,
`specs/Statement.antt`). It is left to the caller that nobody writes there between two programs.

## The handlers

Six functions are for them. The last five belong to the crate `tables`, and their promises stand there.

**`block_written`.** The machine code writes to the stack and the heap only where the tables allow it, and `block_outcome` reads there what can have been written. Agave's functions
and the interpreter write to the same memory by themselves, so the tables have to learn of it: somebody has written in the first `stack` bytes of the stack, in the first `low`
bytes of the heap, or in the heap from byte `high` on, and nowhere else in the two regions. The marks in Agave's memory mapping are such numbers. They count from the start of the
run, and a second call with the same numbers changes nothing.

- It is called behind each system call, whether that has succeeded or not, and whenever the interpreter has run: before the machine code goes on, and also when the program has
  ended there. Without it `block_outcome` does not name these bytes, and the next program would find them.
- The call may be left out if the tables have the marks already: the host's address of the stack plus `stack` is not more than word 32, `low` is not more than the first limit for
  stores in row 4, and row 5 does not begin behind 0x300000000 + `high`.
- Larger numbers are allowed. For the stack `block_written` rounds up to whole frames, but it opens no frame that the program may not have. So with a `depth` below 64 a handler
  must not write behind these frames. With 64 they are the whole stack.
- If the regions have changed too, `block_written` comes first, then `block_moved` or `block_refill`.

`lemmas/Handlers.antt` proves that the state block is then as the contracts of the handlers ask for it: if the program goes on (`goes_on`, `refilled`), and if it has ended
(`has_ended`).

**`block_moved`** is for a system call that has given the bytes of a region of the input another place in the host, or the right to be written there, or has taken it. The number of
bytes is the same. The three numbers are the new `Area`. If it answers 1, the tables are right for the list with this one in the place of the old one. If it answers 0, nothing has
changed, and `block_refill` is needed. For several regions it is called for one after the other.

**`block_refill`** is for all other changes. It answers 0 if the first three regions are not where they were at the start, or if the list has a fault as above: then this run must
not go back into the machine code.

**`block_grow`**: the store lies in the heap, and from now on the heap may be written there. The answer is 0 for every address outside of the heap, so it need not be asked for
these.

**`block_closed` and `block_opened`** go together: between the two calls the engine gives the region a place of its own.

## What only the engine can promise

The theorem about a whole run (`whole_run` in `lemmas/Whole.antt`): `check_shared` and `check_program` have answered 0, `block_prepare` has answered 1, the handlers keep their
contracts, and the engine keeps these five promises when it calls the machine code. Then the code comes back like a function in C, and either a handler has told an outcome that the
specification has for this program and this call, or `block_outcome` says it. The promises stand in `specs/Statement.antt` under the names in brackets.

1. **The call is one of a function in C** at the routine `entry` of the shared part. The address of word 48 of the state block (rdi) is its only argument. [`CalledAsC`]
2. **Nobody has written into the state block** since `block_prepare` has left it, and the table `entries` of the program lies at `table`. [`StillThere`]
3. **The list of areas is the memory of the program**, as the loader and the runtime of Agave have made it: each area names the bytes of one region where they lie in the host, and
   is open only if the program may write them there. No two regions have an address of the program in common. The first region holds the read-only bytes of the program. [`Regions`]
4. **Every byte of the host has one owner.** The regions, the state block and the stack of the thread do not meet. [`Apart`]
5. **The process has the rights for it:** the regions, the state block and the stack may be read, and the open regions and the stack written (of the stack of the thread, 8 KB below
   the call are enough). Nobody may write the code and the table `entries`. [`Rights`]

The theorem holds for the bytes that lie in the stack and the heap then, whatever they are: they are the memory of the program in the specification. But a program of Agave has to
find zeros there. For the first program the memory is new, and behind each run `block_clear` leaves zeros.

Two more things stand in the interface of the checker. One is what has to hold since the code was loaded (`Loaded` in its `specs/Engine.antt`): the processor has the instructions
of x86-64-v3, the bytes that were checked lie at their addresses, unchanged, and may be executed, and the shared routines may write the first words of the state block. The other is
what the handlers may do. They also keep notes, in a form that the theorem leaves to them: what the program has logged, and which regions there are and where they lie, as Agave's
mapping has them. These notes have to be right at the start too (`knows`). They must not lie in memory that an open region has had and left in the same run: the rights in the theorem
are the same for the whole run, so it does not say that the code leaves this memory alone. `lemmas/Example.antt` shows a program, a call and a state of the processor for which all
five hold at once, and for which stack and heap are 0.

The crate [`whole`](../whole) says what each handler has to do, one step after the other, and has the whole list in one place (`Promises` in its `specs/Statement.antt`).

## The library

[`library/`](../library) is a small crate that exports these functions, the two of the checker and the six of the interpreter. It has no proof of its own, because its caller is no Rattle code:
nobody shows that the caller hands over valid structures. `src/lib.rt` of the crate `entry` has the structures `Call` and `End`; `src/prepare.rt`, `src/outcome.rt`, `src/clear.rt`
and `src/written.rt` have the four functions with their contracts. The others stand in the crate `tables`.
