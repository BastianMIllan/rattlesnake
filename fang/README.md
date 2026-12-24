# Fang: the proof

> **What is proved:** how a program runs. When Fang runs a program itself, every instruction is done by
> machine code that a proved checker has accepted, or by a proved interpreter. Proved functions prepare
> each run, and read its result if the program ends in the machine code; if it ends in the interpreter
> or in a system call, Rust passes the result on. They also name the bytes of the stack and the heap
> that may have changed, and on the usual way into a program a proved function sets these to 0.
>
> **What it rests on:** all this holds if the Rust code around keeps twelve promises. They are tested,
> not proved. [What has to be believed](#what-has-to-be-believed) lists them, and all the rest that
> nobody has proved.

[Fang](../README.md#fang) is an experimental engine for Solana programs: a compiler from sBPF to x86-64
machine code, and new code for the work around the programs. **Fang itself is written in Rust, and most
of it has no proof:** not its compiler, not the part that spreads transactions over the cores, not its
system calls. Written in Rattle, with proofs, are three pieces around the machine code: the checker, an
interpreter, and the functions that work before and behind a run.

There are three versions of the engine, and this page is about the last one:

- The engine of the [first race](../research/block-race), on one core. It ran without the checker.
- The engine with the checker in front, in [`engine/`](engine), and the one for several cores that is
  made from it and raced over an [hour](../research/one-hour). In both, Rust fills the tables of a run,
  and Agave's interpreter does what the machine code leaves over. Their Rust code does not keep the notes
  that this release asks for, about what was written to the stack and the heap. The theorem that fits to
  them is the older one, of the checker at commit `5407868`.
- The engine in [`library/`](library). It calls all proved functions of this folder. It is newer than
  both races. After them it has replayed the raced hour, in turns with the engine that raced and with
  Agave: it needed 80.8 seconds, the engine that raced 87.3, and Agave 4.5.1 with the best setting that we
  have found 594.8 ([Times](library/README.md#times)).

## What the proof says

Take any program, any input, and any budget below 2^31 compute units. Suppose that the checker has
accepted the machine code of the program, that the proved function `prepare` has got the run ready and
has said yes, and that the Rust code around keeps its promises. Then the run comes to an end if every
function in Rust that it calls returns, and its outcome is one that the sBPF specification has for this
program and this input. That means:

1. **Every instruction gives the right result.** When the program ends in its machine code, its result
   and all its memory are those of the specification. The same holds in between, whenever the machine
   code hands over, for example for a system call: the registers, the memory and the call frames are
   the right ones. What the machine code does not do itself is done by the interpreter, and each of its
   steps is a step of the specification.
2. **No load or store reaches memory that the program is not allowed to touch.** The machine code reads
   and writes the memory regions of the program, and the tables and the stack that the engine gives it,
   and nothing else. It writes to a region only if the program may write there. If an account gets
   longer during a run, Agave may move its bytes. For the rest of this run the theorem does not say
   that the code leaves the old place alone. Fang's own routines for copying, filling and comparing
   memory are part of this machine code, and of the proof. All other system calls are Rust code and
   have no proof.
3. **Compute units are counted correctly, and a program stops when they run out.** A program that ends
   has used exactly the units that the specification counts. A program that needs more than its budget
   fails, as in the specification.
4. **Errors happen exactly where they should.** The machine code never gets past an instruction that
   fails in the specification. It hands over there, in the state that the specification has at this
   point, and the interpreter finds the error that the specification has. Only when the units run out,
   the machine code may be left some instructions later. The run still fails then, with the right
   error.
5. **It is known what a run leaves behind.** A program has to find its stack and its heap all 0, and
   the same memory serves one program after the other. At the end of a run the proved function `outcome`
   names a part of the stack and a part of the heap. Every byte outside of these parts is as it was when
   the run began. The proved function `clear` writes 0 to the named parts. So the next program finds
   zeros if this one has found zeros.
6. **The tables are in order again.** The machine code finds memory through tables that it changes
   itself. However a run has ended, the tables are fit for the next one.

The memory at the end is part of the theorem when the program ends in its machine code. If the units run
out there, the theorem speaks of the error and of the log, and not of the memory: Agave throws away what
a failed transaction has written. If a run ends in the interpreter or in a system call, the theorem
speaks of what Rust has written down about this end. That Rust writes down what the interpreter or the
system call has said is part of the promises 10 to 12 below.

The specification is [`vm/specs/Spec.antt`](../vm/specs/Spec.antt), the one that the interpreter `run` in
this repository is proved against. For the processor the proof uses Rattle's model of x86-64, at the
level of single bytes of machine code.

The exact statement is `whole_engine` in [`whole/lemmas/Whole.antt`](whole/lemmas/Whole.antt), and
`called_engine` in [`whole/lemmas/Called.antt`](whole/lemmas/Called.antt) says the same in the words of
the functions that the engine calls. [`whole/`](whole) explains both.

## What has to be believed

This list is meant to be complete. Nobody has proved these things. They were read and tested, or they are trusted.

### Twelve promises of the Rust code

The theorem has them as premises, `Promises` in [`whole/specs/Statement.antt`](whole/specs/Statement.antt).
They are about Fang's own Rust code and about Agave's. In plain words, with their names there:

When a program is loaded:

1. **The code that was checked is the code that runs** (`loaded`). Its bytes lie at the addresses that
   the checker was told, and nobody changes them. The processor has the instructions of x86-64-v3. The
   code may write to the front of the engine's state block, but not to the address of its own return.
   The four system calls that copy, compare and fill memory do in Agave what the specification says,
   because Fang does them in machine code.
2. **A system call changes only what it may** (`fair`): r0, the memory of the program, the log and the
   units.

When the machine code is called:

3. **It is called like a function in C** (`called`), with the engine's state block as its argument.
4. **What `prepare` has written still lies there** (`still_there`), and so does the table for calls
   through a register.
5. **The list of regions is the memory of the program** (`regions`). `prepare` was told where each
   region of Agave's memory mapping lies, how long it is, and whether the program may write there.
6. **Every byte has one owner** (`apart`). The regions, the state block and the stack of the thread do
   not meet.
7. **The process has the rights that it needs** (`rights`). It may read and write these parts, and
   nobody may write the code and its tables.
8. **The engine keeps its notes out of reach** (`knows`). It knows which regions there are, where they
   lie, what the log has so far, and whether an outcome is told. All this lies where the machine code
   may not write.

When the machine code calls a function in Rust:

9. **A store that the tables do not allow** (`first`). Rust opens more of the heap, or gives a shared
   account a copy of its own with the same bytes, or leaves the store to the interpreter.
10. **A system call** (`system`). Rust calls the function that belongs to it. Then it tells the tables
    where this function has written and which regions it has changed. If the system call ends the run,
    Rust passes the outcome on.
11. **An instruction that the machine code leaves over** (`slow`). Rust calls the interpreter until the
    machine code can go on or the program has ended. On the way it makes the system calls, and gets a
    place for each store that the interpreter leaves to it. It tells the tables what was written. If
    the program has ended, Rust passes the outcome on.
12. **The rest of a program** (`finish`). The same, always up to the end.

[`whole/`](whole/README.md#the-twelve-promises) has a table with the Rust code that keeps each promise,
and with what has tested it.

### Around the promises

- **That these functions in Rust return at all.** The theorem says what holds when they do.
- **That Rust does what the answers say.** It runs machine code only after two answers of 0 by the
  checker and a yes of `prepare`. It gives the checker, `prepare` and the interpreter one and the same
  program, as Agave's loader has read it, and nobody changes that afterwards. It says which system calls
  there are, and which function does the work of each: the checker takes this list as it is. And the four
  functions in Rust that the machine code calls lie where the checker was told.
- **The state block.** A new one is memory that is all 0. Only the proved functions and the machine code
  write into its tables, also between two runs.
- **That the result goes on unchanged**, from `outcome` or from the notes of the engine to Agave.
- **Clearing.** `clear` gets the stack and the heap of this run, it is told of all that `outcome` has
  named, and nobody writes there between two programs.
- **An account that gets longer.** Agave allows a store right behind the end of an account's data, and
  makes the account longer. The specification alone stops there with an error. The theorem allows both:
  the error, or a longer region and then the same store. Rust decides which of the two it is, and that
  it decides as Agave does is not proved.
- **A copy that Agave refuses.** When a program writes to a shared account for the first time, Agave
  copies the account. Its code says that this cannot fail. If it did, the run would end with an error
  for which the theorem has no place.
- **What Rust and Rattle hand to each other.** The layout is written down twice, in both languages. The
  addresses and the lengths have to be right, and nobody else may write there during a call.
- **The way from the sources to the program:** Rattle's compiler, which says of a library that is
  compiled like this one that no theorem covers its machine code; the small file that gives the
  functions their C names; Rattle's linker, which puts them into the program; the calling convention
  between Rust and Rattle; and Rust's own compiler.
- **The processor** as Rattle's model has it. A run has its memory for itself: no other thread changes
  it, and no byte has two addresses. The direction flag is clear, no debugger steps through the code, and
  the settings for floating-point numbers and protection keys are the usual ones. The model knows neither
  time nor caches nor speculation. In two points it is not to the letter what a real thread has: the page
  of zeros that Linux shows wherever memory has only been read, and `fs.base`.
  [What nobody proves](checker/README.md#what-nobody-proves) says why the proof stands there, too.
- **The specification.** It is [tested against Agave](../README.md#tested-against-agave) 4.5.1, the
  version that Fang is made from.
- **Rattle:** its front end and its proof checker. See [What is trusted](../README.md#what-is-trusted).

## What Fang does not run itself

These go to Agave's own compiler or to Agave's interpreter, and nothing on this page speaks of them:

- Programs of other versions of sBPF than 0 and 3, programs of the first loader, and programs whose
  machine code the checker refuses.
- Programs that are new or do little. The machine code is made beside the replay. Until it is there and
  accepted, Agave's engine runs the program.
- A few programs that Fang's compiler leaves alone, for example one that begins in the middle of an
  instruction, and any program for which there is no more room for machine code.
- Every program, if the processor lacks an instruction of x86-64-v3, or if frames, gaps between them or
  the depth of calls are not those of mainnet.
- Runs with 2^31 units or more, with another price for the memory calls than mainnet's, or with more
  than 612 regions of input; runs that `prepare` refuses, for example for a heap below 32 KB; and runs
  that come while a second version of the machine code is being made.

Fang's machine code runs only with settings that turn it on. [`library/`](library/README.md#replay-blocks)
has them. Without them the program is Agave's engine. A few settings for tests and measurements break
promises on purpose; they are named there, too.

## What the proof does not cover

- Signature checks, the loading of accounts, what system calls do, and the scheduler. Much of Fang's
  speed comes from this work, and it has tests and no proof. When one program calls another, the call
  itself is a system call. The program that is called has a run of its own, and the proof covers it like
  any other.
- What lies in memory after a run that has failed. The proof says which error it is.
- Runs that Fang breaks off. If it sees that nobody will use a result any more, the run ends at its next
  system call and says that the units are used up, though some are left. Its result is thrown away.
- Clearing on the less usual ways into a program, by Rust code. The usual one is that of the loaders v2
  and v3 with the settings of the race.
- That the engine always goes on. If the system refuses memory, or if the answers of the proved functions
  do not fit to what Rust knows, it ends the process.
- That the checker accepts every right code. It accepts what this compiler writes. If it refuses
  something, Agave's own compiler runs the program. That is slower.
- The runs of the two races. The first one ran without the checker, the hour with the checker alone.
  There it was asked 884 to 887 times about the code of a program, in the runs that count, and it
  accepted all of it.

## How it works

We did not prove the compiler. It has a few thousand lines of Rust, and it changes whenever somebody
finds a way to make programs faster. Instead, the checker looks at what the compiler has written, for
every program and before the code is used. Machine code that the checker refuses is never run. So a
mistake in what the compiler writes can cost speed, but it cannot lead to a wrong result, if
[what has to be believed](#what-has-to-be-believed) holds.

The checker goes through both codes side by side, block by block, with values instead of numbers. A
value is an entry in a table, such as "value 5 plus value 7". When a piece of the program is done, both
sides must have the same values in the same places. The proof shows for each step that this is enough:
for every instruction of the machine code against the model of the processor, and for every instruction
of the program against the specification.

This is the way of one run:

| Step | Who does it | Proof |
|---|---|---|
| The machine code is compiled, once for each program | Fang's compiler, Rust | None. The next step reads what it has written |
| It is checked, once | [`checker/`](checker) | Yes |
| The regions of memory are listed | Rust, from Agave's mapping | None: promises 5 to 7 |
| Tables, registers, units and limits are written | `prepare` in [`entry/`](entry) and [`tables/`](tables) | Yes |
| The program runs | The checked machine code | Yes |
| ... a system call | Agave's or Fang's function, Rust | None: promise 10. The tables: yes |
| ... the first store to a shared account | Rust copies the account | None: promise 9. The tables: yes |
| ... an instruction that the code leaves over | The interpreter in [`steps/`](steps), called by Rust | Yes. That Rust calls it as it should: promises 11 and 12 |
| Result, units and changed bytes are read | `outcome` in [`entry/`](entry) | Yes |
| Stack and heap are cleared | `clear` in [`entry/`](entry) | Yes, for the bytes that Rust gives it |

The checker has about 5,100 lines of code, and its proofs have about 36,500. The parts around it
together have about 1,900 lines of code, 1,500 of definitions and 11,000 of proofs. The build checks all
of them.

[`example/`](example) is a small program that shows the checker at work: it gives it the machine code of
three real programs, and you can change any byte of that code and ask again. Its function `check` has a
proof: if it says yes, the theorem about the machine code holds. This is what Rattle advises for the use
of a proved library: a verified program around it.

## What was tested

These are tests of the engine in [`library/`](library), as a whole and with the Rust code around the
proofs. They ran before the engine changed the vote accounts of a block with all threads.
[Its page](library/README.md#tests) has the tests since then. A test shows that nothing was found, and not
that nothing is there.

| What | Compared with | How much | Found |
|---|---|---|---|
| One hour of mainnet, the 16,384 slots after 484198446 | The bank hash of every block and the recorded result of every transaction | 4,630,946 transactions. Fang's machine code did 99.1 % of the work, in compute units. The checker accepted all 805 codes | No difference |
| Shorter pieces of mainnet, many of them with settings that send far more work through the interpreter and the tables | The same | 89 replays, 5,691 blocks | No difference |
| Blocks that we made up | Agave | 120 replays, 763,204 transactions | No difference |
| Random programs, a part of them written to attack the places where one part hands over to the next | Agave's interpreter: result, units, memory, accounts, system calls | 165.7 million runs | No difference |
| Pairs of programs that get the same memory, one after the other | Agave | 14.4 million pairs | No difference, and no byte of the first program left for the second |
| The twelve promises, clause by clause, wherever the machine code hands over | The premises of the theorem | 3.1 million runs. 133 of 134 clauses came up | No clause was broken |
| Mistakes that we planted in the Rust code | The tests above | 82 mistakes, of which 80 change something | All 80 were noticed |

The tests have limits, too. Agave is the measure, so a mistake that both engines share does not show. All
of them ran on one kind of processor, with up to nine threads that run programs. No tool watched every
single access to memory. And at least 111 million of the random runs were done by Fang itself; the others
were left to Agave's engine, as [above](#what-fang-does-not-run-itself), or were not counted.

We changed the machine code of three mainnet programs, one byte at a time, and asked the checker about
[every other value of every byte](example/README.md#every-byte-every-value). Of 112,469,025 changed versions
it refused 111,413,176 and accepted 1,055,849. Of 3,440,517
[larger changes](example/README.md#larger-changes) it accepted 12,973. For each accepted one a script found a
reason why it does no harm. The script tries random numbers. That is a test, too, and no proof.

[`checker/`](checker/README.md) has the tests of the checker alone, and
[`whole/`](whole/README.md#can-all-of-them-hold-at-once) has a proof that the promises do not contradict
each other.

## Real programs

These numbers were measured with the first published version of the checker:

| | |
|---|---:|
| Different mainnet programs in these blocks | 630 |
| Fang writes machine code for | 622 |
| The checker accepts | 622 |
| Their size | 49.2 million sBPF instructions, 559 MB of machine code |
| Time to check a program | 8 ms in the middle, 273 ms at most |

These are all programs of the 16 blocks that Fang was tuned on, the 128 blocks of the first race and the
64 blocks before them. Fang writes code for versions 0 and 3 of sBPF. The other 8 programs are of version
2 and run on Agave's compiler. The time is processor time on one core of an AMD Ryzen 9 7950X3D, for each
program the median of four runs, with other work on the machine. A program is checked once, when it is
compiled.

## What it costs

- **The checker.** On the 128 blocks of the first race the engine in [`engine/`](engine) was as fast with
  the checker as without it: 4.27 times as fast as Agave (95 % interval 4.11 to 4.45), and 4.25 times with
  the checker turned off (4.09 to 4.40). Programs are compiled and checked before the clock starts. This
  took 1.5 seconds, and 0.4 without the checker
  ([5 rounds](../research/block-race/results/after-the-race/with-checker.txt)).
- **The functions around a run, and the interpreter.** Before the engine in [`library/`](library) changed
  the vote accounts with all threads, it needed 0.57 % more instructions for the same blocks than the same
  engine with Rust code in their place. In nine rounds over 1,000 slots with eight threads it took 1.1 %
  longer. With 96 % confidence the truth lies between 4.4 % longer and 0.3 % shorter. As it is now, it
  needs 0.55 % more instructions on one core. Over the raced hour, with ten threads and in three rounds, it
  took 80.3 seconds with these functions and 79.9 without, and within the rounds 0.97 to 1.01 times as
  long. So these rounds show no difference ([Times](library/README.md#times)).

## The parts

| Folder | |
|---|---|
| [`checker/`](checker) | The checker, its theorem and its proofs |
| [`entry/`](entry), [`tables/`](tables) | Before a run and behind it: registers, units, limits, the tables of the memory regions, the result, and the clearing |
| [`steps/`](steps) | The interpreter behind the machine code |
| [`handlers/`](handlers) | What Rust has to do between two calls of this interpreter, and the proof that it is enough. No code |
| [`whole/`](whole) | The theorem about whole runs, and the twelve promises. No code |
| [`library/`](library) | The engine with all of it: how to build it, and how to replay blocks with it. No proofs |
| [`engine/`](engine) | The older engine, with the checker alone. It shows what happens to planted mistakes |
| [`example/`](example) | A small program that gives real machine code to the checker |
| [`memory/`](memory) | The first piece that we published: a theorem about the memory check alone, for any code that has such a check. The checker has its own, more general one |

## Check it yourself

Clone Rattle next to this repository and build its compiler, as step 1 of
[Building](../README.md#building) says. This is the long part: four to six hours on 12 cores with 32 GB
of memory, according to Rattle's README. Then, in this repository:

```sh
bazel build //vm:vm //fang/...
bazel test $(bazel query 'kind(theorem_test, siblings(deps(//fang/...)))')
fang/memory/mistakes.sh && fang/memory/recheck.sh
fang/checker/mistakes.sh && fang/checker/recheck.sh
fang/whole/mistakes.sh && fang/whole/recheck.sh
```

1. The build checks every proof in this folder, in `vm/`, and in Rattle's logic and library. It ends
   with `INFO: Build completed successfully`.
2. The tests are for the parts of Rattle's compiler that these proofs use, among them the encoder. When
   Rattle builds a library, it checks only the lemmas of such parts. It leaves the proofs of their
   functions to these tests, and to the build of a whole program like the one in `example/`. They end
   with `Executed 18 out of 18 tests: 18 tests pass.`
3. `mistakes.sh` plants mistakes in copies of its folder, 10 for the memory check, 28 for the checker,
   and 24 for the parts around it. Each one has to be refused, and the script ends with
   `All mistakes were refused.`
4. `recheck.sh` gives the finished proofs to Rattle's second, small checker. It ends with `passed`, and
   each theorem has `axioms: none`.

With four jobs at a time on an AMD Ryzen 9 7950X3D, and with other work on the machine:

| | Time |
|---|---|
| The build, when Rattle's logic and library are proved already | Two minutes |
| The first build, which also proves Rattle's logic and library | About ten minutes, with six jobs. We measured its parts, not the whole |
| The tests | A few seconds |
| `mistakes.sh` of `memory`, `checker` and `whole` | Half a minute, four minutes, two minutes |
| `recheck.sh` of `memory`, `checker` and `whole` | 7, 24 and 27 seconds |

The first run of a `recheck.sh` also builds Rattle's second checker, which takes one minute. The largest
step for a crate of this repository needs 2.1 GB of memory. The largest one for Rattle's library needs
8 GB, according to Rattle. The build leaves about 10 GB on the disk. The page of each folder says how to
check it alone.
