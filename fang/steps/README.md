# The interpreter behind the machine code

> **What is proved:** each instruction that this interpreter does is a step of the sBPF specification. It
> stops in front of what it cannot do itself, and its contract says for every such stop what is true
> there. Two more functions take the state of a program over from the machine code and hand it back, and
> they are proved, too.
>
> **What is supposed:** that Rust hands over valid memory to which nobody else writes meanwhile, and the
> program that the checker has accepted.

Fang's machine code does not do everything itself. It is left, for example, in front of an instruction
that fails, when the units may not last for the next piece of the program, or when several memory checks
that it has joined into one do not hold together. Then a function in Rust calls this interpreter. It
runs the program on from there: to the next instruction at which the machine code can be entered, or to
the end of the program.

The other interpreter of this repository, `run` in [`vm/`](../../vm), has the memory of the program for
itself. This one works where the engine keeps the registers and the regions, and it stops at every
system call, because system calls are Rust. Both are proved against the same
[specification](../../vm/specs/Spec.antt). This page is for readers of the source.

## The functions

| Function | What it does |
|---|---|
| `take_over` in [`src/block.rt`](src/block.rt) | Reads from the engine's state block where the machine code was left, and with which registers and units |
| `run_on` in [`src/door.rt`](src/door.rt) | Does instructions until something is in the way, and says what |
| `open_calls` in [`src/block.rt`](src/block.rt) | Reads the call frames of the program from the stack of the machine code. This is needed only if the interpreter comes to a call or a return |
| `hand_back` in [`src/block.rt`](src/block.rt) | Writes registers, units and the place in the machine code into the state block, so that the code can go on |
| `rows_ascend`, `areas_ascend` in [`src/door.rt`](src/door.rt) | Say whether two lists are in ascending order, so that `run_on` may search them by halves |

All of them come to an end and do not panic. They take no memory from the system and keep nothing between
two calls. [`LINK.md`](LINK.md) is the page for whoever calls them: the structures, the numbers of the
answers, and what the caller has to do after each of them.

## What `run_on` promises

It has the state of a program as its argument, and [`specs/State.antt`](specs/State.antt) says which
state of the specification this is. `Answers` in [`specs/Answer.antt`](specs/Answer.antt) and `Ran` in
[`specs/Promise.antt`](specs/Promise.antt) say what holds when it returns. The state has changed by steps
of the specification, one behind the other, and it has stopped for one of these reasons:

| Why | What is proved |
|---|---|
| The machine code can go on | At least one instruction is done, units are left, and r10 is the same |
| The program has ended | The specification ends here, with this r0 |
| An error | The specification has this error at this instruction |
| A system call | The next instruction calls this function. Its unit is counted |
| A store to a region that is still shared | The program may write there, and the bytes have no place of their own yet. The store is not done and not counted |
| A store that no region holds | The specification has an error here. It is Rust that knows whether an account gets longer |
| The call frames are needed | The state is right, and nothing more is promised |

Every error of the specification is found here: division by zero, an unknown instruction, too many open
calls, a call to a place outside of the program, a load or a store that is not allowed, and the end of
the units.

`run_on` also keeps the record of what it has written in each region: the first bytes up to one mark and
the last bytes from another one on. What lies between the marks is as it was.

## From here to a whole run

Between two calls of `run_on` stands work that only Rust can do: a system call, or a place for a region
that is written for the first time. [`handlers/`](../handlers) says what has to be done there, and proves
that the interpreter and this work together keep the contract that the theorem about the machine code
asks for. [`whole/`](../whole) has the theorem about whole runs.

## What is not proved here

- What a system call does, and that an account gets its new place or its new length as Agave wants it.
- That the caller gives valid memory, and that nobody else writes to it during a call.
- The machine code of this interpreter, which Rattle's compiler makes, and the
  [small file](../library/src/lib.rt) that gives the functions their C names.
- How long it takes. An instruction costs a few nanoseconds, by our measurements.

## The size

It has 1,120 lines of code, 460 lines of definitions and about 1,500 lines of proofs, without comments
and blank lines.

## Check it yourself

You need Rattle next to this repository, as [Check it yourself](../README.md#check-it-yourself) on the
page above says.

```sh
bazel build //fang/steps:steps                                              # checks every proof of this folder
fang/whole/mistakes.sh one_call_more one_unit_more one_byte_behind any_frame      # plants four mistakes in copies of it
```

If [`vm/`](../../vm) is built already, the build takes about five seconds with four jobs at a time, and
its largest step needs 1 GB of memory. The four mistakes take a minute.
[`whole/recheck.sh`](../whole/recheck.sh) gives the finished proofs to Rattle's second, small checker,
this crate included.
