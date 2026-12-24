# The tables of the memory regions

> **What is proved:** the tables through which Fang's machine code finds memory lead to the regions that
> the engine has named, and to no other byte. This holds when they are made, when a system call has
> changed the regions, and when a store has got a new place.
>
> **What is supposed:** that the engine names the right regions, and that nobody else writes into the
> tables.

The memory of a program is a list of regions: its read-only bytes, its stack, its heap, and the accounts
of its input. The machine code finds the region of an address with a table lookup. It trusts these
tables: a limit that is one byte too large would let a program read or write memory of others.

[Before a run and behind it](../entry/README.md#the-tables) explains how the lookup works. That page is
about this folder, too, because `prepare` and `outcome` stand on its functions:

| File | |
|---|---|
| [`src/start.rt`](src/start.rt) | `start`: the tables of a new block, out of memory that is all 0 |
| [`src/fill.rt`](src/fill.rt) | `fill`: the tables for a list of regions, at the beginning or behind a system call that has changed it |
| [`src/moved.rt`](src/moved.rt) | `moved`: one region lies somewhere else, or may be written there |
| [`src/heap.rt`](src/heap.rt) | `heap_grow`, `heap_rows`: how much of the heap may be written |
| [`src/first.rt`](src/first.rt) | `first_find`, `first_done`: the first store to a region that is shared |
| [`src/rows.rt`](src/rows.rt), [`src/index.rt`](src/index.rt) | The rows with places and limits, and the numbers that name a row for each page |
| [`specs/Filled.antt`](specs/Filled.antt) | What it means that the tables are right |
| [`lemmas/Right.antt`](lemmas/Right.antt) | Tables that are `Filled` are those that the theorem about the machine code asks for |

It has 550 lines of code, 230 lines of definitions and about 2,300 lines of proofs, without comments and
blank lines.

## Check it yourself

```sh
bazel build //fang/tables:tables                                           # checks every proof of this folder
fang/whole/mistakes.sh one_region_more old_rows heap_behind closed_row     # plants four mistakes in copies of it
```

If the checker is built already, the first takes five seconds and the second less than a minute.
[Check it yourself](../README.md#check-it-yourself) on the page above says what you need first.
