# Between the machine code and the interpreter

> **What is proved:** a function in Rust that leaves a program to the [interpreter](../steps), and does
> what stands here between two calls of it, keeps the contract that the theorem about the machine code
> asks for.
>
> **What is supposed:** that the functions in Rust do this. It is part of the
> [twelve promises](../whole/README.md#the-twelve-promises).

This folder has no code. It has definitions and proofs for two functions of the engine, `slow` and
`finish`. The machine code calls them for instructions that it does not do itself. Both call the
interpreter, again and again, with system calls in between. `slow` goes back into the machine code when
it can, and `finish` runs the program to its end.

[`specs/Handler.antt`](specs/Handler.antt) says step by step what they have to do:

| Definition | What it says |
|---|---|
| `Takes` | `take_over` has said 1 for the state block as it was when the function was called |
| `Gets` | The ways from one call of `run_on` to the next: it has run, a region has got a place of its own with the same bytes, the call frames were read, a system call is done, or an account has got longer |
| `Ends` | The four ways to an outcome: the program has ended, an error, a system call that has ended the run, a store that no region takes |
| `Gives` | `run_on` has stopped at an entry of the machine code, and `hand_back` has said 1 |
| `Slow`, `Finish` | All of it together, and what is left to believe: that the function returns as one in C does, that its notes fit, and that an outcome is told |

[`specs/Rows.antt`](specs/Rows.antt) says that the interpreter gets the program that the checker has read.

The main lemmas are in three files:

- [`lemmas/Connection.antt`](lemmas/Connection.antt): `slow_goes_on`, `slow_refuses` and `finish_right`.
  Whoever has done what stands above keeps the contracts `GoesOn`, `Refuses` and `Over` of
  [`Run.antt`](../checker/specs/Run.antt) in the crate of the checker.
- [`lemmas/Promises.antt`](lemmas/Promises.antt): what stands above about the functions of the
  interpreter is what these functions promise, word for word. So nothing is asked for that they do not
  give.
- [`lemmas/Always.antt`](lemmas/Always.antt): where such a function calls them, `take_over` and
  `open_calls` always say 1.

[`whole/`](../whole) puts this together with the tables of the regions, and with the two other functions
that the machine code calls. The definitions have 240 lines, the proofs about 1,900, without comments and
blank lines.

## Check it yourself

```sh
bazel build //fang/handlers:handlers                     # checks every proof of this folder, and of those below it
fang/whole/mistakes.sh called_again other_rights         # plants two mistakes in the definitions
```

Each of the two takes less than half a minute if everything below this folder is built already.
[Check it yourself](../README.md#check-it-yourself) on the page above says what you need first.
