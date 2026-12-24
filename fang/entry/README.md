# Before a run and behind it

> **What is proved:** `prepare` writes everything into the engine's state block that the machine code of
> an accepted program expects there, or it says no. Behind the run `outcome` reads the result, the units
> and which bytes of the stack and the heap may have changed. `clear` writes 0 to these bytes and changes
> no other. One theorem goes from the first of these functions to the last.
>
> **What is supposed:** that the engine tells `prepare` where the memory of the program really lies, that
> it calls the machine code like a function in C, and that nobody else writes into the state block.
> [What only the engine can promise](LINK.md#what-only-the-engine-can-promise) has the list.

The [checker](../checker) proves something about the machine code of a program, *if* this code is called
in the right way: with the registers, the units and the memory regions of the program in the engine's
state block, and with tables in which the code finds these regions. Two crates fill the block and read
it, both written in Rattle: this one, and [`tables/`](../tables) below it. This page is about both.

## The functions

| Function | When | What its contract says |
|---|---|---|
| `start` in [`tables/`](../tables/src/start.rt) | Once for each state block | Out of memory that is all 0 it makes tables that are in order |
| `prepare` in [`src/prepare.rt`](src/prepare.rt) | Before each run | If it answers true: the tables lead to the regions that it was given and to no other byte, and registers, units and limits are those of the call. If it answers false, this program must not run as machine code. The tables are in order in both cases |
| `written` in [`src/written.rt`](src/written.rt) | Behind each system call, and behind the interpreter | The bytes that somebody else has written to the stack or the heap belong to the part that `outcome` names later |
| `moved` and `fill` in [`tables/`](../tables/src) | Behind a system call that has changed regions | The tables are right for the new list of regions. Or the answer is no, and `moved` has changed nothing then |
| `heap_grow`, `first_find`, `first_done` in [`tables/`](../tables/src) | A store has found no row in the tables | More of the heap may be written; or a shared region has its own place |
| `outcome` in [`src/outcome.rt`](src/outcome.rt) | Behind the run | The result, the units, and which bytes may have changed |
| `clear` in [`src/clear.rt`](src/clear.rt) | Behind the run | The named bytes are 0, and all others are as they were |

All of them come to an end and do not panic. They take no memory from the system and keep nothing between
two calls. The engine calls them as functions in C: [`LINK.md`](LINK.md) has their C names, the
structures, and the rules for the caller. For each program `prepare` refuses what the theorem does not
cover, for example 2^31 units or more, a heap below 32 KB, regions that overlap, or more than 612 regions
of input. The engine then leaves the run to Agave.

## The theorem

`whole_run` in [`lemmas/Whole.antt`](lemmas/Whole.antt) is about one run. Suppose that the checker has
accepted the machine code, that `prepare` has answered true, that the engine keeps the promises of
[`specs/Statement.antt`](specs/Statement.antt), and that the four functions in Rust which the machine
code calls keep the contracts that the checker's theorem gives them. Then the thread comes back to Rust,
and what `outcome` says is right. [`whole/`](../whole) goes one step further: there these functions are
opened, as far as they consist of proved ones.

Two smaller theorems are about one program after the other:

- `clears` in [`lemmas/Next.antt`](lemmas/Next.antt): if `clear` has got the stack and the heap of this
  run, and has been told of all that `outcome` has named, it has done what the next program needs.
- `empty_again` in [`lemmas/Clean.antt`](lemmas/Clean.antt): if a run has found zeros in its stack and
  its heap, and they are cleared behind it, the next one finds zeros. `blank_again` and `finds_zeros` in
  `Next.antt` say it for memory that programs with heaps of different lengths use one after the other.

A program is not required to have found zeros. `whole_run` holds for whatever bytes lie there: then these
bytes are the memory of the program in the specification.

## The tables

The machine code does not search for a region. It takes a number for the page of 8 KB in which an address
lies, and this number names a row of a table. A row has the place where a region begins, the distance to
the real bytes, and limits for loads and stores of 1, 4 and 8 bytes. A limit that is one byte too large
would let a program read or write memory of others, so the proof of the machine code asks for tables that
are right. [`tables/specs/Filled.antt`](../tables/specs/Filled.antt) says what that means, and `fill`,
`moved` and the others are proved to keep it.

The tables also keep the record of what was written. A store finds a row only in the part of the stack
and of the heap that is open. The code opens the next frame when it goes deeper than before. For the heap
it asks `heap_grow`. So the limits in the tables say behind the run what can have been written.

## What is not proved here

- The [promises](LINK.md#what-only-the-engine-can-promise) that only the engine can give.
- That Rust gives `clear` the real stack and the real heap, and that nobody writes there or into the
  tables between two programs.
- The machine code of these functions, which Rattle's compiler makes, and the
  [small file](../library/src/lib.rt) that gives them their C names.

## The size

Both crates together have about 750 lines of code, 490 lines of definitions and 3,700 lines of proofs,
without comments and blank lines.

## Check it yourself

You need Rattle next to this repository, as [Check it yourself](../README.md#check-it-yourself) on the
page above says.

```sh
bazel build //fang/tables:tables //fang/entry:entry      # checks every proof of both crates, and of the checker below them
```

If the checker is built already, this takes ten seconds with four jobs at a time. The largest step needs
0.8 GB of memory.

[`whole/mistakes.sh`](../whole/mistakes.sh) plants mistakes in these two crates, among others:

```sh
fang/whole/mistakes.sh one_region_more old_rows heap_behind closed_row      # four in tables/
fang/whole/mistakes.sh result_of_r1 too_many_units heap_end other_heap \
    last_byte front_cleared prepared_never open_tables                      # eight in entry/
```

Each of the two takes less than a minute. [`whole/recheck.sh`](../whole/recheck.sh) gives the finished
proofs to Rattle's second, small checker, these two crates included.
