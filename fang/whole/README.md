# A whole run

> **What is proved:** Fang's checker has accepted a program, `prepare` has got its run ready and has
> said yes, and the machine code is called. If the Rust code around keeps twelve promises, the thread
> comes back to Rust, whatever the model of the processor leaves open, as soon as every function in
> Rust that it has called has returned. Then the engine learns an outcome that the sBPF specification
> has for this program, and it learns which bytes of the stack and the heap may have changed.
>
> **What is supposed:** the [twelve promises](#the-twelve-promises). They were read and tested. Nobody
> has proved them.

This folder has no code. It has the theorem that joins the other folders of [`fang/`](..): the
[checker](../checker), what happens [before and behind a run](../entry), and the
[interpreter](../steps) that does what the machine code leaves over. This page is for readers of the
statement. The page [above](../README.md) says what it means for a program on Solana, and what else has
to be believed.

## The theorem

It is `whole_engine` in [`lemmas/Whole.antt`](lemmas/Whole.antt). Its premises are

- `AroundRight` and `Accepted`: the two functions of the checker have answered 0;
- `Prepared`: `prepare` has answered true, and this is what it has left in the state block;
- `Meant`: names for the program, the call, its budget and the bytes that lie in the stack and the heap
  at the start. Nothing is asked of anybody there;
- `Promises`: the twelve promises.

Its conclusion is

```
Thread e Handler (λ last. (last_place : ℕ → ℕ)
  × Finished (with_notes e rest) (start_of p c mem log) c cpu last_place last) cpu
```

**`Thread`** says that a thread on Rattle's model of an x86-64 processor gets to a goal
([`specs/Statement.antt`](specs/Statement.antt)). There are three ways: it is there; or the next
instruction exists, may run and does nothing that it has no right to, and the thread gets to the goal
from every state that the model allows behind it; or it stands at one of four addresses where Rust goes
on, and it gets to the goal from every state in which this function may return. Such a thread cannot go
on forever by itself. That a function in Rust returns is not claimed.

**`Finished`** says what holds then ([`../entry/specs/Statement.antt`](../entry/specs/Statement.antt)):

- `in_rust`: the thread is back as from the call of a function in C.
- `in_order`: the tables in the state block are in order, however the run has ended, so `prepare` may be
  called for the next program.
- `learns`: let `outcome` read what lies in the state block then. Its answer is right, in two ways.
  `Learns` is about the result, `Named` about the memory.

**`Learns`** has three cases:

| Case | What is known |
|---|---|
| `told` | One of the functions in Rust has written down an outcome, and the specification has it for this program and this call |
| `ended` | The program has ended in its machine code. The specification has this run, with this r0 and these units, and the memory of the program is that of the specification |
| `used_up` | The units were used up in the machine code. The specification has this run, too: it ends with `ExceededMaxInstructions`. The log is right, and nothing is said about the memory |

**`Named`**: the answer of `outcome` names the first bytes of the stack, the first bytes of the heap and
the last bytes of the heap. All other bytes of the two are as they were when the run began.

`called_engine` in [`lemmas/Called.antt`](lemmas/Called.antt) says the same in the words of the
functions, with their contracts copied from the sources: from the answers of `accepts_shared`,
`accepts_program` and `prepare` to the answer of `outcome`, and to the next call of `prepare`.
`clear_promise` adds `clear`: the named bytes are 0 behind it, and no other byte has changed.

## The twelve promises

They are the fields of `Promises` in [`specs/Statement.antt`](specs/Statement.antt), in the order in
which they are needed. The page above has them
[in plain words](../README.md#twelve-promises-of-the-rust-code). This table says which Rust code has to
keep them. `g2.rs` is the file `jit/g2.rs` in the engine's `sbpf-ceil`, the others stand in `jit/g2/`
next to it. [`library/`](../library) builds this engine.

| Promise | The Rust code that keeps it |
|---|---|
| `loaded` | `checked.rs` lets the checker read the code where it will run. `prof::freeze` takes the right to write away from its pages before the first run. `processor` asks for the instructions of x86-64-v3. `run` leaves programs with another price for the four memory calls to Agave |
| `fair` | Agave's system calls get copies of r1 to r5 and the memory mapping, and never the registers or the call frames of the program |
| `called` | One line in `run`. The argument is the address of word 48 of the state block |
| `still_there` | `run` calls `prepare` last. Nobody writes into the block between the two |
| `regions` | `list` in `block.rs` copies the regions of Agave's mapping, in its order. A region is open if its bytes belong to this run |
| `apart` | `fresh` in `block.rs` takes each state block from the system, in a mapping of its own. One run at a time has it |
| `rights` | `fresh` maps it for reading and writing, and `freeze` closes the code and its tables. The functions in `block.rs` look whether everything lies below address 2^47 |
| `knows` | Agave's mapping says where the regions lie. The mapping, the log and the result lie in Rust's own memory |
| `first` | `g2_first` and `opens`. There are three ways out: nothing has changed, more of the heap is open, or an account has got a copy of its own |
| `system` | `g2_sys`. Behind Agave's function, `written` tells the tables where it has written, and `refilled` which regions have changed |
| `slow`, `finish` | `interpret.rs` |

What a function in Rust has to have done when it returns stands in
[`specs/Handlers.antt`](specs/Handlers.antt), step by step: which proved functions it has called and with
what, what it has copied, and what Agave has done in between. That the tables are right again is not
asked there. It follows from the contracts of the proved functions.

**How they were tested.** A copy of the engine looked at every clause of these promises, whenever the
machine code was called, and whenever a function in Rust was called and came back: in 3,098,414 runs of
random programs, and in 23,569 runs in 16 blocks of mainnet. The clauses have 134 cases. 133 occurred,
and none was broken. The missing one is about a table row that no address fits. Then 82 mistakes were
planted into the Rust code around a run, one at a time. Two of them change nothing, for good reasons,
and the 80 others were noticed. [The page above](../README.md#what-was-tested) has the tests of whole
programs and blocks.

## Can all of them hold at once?

Yes. `promises` in [`lemmas/Example.antt`](lemmas/Example.antt) shows a run in which all twelve hold, and
`example` puts it into the theorem. The run exists for every program that the checker has accepted, if
its addresses and lengths are of a usual size. It has an input region with any bytes in it and a shared
account that the program may write, and its tables are full, as `prepare` fills them. For each of the
four functions in Rust there is a state in which it may return, among them the copy of the shared account
(`copy_returns`) and a way back into the machine code from the interpreter (`jump_returns`,
`call_returns`).

Not shown there: an engine that keeps the log in its notes, and a way back from the interpreter behind a
region check. The test above has both.

## What the statement leaves out

- **One set of rights for the whole run.** The theorem has one answer for each address: whether the
  machine code may write there, from the start of a run to its end. When Agave makes an account longer,
  its bytes may move. The old place keeps its right in the theorem, so the theorem does not exclude that
  the code writes there later. For each stretch between two calls of Rust the checker's theorem does
  exclude it. The same limit forbids the engine to keep its notes in such a place (`knows`).
- **A copy that Agave refuses.** `Stops` has no case for it. Agave says that it cannot happen.
- **Runs that Fang breaks off**, because nobody needs their result. They say that the units are used up
  while some are left, which is no outcome of the specification. The engine throws them away.
- **The memory when the units run out** in the machine code, as the table says.

## Read it

Definitions only, no proofs, in this order: [`specs/Statement.antt`](specs/Statement.antt),
[`../entry/specs/Statement.antt`](../entry/specs/Statement.antt),
[`specs/Handlers.antt`](specs/Handlers.antt), [`specs/Lists.antt`](specs/Lists.antt),
[`../handlers/specs/Handler.antt`](../handlers/specs/Handler.antt), and
[`../steps/specs/Promise.antt`](../steps/specs/Promise.antt) for the interpreter. Below them are the
statement files of the [checker](../checker/README.md#the-theorem) and the
[specification](../../vm/specs/Spec.antt).

## Check it yourself

You need Rattle next to this repository, as [the page above](../README.md#check-it-yourself) says.

```sh
bazel build //vm:vm //fang/whole:whole      # every proof below the theorem, too
fang/whole/mistakes.sh                      # plants 24 mistakes in copies, one at a time; ends with "All mistakes were refused."
fang/whole/recheck.sh                       # Rattle's second, small checker; each theorem has "axioms: none", then "passed"
```

With four jobs at a time the build takes two minutes, if Rattle's logic and library are built already. It
checks everything below the theorem, too, and the crates of this page alone take a few seconds each. The
two scripts take two minutes and half a minute.

`mistakes.sh NAME` plants one mistake alone. The mistakes are in the interpreter, in the tables, in front
of a run and behind it, and in the promises themselves: a theorem that still passed with a promise turned
into nothing would not need it.
