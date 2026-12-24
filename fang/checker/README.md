# Fang's checker

> **What is proved:** if the two functions of this crate accept the machine code of a Solana program,
> then every run of this machine code does what the sBPF specification says, from the call by Rust to
> the return to Rust. What the run changes in the stack and the heap lies in a part of them that its
> state block names.
>
> **What is supposed:** that Rust puts the code and the memory of the program in their places, and that
> the four functions in Rust which the machine code calls keep their contracts.
> [What Rust has to do](#what-rust-has-to-do) lists these premises, and
> [What nobody proves](#what-nobody-proves) has the rest. Nobody has proved them.

Fang's compiler writes x86-64 machine code for a Solana program. This crate reads that code next to the
program, before it runs, and accepts it or refuses it. The page [above](../README.md) says what the
proof means, what has to be believed and what it does not cover. This page is for readers of the source.

## Two functions

The engine calls two functions of [`src/door.rt`](src/door.rt). They read rows of numbers with C's
layout.

| | What it reads | What the answer 0 means |
|---|---|---|
| `accepts_shared` | The machine code that all programs share, the places in it, and the list of system calls | This is the code that the proof is about (`SharedRight` and `AroundRight`) |
| `accepts_program` | One program, its machine code, and the tables that the compiler wrote with it | Every run of this machine code is right (`Right`) |

`accepts_program` relies on the answer of `accepts_shared`, and its contract says so:

```rust
pub fn accepts_program<level l>(shared: &Shared, program: &Program, answer: &mut Answer) -> u32
where
    l >= 1,
    logic l,
    requires { SharedRight shared.now × AroundRight shared.now }
    ensures { result ≡ 0 → Accepted shared.now program.now × Right shared.now program.now }
```

Every other answer is a reason to refuse, and `src/door.rt` has their names. Both functions come to an
end and do not panic, for every input that their contracts allow. Nothing is proved about code that they
refuse.

Rattle's own advice is to rely on a library only through a verified program; [`example/`](../example) is
one.

## The theorem

`Right` stands in [`specs/Engine.antt`](specs/Engine.antt). It speaks of every run `e` of the machine
code that was checked:

```
Right s p = (e : Setting) → Of s p e → Loaded e → Whole p e
Whole p e = (place : ℕ → ℕ) (u : State) (cpu : Cpu Real) → Ready p e place u cpu → Run e (Done e u cpu) place cpu
```

It supposes three things:

- **`Of`: the run is one of these rows.** The program, the machine code, the tables and the addresses of
  the handlers are those that the two functions have read. The processor and its memory, the budget, the
  work of the system calls, and the stores at which Rust makes an account longer are open.
- **`Loaded`: the code is in place.** The processor has the instructions of x86-64-v3. The bytes that
  were checked lie at their addresses and may be executed. The budget is below 2^31 units. The machine
  code may write the front of the engine's state block, and it may not write the address of its own
  return. The four system calls that copy, compare and fill memory do what the specification says: Fang
  has machine code of its own for them.
- **`Ready`: Rust calls the code.** It calls the routine `entry` like a function in C, with the state
  block as the argument. This block has the registers, the units and the memory regions of a state `u`
  of the specification, at the first instruction of the program and with no call open.

Then it says: whatever the processor model leaves open, the thread can make every step, and it comes
back to Rust. A thread of this model cannot make a step that reads or writes a byte without the right to
do so. The theorem holds for every choice of these rights that has the parts named below, so also for the
smallest one. On the way it may call four handlers, which are functions in Rust.
[`specs/Run.antt`](specs/Run.antt) says for each of them what holds when it is called and what it has to
do. The run goes on after every answer that these contracts allow. In the end (`Done`) the thread is
back as from a function in C, and Rust finds an outcome that the specification has for `u`. If the
program has ended, this is its result, its units and its memory.

An outcome of the specification means: one instruction after the other as `step` of the specification
says, and system calls as `Does` says, which is open. There is one more way to go on, `Grows`. Where
`step` stops at a store that no region holds, a region may get longer, and then `step` does the same
store. This is how Agave lets the data of an account grow. Which stores these are is open too. With the
system calls of the specification itself, and regions that never get longer, there is exactly one
outcome, the one that the specification computes (`as_specified` and `only_one` in
[`lemmas/WholeOutcome.antt`](lemmas/WholeOutcome.antt)).

All these premises can be met at once: `example` in
[`lemmas/WholeAnswers.antt`](lemmas/WholeAnswers.antt) has a run that meets them and comes back, for
every program that the two functions accept, if its addresses and lengths are of a usual size. It is a
plain run: the tables of the regions are empty in it, so the first region check, call or system call
hands over to Rust, and Rust tells the outcome at once. [`whole/`](../whole/README.md#can-all-of-them-hold-at-once)
has one with full tables.

### What a run leaves behind

A program has to find its stack and its heap all 0. Most programs write little of them, so Fang clears
behind a run only the part that the state block names: the stack up to the end of the deepest frame, and
the heap in front of one limit and behind another. That this is enough is a second theorem, `Keeps` in
[`specs/Used.antt`](specs/Used.antt). It follows from `Right` (`keeps` in
[`lemmas/Used.antt`](lemmas/Used.antt)):

```
Keeps s p = (e : Setting) → Of s p e → Loaded e → Noting e → (place : ℕ → ℕ) (u : State) (cpu : Cpu Real)
          → Ready p e place u cpu → Run e (λ new after. Done e u cpu new after × Within e.map after.bytes) place cpu
```

`Within` says: every byte of the stack and of the heap that is not as the run has found it lies in the
part that the state block names. It holds at the call, by a clause of `Ready`, and the theorem says that
it holds at the return. Neither theorem asks what the run has found: the machine code does what the
specification says for the bytes that are there, whatever they are.

The handlers write to stack and heap too. When one of them lets the program go on, its contract has the
same clause. When it ends the run, `Noting` asks that it has noted what it has written itself. If the run
has found zeros (`FoundZero`) and 0 is then written to the named part, both are all 0 again (`cleared`),
and the next program finds zeros too.

The lists in the state block are in order behind every run, whatever the code has noted in them, so the
block can serve the next program (`in_order` in [`lemmas/Order.antt`](lemmas/Order.antt)).

Whoever wants to judge the statements reads `Engine.antt` first, then `Run.antt`, `Door.antt`,
`Theorem.antt` and `Used.antt`. They have about 1,500 lines, and no proofs.

## What Rust has to do

These are all premises of the theorem about Rust, and the function of the engine that keeps each of them.
What the model of the processor supposes stands under [What nobody proves](#what-nobody-proves). No
theorem speaks of these functions of the engine. They stand in `jit/g2.rs` of the engine's `sbpf-ceil`,
or in the file that is named.

Two engines call this checker. The table is about the one in [`../engine`](../engine), in which all of
this is Rust. In the newer one, in [`../library`](../library), functions with proofs do a large part of
it: those of [`entry/`](../entry) write the state block in front of a run, and the interpreter in
[`steps/`](../steps) does the instructions that the slow path has to do.
[`whole/`](../whole/README.md#the-twelve-promises) says what is left for Rust there.

**The run is one of the rows** (`Of`)

| Clause | In plain words | In the engine |
|---|---|---|
| `program_is`, `text_is`, `tables_are` | The code runs with the program, the bytes and the tables that the checker has read | `make` writes them once. `run`, the handlers and the machine code read these same rows |
| `entry_is`, `sysr_is`, `handlers_are` | Rust calls the routine `entry` of the shared part that was checked, and the handlers are the functions whose addresses it has | `shared` in `g2/common.rs` |
| `from_zero` | All places are addresses | (a choice of the statement) |
| `found` (in `Map`) | The bytes that lie in the stack and the heap when the run begins | (a choice of the statement: a name for them, nothing is asked of Rust) |

**When Rust loads the code** (`Loaded`)

| Clause | In plain words | In the engine |
|---|---|---|
| `version` | The processor has the instructions of x86-64-v3, and the system has turned them on | `processor` asks for all of them before any code is made |
| `code`, `shared` | The bytes that were checked lie at their addresses, and may be executed | The checker reads them where they run. `freeze` in `prof.rs` takes the right to write away from their pages before the first run |
| `budget_small` | The budget is below 2^31 units | `run` leaves a larger one to the interpreter |
| `deep` | The 8 KB of stack below the call do not begin below address 0 | (true for every stack of a thread) |
| `front_open`, `words_open` | The machine code may write the first five words of the state block and its words 0 to 17 | `fresh`: the block is a mapping that can be read and written |
| `way_back` | The address of the return can be read and lies below 2^47. The machine code has no right to write there, so no region that the program may write lies there | The regions are the bytes of the program, its stack, its heap, its input and the data of accounts. None of them lies in the stack of the thread |
| `memory_calls` | `Does` allows `sol_memcpy_`, `sol_memmove_`, `sol_memcmp_` and `sol_memset_` to do what the specification says, for its price: Fang's own routines do that | `run` leaves a program with another price to the interpreter |

**When Rust calls the code** (`Ready`)

| Clause | In plain words | In the engine |
|---|---|---|
| `at`, `block_is`, `stack_is`, `way_low` | This is the call of a function in C with the state block as its argument, and it returns to an address below 2^47 | the call in `run`, made by Rust's compiler |
| `begins` | The program starts at the instruction that the loader has named | `make` hands the loader's entry to the checker |
| `eleven`, `registers` | Words 0 to 9 of the state block hold r0 to r9 | `run` |
| `tenth`, `frame`, `no_calls` | r10 is at the end of the first stack frame, word 10 has it as an address of the process, and no call is open | `run` leaves a program with another r10 to the interpreter |
| `units` | Word 11 holds the units that are left | `run` |
| `first`, `functions` | Word 29 has the address of the code for the first instruction, and calls through a register use the table that was checked | `run` |
| `frame_open`, `heap_open` | The part of stack and heap that the state block names has the first frame, and the heap up to `heap_end`: there the code writes without a look at the tables | `run` |
| `world` | See below | `build` |
| `notes` | What Rust knows of the run fits its state: the regions, the log, and that no outcome is told yet | the `EbpfVm` of the run |
| `small` | A byte is a number below 256 | (a choice of the statement) |
| `lasts`, `distinct` (in `Notes`) | Rust keeps what it knows of the run where the machine code has no right to write, and sees from it whether an outcome is told | the `EbpfVm` and the log lie outside of the state block. The log must not lie where a region that the program may write has been earlier in the same run. Agave does not promise that |
| `fair` (in `Setting`) | A system call that comes back has changed nothing but r0, the memory, the log and the units, and has given no units back | the interface of Agave's system calls: they do not see the registers of the program |

`world` is the longest clause (`World` in [`specs/Theorem.antt`](specs/Theorem.antt)). It says of the
memory:

- Each region of the program lies at one place of the process, with the bytes of `u`. It can be read,
  and lies below address 2^47. Regions lie apart from each other, from the state block, and from the 8
  KB of stack that the machine code uses. An address of the program belongs to one region at most.
- Three regions are always there: a stack of 64 frames and a heap of at least 32 KB, which the program
  may write, and its own read-only bytes, which it may not.
- The tables in the state block are right. Every row that they lead to has the start and the place of a
  region, and limits that are not larger than its length; or it fits no address.
- So are the words of the state block that the code uses: where the stack, the heap, the program, its
  machine code and the table for calls through a register lie, and how deep the stack has been and may
  be.
- The tables allow a store only to a region that the program may write, and only at a place that the
  machine code has the right to write. A region that is shared with others stays closed until the
  handler for the first write has given it such a place.
- Of the stack and the heap they allow stores only to the part that the state block names, and every byte
  outside of this part is as the run has found it (`clean`). The heap is as long as Rust takes it to be
  when it clears it.
- The machine code may read the state block and the 8 KB of stack, and write its own parts of them. It
  may not write to the code, nor to the table for calls through a register.

`build` makes these tables from Agave's list of regions, and `run` writes the other words. A list of
regions that does not look like this goes to the interpreter.

**When the code calls a handler** ([`specs/Run.antt`](specs/Run.antt))

All four return like functions in C: they keep the registers that such a function has to keep, and the
stack of their callers. They also leave alone what `entry` has saved in the state block. If the program
goes on behind a handler, what Rust knows of the run fits the new state. Else an outcome is told: one
that the specification has for this run, or that the units are used up. For a system call and the slow
path, an answer other than 0 says that the run is over. In both cases the state block names all that the
handler has written to the stack and the heap (`clean`, `Noting`).

**The engine in [`../engine`](../engine) does not keep this last clause.** Behind a system call and behind
the interpreter it notes these bytes in Agave's memory mapping and not in the state block. At the end it
clears what one of the two names. Its results are right in all tests, but the theorems on this page do
not cover it to the letter. The first published version of the checker, at commit `5407868`, had a theorem
without this clause. The engine in [`../library`](../library) keeps the clause.

| Handler | What it has to do | In the engine |
|---|---|---|
| system call (`Answers`, `Refuses`) | What `Does` says for this call. If the program goes on: the units have lasted, words 0 to 5, word 11 and the tables of the regions are right again, and the stack of the program lies where it was | `g2_sys` |
| slow path (`GoesOn`, `Refuses`) | Run the program from the given instruction to one where the code can be entered: at least one instruction, within the budget, and to the same depth of calls. Registers, units and tables are right again, and the state block says where the code goes on | `g2_slow` |
| end of the run (`Over`) | Run the program from the given instruction to its end, and tell the outcome | `g2_finish` |
| first write (`Opens`) | Say no with 0, or give the region a place of its own with the same bytes, which may be written, and answer with the distance to it. Every distance that the code has noted for the region leads to the new place. Nothing else changes that the code knows | `g2_first` |

These premises were tested, with a copy of the engine that looks at the clauses while programs run: when
the code is called, and when a handler is called and comes back. There were 2.5 million runs of random
programs, and 23,569 runs of programs in 16 mainnet blocks. For the clauses about stack and heap there
were 375,838 runs of random programs and the same 16 blocks, with handlers that name what they have
written. No clause was broken. The test found one thing that the specification does not have, the store
that makes an account longer, and the theorem has it as `Grows`. Every clause also noticed the mistakes
that were planted for it. The engine in [`../library`](../library) had
[a test of its own](../whole/README.md#the-twelve-promises).

## What nobody proves

- **What the checker is told.** That the engine hands over the program that will run, that it runs no
  code without two answers of 0, that nobody changes the rows during the check or after it, and that
  Rust and Rattle mean the same layout. A wrong row makes the checker refuse, or it is a mere hint. But
  the checker cannot know which functions lie at the addresses of the four handlers and of the system
  calls. It also takes the list of system calls as it is. This list says which calls there are, and the
  specification in the theorem uses the same one, so a wrong name in it is accepted if the program does
  not use it.
- **The clearing itself.** The theorem says which part of stack and heap has to be cleared behind a run
  (`Cleared`), and that nothing else needs it. The function `clear` of [`entry/`](../entry) does it and has
  a proof, but Rust has to call it with the right memory. In [`../engine`](../engine) the clearing is Rust.
- **The program itself.** Its instructions, constants, functions and entry are what Agave's loader has
  made of a file. The theorem speaks of this program and not of the file.
- **The machine code of this checker.** The proof is about its source. Rattle's compiler, the linker and
  the calling convention between Rust and Rattle are trusted.
- **How long a check takes.** It is proved that it ends. If the system refuses memory during a check,
  the answer is 4, or the process ends. It never answers 0 then.
- **The processor** as Rattle's model has it. The theorem speaks of a thread that runs alone: nobody else
  changes the code, the tables or the memory of the program while the machine code runs. The direction
  flag is clear, no debugger steps through the code, and the settings for floating-point numbers and for
  protection keys are the usual ones. The model knows neither time nor caches. Two of its conditions do
  not hold for real threads, to the letter. No byte has two addresses in the model. But wherever memory
  has only been read, as in parts of the tables, Linux shows one and the same page of zeros. Such a page
  gets memory of its own before the first write, so no store changes two places. And the model has only
  threads without a thread segment. Real threads have one (their `fs.base` is not 0). The code does not
  use it, and all proofs of the checker also pass when this condition is taken out of the model.

[What has to be believed](../README.md#what-has-to-be-believed) on the page above has the rest: the
specification, and Rattle.

## Changed machine code

A proof says nothing about code that is refused, so we also tried the compiled checker on wrong code. In
2,820 copies of the code and the tables of 282 mainnet programs, one byte or one number was changed. The
checker refused 2,807. We looked at the other 13, and all of them are still right: seven change a guess
that the code checks afterwards, four change a constant that is overwritten before anybody reads it, and
two change the row of an `exit` into that of another `exit`.

In the part that all programs share, every byte was changed once, and every number beside it: 135,876
changes. The checker accepted 23,838 of them. 23,611 are bytes between the routines, which never run.
128 belong to two routines that are looked at only with a program that uses them, and are refused then.
66 lead a jump to a copy of the same two instructions. Four are for checks of 0 bytes, which do not
exist, and two are the places of the two routines. In 27 rows the name of a system call was changed. The
checker has to believe this list, as [What nobody proves](#what-nobody-proves) says.

## The parts

| Part | What is proved | Where |
|---|---|---|
| Bytes | The processor model finds the instruction that the checker has read. The checker encodes it again with the proved encoder of Rattle's compiler and compares the bytes | [`read.rt`](src/read.rt), `Reading.finds` |
| Values | A value in the checker's table is the same number in every run, on both sides | [`terms.rt`](src/terms.rt), `TermsRight.promises` |
| Instructions | What each instruction does: on the processor model, and in the specification | [`host.rt`](src/host.rt), [`guest.rt`](src/guest.rt), `HostSteps.step_goes`, `Guest.guest_right` |
| Loads and stores | The processor reads and writes the bytes that the specification reads and writes | [`memory.rt`](src/memory.rt), `Memory.load_leads`, `MemoryStores.store_reg_leads` |
| Region checks | In front of a load or store, the code finds a region that has all its bytes and allows it, or the code is left | [`checks.rt`](src/checks.rt), [`routines.rt`](src/routines.rt), `RoutinesWhole.routine_right` |
| Jumps and units | Both sides jump in the same way. If the units do not last, the code may be left some instructions behind their end, with a counter below 0. It is left before a division by zero | [`control.rt`](src/control.rt), `Control.jump_ends`, `Control.stop_right` |
| Calls | Calls and returns lead to the right place, up to the right depth | [`calls.rt`](src/calls.rt), [`fronts.rt`](src/fronts.rt), `Calling.by_call`, `Calling.by_exit` |
| Memory calls | The machine code for `memcpy`, `memcmp`, `memset` and `memmove` does what the specification says, or it leaves the work to Rust | [`natives.rt`](src/natives.rt), `Native.natives_run` |
| The ways in and out | What stands between Rust and the code of a program: the entry, the calls of the handlers, the end | [`shared.rt`](src/shared.rt), `SharedRight.right` |
| The whole program | Every way through the code was walked, from every place where it can be entered. No circle goes on without a step of the program | [`check.rt`](src/check.rt), [`along.rt`](src/along.rt), [`walk.rt`](src/walk.rt), `Roots.sound` |
| Tables | The tables are in order, and every place in them lies in the code | [`tests.rt`](src/tests.rt), `Names.accepted` |
| Whole runs | From the parts to `Right` | [`door.rt`](src/door.rt), `WholeRun.whole_run`, `Engine.right_rows` |
| Stack and heap behind a run | From `Right` to `Keeps`: what has changed lies in the part that the state block names | [`specs/Used.antt`](specs/Used.antt), `Used.keeps`, `Used.cleared` |

The `.rt` files are the code of the checker. `Reading.finds` is the theorem `finds` in
`lemmas/Reading.antt`, and so on. No other file of this folder uses `GuestEnds`, `HostSteps`,
`SpecGrows`, `Whole`, `WholeMeets` and `WholeOutcome` in `lemmas/`: they say more about the parts and
about the statement, and `Right` does not need them. A few others, such as `EngineSample` and `Promises`,
are there for the crates that build on this one. The checker has about 5,100 lines of code, its proofs
have about 36,500.

## Check it yourself

```sh
bazel build //fang/checker:checker   # checks every proof in this folder; ends with "Build completed successfully"
fang/checker/mistakes.sh             # plants 28 mistakes in copies, one at a time; ends with "All mistakes were refused."
fang/checker/recheck.sh              # Rattle's second, small checker; each theorem has "axioms: none", then "passed"
```

With four jobs at a time these take half a minute, four minutes and half a minute, if everything below
this folder is built already. [Check it yourself](../README.md#check-it-yourself) on the page above says
what you need first, and which tests belong to it. `mistakes.sh NAME` plants one mistake alone. Some of the
mistakes change the code and its definition in the same way. The code then still does what its
definition says, and only the theorems about the processor and the specification can notice it.
