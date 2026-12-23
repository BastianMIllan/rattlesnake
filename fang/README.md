# Fang: the proof

> **What is proved:** the machine code. Fang writes x86-64 machine code for a Solana program, and a
> checker reads this code next to the program before it runs. The checker is proved: machine code that
> it accepts does what the sBPF specification says, in every run, as long as the Rust code around it
> keeps its part. In 208 blocks of mainnet Fang writes code for 622 programs, and the checker accepts
> the machine code of every one.
>
> **What is not proved:** the Rust code around the machine code, such as system calls, signature checks
> and the loading of accounts. [What the proof rests on](#what-the-proof-rests-on) and
> [What it does not cover](#what-it-does-not-cover) have the complete lists.

[Fang](../README.md#fang) is an experimental engine for Solana programs: a compiler from sBPF to x86-64
machine code, and new code for the work around the programs.
[`research/block-race`](../research/block-race) has the version that raced against Agave on 128 mainnet
blocks. The version that calls the checker is newer. It is in [`engine/`](engine). A third one, for
several cores, calls it, too, and raced over an hour: [`research/one-hour`](../research/one-hour).

## What the proof says

Take any program, any input and any budget below 2^31 compute units. Suppose that the checker has
accepted the machine code of the program, and that the Rust code around it keeps its part. Then the run
comes to an end, and its outcome is one that the sBPF specification has for this program. That means:

1. **Every instruction gives the right result.** When the program ends, its result and all its memory
   are those of the specification. The same holds in between, whenever the machine code hands over to
   Rust, for example for a system call: the registers that Rust reads, the memory and the call frames
   are the right ones.
2. **No load or store reaches memory that the program is not allowed to touch.** The machine code reads
   and writes the memory regions of the program, and the tables and the stack that the engine gives it,
   and nothing else. It writes to a region only if the program may write there. Fang's own routines for
   copying, filling and comparing memory are part of this machine code, and of the proof. All other
   system calls are Rust code and have no proof.
3. **Compute units are counted correctly, and a program stops when they run out.** A program that ends
   has used exactly the units that the specification counts. A program that needs more than its budget
   fails, as in the specification.
4. **Errors happen exactly where they should.** The machine code never gets past an instruction that
   fails in the specification. It hands over to Rust there, in the state that the specification has at
   this point. Only when the units run out, the machine code may be left some instructions later. The
   run still fails then, with the error that the specification has.

The specification is [`vm/specs/Spec.antt`](../vm/specs/Spec.antt), about 900 lines, the one that the
interpreter in this repository is proved against. For the processor the proof uses Rattle's model of
x86-64, at the level of single bytes of machine code.

The exact statement is `Right` in [`checker/specs/Engine.antt`](checker/specs/Engine.antt). It speaks
about the very numbers that the engine hands over: bytes of machine code, addresses and tables. The page
of the [checker](checker) explains it.

## How it works

We did not prove the compiler. It has a few thousand lines of Rust, and it changes whenever somebody
finds a way to make programs faster. Instead, the checker looks at what the compiler has written, for
every program and before the code is used. Machine code that the checker refuses is never run; such a
program runs on Agave's own compiler. So a mistake in what the compiler writes can cost speed, but it
cannot lead to a wrong result, if [what the proof rests on](#what-the-proof-rests-on) holds.

The checker goes through both codes side by side, block by block, with values instead of numbers. A
value is an entry in a table, such as "value 5 plus value 7". When a piece of the program is done, both
sides must have the same values in the same places. The proof shows for each step that this is enough:
for every instruction of the machine code against the model of the processor, and for every instruction
of the program against the specification.

The checker is written in Rattle, like the interpreter, so its code carries the proofs. It has about
5,100 lines of code, and its proofs have about 32,300. The build checks all of them.

[`example/`](example) is a small program that shows the checker at work: it gives it the machine code of
three real programs, and you can change any byte of that code and ask again. Its function `check` has a
proof: if it says yes, the theorem holds for this machine code. This is what Rattle advises for the use
of a proved library: a verified program around it.

## Real programs

| | |
|---|---:|
| Different mainnet programs in these blocks | 630 |
| Fang writes machine code for | 622 |
| The checker accepts | 622 |
| Their size | 49.2 million sBPF instructions, 559 MB of machine code |
| Time to check a program | 8 ms in the middle, 273 ms at most |

These are all programs of the 16 blocks that Fang was tuned on, the 128 blocks of the race and the 64
blocks before them. Fang writes code for versions 0 and 3 of sBPF. The other 8 programs are of version 2
and run on Agave's compiler. The time is processor time on one core of an AMD Ryzen 9 7950X3D, for each
program the median of four runs, with other work on the machine. A program is checked once, when it is
compiled.

With this checker in front, a newer version of the engine was as fast on the 128 blocks of the race as
without it: 4.27 times as fast as Agave with the checker (95 % interval 4.11 to 4.45), 4.25 times with
the checker turned off (4.09 to 4.40). Programs are compiled and checked before the clock starts. This
took 1.5 seconds, and 0.4 without the checker
([5 rounds](../research/block-race/results/after-the-race/with-checker.txt)). Every result that we
compared was that of the chain. This version of the engine is in
[`engine/`](engine), with a command that shows it refusing a mistake.

## What the proof rests on

The proof says what happens if these hold. They are tested or trusted, not proved:

- **Four functions in Rust** that the machine code calls: one does a system call, one gets a region
  ready for the first write, and two hand over to Agave's interpreter. What they have to do is written
  down in [`checker/specs/Run.antt`](checker/specs/Run.antt).
- **An account that gets longer.** Agave allows a store right behind the end of an account's data, and
  makes the account longer. The specification alone stops there with an error. The theorem allows both:
  the error, or a longer region and then the same store. Rust decides which of the two it is, and that
  it decides as Agave does is not proved.
- **The Rust code that calls the machine code.** It loads the bytes that were checked at the address
  that was checked, sets the registers and the memory regions of the program, and calls the code like a
  function in C (`Loaded` and `Ready` in [`Engine.antt`](checker/specs/Engine.antt)).
- **The Rust code that calls the checker.** It belongs to the newer version of the engine, in
  [`engine/`](engine). It hands over the routines that all programs share, and then each program as
  Agave's loader has read it, with its machine code and the tables of the compiler. It also says which
  system calls there are, and which function does the work of each: the checker takes this list as it
  is. It uses the machine code only if both answers are 0, and nobody changes the code or these tables
  afterwards. The layout of what is handed over is written down twice, in Rust and in Rattle.
- **The way from the checker's source to its machine code:** Rattle's compiler, the linker, and the
  calling convention between Rust and Rattle.
- **The specification.** It is [tested against Agave](../README.md#tested-against-agave) 4.5.1, the
  version that Fang is made from, on millions of runs.
- **Rattle:** its front end, its proof checker, and its model of the processor. See
  [What is trusted](../README.md#what-is-trusted).

## What it does not cover

- Signature checks, the loading of accounts, and what system calls do, calls from one program to another
  included. Much of Fang's speed comes from this work, and it has tests and no proof.
- That a program starts with zeros in its stack and its heap, as it should. The proof is about the
  memory that is there when the run begins, whatever it is. Fang uses the same memory again for the next
  program, and clears the part that its records show as used. The checker also tests that the machine
  code keeps these records, but the theorem does not speak about them.
- What lies in memory after a run that has failed. The proof says which error it is. Agave throws away
  what a failed transaction has written.
- What the processor model leaves out: time, caches and speculation, other threads that change the same
  memory during a run, memory that has two addresses, and threads whose `fs.base` is not 0. The code that
  Fang writes for programs does not use `fs`, and all proofs of the checker also pass if the model does
  not ask for `fs.base` to be 0.
- That the checker always gives an answer. If the system refuses it memory, the process can end.
- That the checker accepts every right code. It accepts what this compiler writes today. If it refuses
  something, Agave's own compiler runs the program. That is slower, and this proof does not speak of it.
- The engine of the [first race](../research/block-race), on one core. It ran before the checker was
  finished, and its compiler has been changed since then. The theorem says nothing about its runs. In
  the race over an [hour](../research/one-hour) the checker was on: in the runs that
  count it was asked 884 to 887 times about the code of a program, and it accepted all of it.

## The parts

| Folder | |
|---|---|
| [`checker/`](checker) | The checker, its theorem and its proofs |
| [`example/`](example) | A small program that gives real machine code to the checker |
| [`engine/`](engine) | Fang with the checker in front: how to build it, and how to replay blocks with it |
| [`memory/`](memory) | The first piece that we published: a theorem about the memory check alone, for any code that has such a check. The checker has its own, more general one |

## Check it yourself

Clone Rattle next to this repository and build its compiler, as step 1 of
[Building](../README.md#building) says. This is the long part: four to six hours on 12 cores with 32 GB
of memory, according to Rattle's README. Then, in this repository:

```sh
bazel build //fang/memory:memory //fang/checker:checker //fang/example:check
bazel test $(bazel query 'kind(theorem_test, siblings(deps(//fang/...)))')
fang/memory/mistakes.sh && fang/memory/recheck.sh
fang/checker/mistakes.sh && fang/checker/recheck.sh
```

1. The build checks every proof in this folder, in `vm/`, and in Rattle's logic and library. It ends
   with `INFO: Build completed successfully`.
2. The tests are for the parts of Rattle's compiler that these proofs use, among them the encoder. When
   Rattle builds a library, it checks only the lemmas of such parts. It leaves the proofs of their
   functions to these tests, and to the build of a whole program like the one in `example/`. They end
   with `Executed 18 out of 18 tests: 18 tests pass.`
3. `mistakes.sh` plants mistakes in copies of its folder, 10 for the memory check and 20 for the
   checker. Each one has to be refused, and the script ends with `All mistakes were refused.`
4. `recheck.sh` gives the finished proofs to Rattle's second, small checker. It ends with `passed`, and
   each theorem has `axioms: none`.

On an AMD Ryzen 9 7950X3D, with six jobs at a time, the first build takes about ten minutes, because it
also proves Rattle's logic and library. We measured its parts, not the whole. The tests take a few
seconds after it. The two `mistakes.sh` take half a minute and three and a half minutes, and the two
`recheck.sh` five and twenty seconds. The first run of a `recheck.sh` also builds Rattle's second
checker, which takes one minute. With other work on the machine the scripts took about twice as long.
The largest step for a crate of this repository needs 2.1 GB of memory. The largest one for Rattle's
library needs 8 GB, according to Rattle. The build leaves about 10 GB on the disk.
