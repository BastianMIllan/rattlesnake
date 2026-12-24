<!-- Copyright 2026 The rattlesnake Authors, SPDX-License-Identifier: Apache-2.0 -->
# The seam between engine and interpreter

When the machine code meets something that it does not do itself, a handler in Rust calls this library. It interprets instructions as the specification says
(`step` in `vm/specs/Spec.antt`) until it has to stop, and says why it has stopped. System calls, and bytes that have to be copied or made longer, are the
handler's work: it does them and calls again. The library is written in Rattle. What this page says about the state of the program is proved in this
folder; one sentence that is not proved says so.

```c
void     run_on      (struct Run *run);        // interprets from run->machine on, until it stops: run->halt
uint32_t open_calls  (struct Run *run);        // the frames of the open calls, from the words of the host stack: 1 done, 0 a word is no way back
uint32_t take_over   (const uint64_t front[5], const uint64_t words[63], struct Run *run);  // what the machine code has left in the state block: 1 done, 0 no such stop
uint32_t hand_back   (const struct Run *run, uint64_t front[5], uint64_t words[63]);        // behind a stop of kind 0 or 1: what the machine code finds there. 1 done, 0 it cannot go on
uint32_t rows_ascend (const struct Shared *shared, const struct Program *program);          // 1: keys of `functions` and of `system` go strictly up
uint32_t areas_ascend(const struct Run *run);                                               // 1: every area begins behind the end of the one before it
```

`take_over` and `hand_back` are what a handler does before and behind the interpreter.

## The structures

`Shared` and `Program` are those of `src/door.rt` in the crate `checker`, the very rows that the checker has read. A `T[]` is two words: address, number of entries. No pointer is null: an empty list
has any other address (1 for bytes, 8 for words and rows). There are no gaps between fields.

```c
struct Frame {                 // an open call: what the caller gets back
  uint64_t r6, r7, r8, r9;
  uint64_t fp;                 // its r10
  uint64_t ret;                // the slot behind the call
};
struct Machine {               // 3,184 bytes
  uint64_t regs[11];           // r0 to r10, r10 as the program sees it
  uint64_t pc;                 // slot of the next instruction
  uint64_t used;               // units used since the run began
  uint64_t depth;              // number of open calls, 0 to 63
  struct Frame frames[64];     // the outermost first: frames[0 .. depth]. The others mean nothing
};
struct Area {                  // 64 bytes, one region of the program's memory
  uint64_t  start;             // the program's address of the first byte
  uint8_t[] fixed;             // its bytes, if they are only read here: constants, an account that is read-only or shared with others
  uint8_t[] own;               // its bytes, if they belong to this run and may be written. One of the two is empty; if `own` is not, `fixed` is not looked at
  uint64_t  low, high;         // no byte of `own` from low up to high has been written, if that was so before. A store moves the nearer of the two behind itself (see below)
  uint64_t  writable;          // 1: the program may write here. 1 with bytes in `fixed` is a closed region: a store there stops (kind 5). Every other number is 0
};
struct Halt {
  uint32_t kind, number;
  uint64_t a, b;
};
struct Run {
  const struct Shared  *shared;
  const struct Program *program;
  struct Area[] areas;         // in Agave's order: region k is region k of the specification
  uint64_t[] stack;            // read by open_calls only: 5 words for each open call from the stack pointer of the machine code (front[1]) on
  uint64_t budget;             // units of the whole run
  uint32_t rows_ascend;        // 1 only if the function of this name has answered 1 for this `shared` and `program`. With 0 every search goes through the whole list
  uint32_t areas_ascend;       // 1 only if the function of this name has answered 1 for these areas (starts and lengths). With 0 as above
  uint32_t to_the_end;         // 1: `machine.frames` holds the open calls; calls and returns are made, and the run goes on to its end. 0: it stops at the next entry, and in
                               //    front of every call and exit; `depth` and `frames` are not read
  uint32_t behind;             // 1: the system call at pc has been done: go on behind it. run_on sets it back to 0
  struct Halt halt;            // the answer
  struct Machine machine;      // the state, before and behind the call
};
```

In Rust (`&[T]` as a field is address and number in this order for rustc and for Rattle; the engine has asserts for it):

```rust
#[repr(C)] #[derive(Clone, Copy)] pub struct Frame { pub r6: u64, pub r7: u64, pub r8: u64, pub r9: u64, pub fp: u64, pub ret: u64 }
#[repr(C)] pub struct Machine { pub regs: [u64; 11], pub pc: u64, pub used: u64, pub depth: u64, pub frames: [Frame; 64] }
#[repr(C)] pub struct Area<'a> { pub start: u64, pub fixed: &'a [u8], pub own: &'a mut [u8], pub low: u64, pub high: u64, pub writable: u64 }
#[repr(C)] #[derive(Clone, Copy)] pub struct Halt { pub kind: u32, pub number: u32, pub a: u64, pub b: u64 }
#[repr(C)] pub struct Run<'a> { pub shared: &'a Shared<'a>, pub program: &'a Program<'a>, pub areas: &'a mut [Area<'a>], pub stack: &'a [u64], pub budget: u64,
    pub rows_ascend: u32, pub areas_ascend: u32, pub to_the_end: u32, pub behind: u32, pub halt: Halt, pub machine: Machine }
```

## The answers of `run_on`

Every instruction that is done is one step of the specification. A stop of kind 0, 1 or 3 to 7 is never in the middle of an instruction.

| kind | why it has stopped | `number` | `a` | `b` | `machine` |
|---|---|---|---|---|---|
| 0 enter | At least one instruction is done, units are left (`used < budget`), r10 is what it was, and row `number` of `enters` has the next instruction. Nothing is owed there | row | 0 | 0 | in front of `pc` |
| 1 leave | The same with `leaves`. One unit is owed there: the code takes it for granted that the unit of the next instruction is paid | row | 0 | 0 | in front of `pc`, the owed unit is **not** in `used` |
| 2 ended | The program has ended with r0 = `a` | 0 | r0 | 0 | its last state |
| 3 wrong | This error, as the specification gives it: | 1 to 8 | | | its last state; `pc` is the instruction with the error |
| | 1 ExceededMaxInstructions (`used >= budget`; nothing is counted for this instruction) | 1 | 0 | 0 | |
| | 2 ExecutionOverrun, 3 DivideByZero, 4 InvalidInstruction, 5 UnsupportedInstruction, 7 CallDepthExceeded, 8 CallOutsideTextSegment (the unit is counted) | | 0 | 0 | |
| | 6 AccessViolation of a **load** (the unit is counted) | 6 | address | length | |
| 4 call | The next instruction is this system call | row of `system` | key | 0 | `pc` at the call, its unit **is** counted |
| 5 closed | The next instruction is a store to region `number`, which holds all its bytes. The program may write there, but the area has no bytes in `own` | region | address | length | in front of the store, **nothing counted** |
| 6 missed | The next instruction is a store, and no region holds all its bytes, or the program may not write there | 0 | address | length | in front of the store, **nothing counted** |
| 7 frames | Only with `to_the_end = 0`: the open calls are needed. The next instruction is a call of a function, `callx` or `exit`; this sentence is not proved, and the way on (below) is right for every instruction | 0 | 0 | 0 | in front of it, nothing counted. `behind` is 1 if it was 1 and nothing has been done: the way on from the system call at `pc` is a call of a function. Else 0 |
| 8 refused | `to_the_end = 1` and `depth >= 64`, or `behind = 1` and `pc` is outside of the program. Nothing has been done | 0 | 0 | 0 | unchanged |

What the handler does then:

- **0, 1:** the machine code goes on at `program.at + place` of the row. The units in the state block are `budget - used`, less the one that is owed (`hand_back`).
  If `hand_back` answers 0: as for 7.
- **2, 3:** the run is over. The errors have the names of Agave's; what else an error says there (name of the region, number of the frame) follows from address and length.
  Agave's mapping asks its handler for a load that no region holds, too. The handler that Agave installs does nothing for a load, so nobody asks it here.
- **4:** runs the system call with r1 to r5. An error of it ends the run. Otherwise `regs[0]` = its result, `used = budget - what is left`, the areas are made again if a region has changed,
  `behind = 1`, and `run_on` again. `pc` stays at the call. (For version 0 there is a reason not to add 1 oneself: the specification calls a function with the same key behind the system call.)
- **5:** gives the region a place of its own (Agave copies the account), puts it into `own`, empties `fixed`, and calls again. The bytes are the same, so for the specification nothing has happened.
  The run must not end here: the specification does this store. (Agave's handler refuses it only if one of its own calls fails that "can't really fail".)
- **6:** asks Agave, which may make an account longer. If a region is longer afterwards, may be written, and holds the bytes of the store: areas made again, and `run_on` again; it does
  the store. That is `grows` in `Once`. If none holds them then, the run is over, also if one is longer.
  If Agave says no, the run is over: `AccessViolation` of a store with address and length, `used + 1`.
- **7:** `open_calls`, `to_the_end = 1`, and `run_on` again.
- **8** has no way on, and no accepted program gets there: the specification never has 64 open calls, and `pc` is at the system call that was done.

**First instruction.** Behind each call of `run_on` the entries are asked only after one instruction (or after `behind`), so the machine code cannot come back to the place it has left with nothing done.

**Order of the questions** for one instruction, as in the specification: units, end of the program, system call or not, frames.

## `low` and `high`

They are there because the machine clears for the next program only what was written in stack and heap. The caller sets them to the gap that nobody has written (`low = 0, high = length` for
fresh bytes; `low = high` if the answer does not matter). A store of `n` bytes at `at` that touches the gap makes it smaller: `low = at + n` if that is the shorter way, else `high = at`.
Behind the call: `low` has not gone down, `high` has not gone up, and every byte of `own` from `low` up to `high` is what it was.

## `open_calls`

`stack` is `front[1]` as an address and `5 * depth` words, with `depth = (r10 - 2^33) / 4096 - 1`. The innermost call comes first; each has r9, r8, r7, r6 of the caller and the address behind the
call in the machine code. It writes `machine.depth` and `machine.frames`: `fp = 2^33 + 4096 * (number of the frame + 1)`, `ret` = `pc` of the row of `returns` with `at + place` = that
address. The answer is 0, and `machine` has no meaning, if the number of words is no multiple of 5 or more than 320, or if an address is not in `returns`.

## `take_over` and `hand_back`

`front` are the first five words of the state block (`hsp`, `gsp`, `ra`, `kind`, `target`), `words` its array `s` (words 0 to 62; 0 to 10 registers, 11 units, 33 the distance of the stack).

- `take_over` reads the stop: `kind` 0 or 2: row `ra` of `stops`; 1: the row of `sites` with `at + place = ra`; 3: the row of `returns` with `at + place = ra`, `pc` one less, one unit owed. Then
  `regs[0..10]` = words 0 to 9, `regs[10]` = word 10 minus word 33, `used = budget` minus (word 11 as a signed number of 32 bits, plus the units owed), `depth` from r10 as above
  (64 if r10 is no such number), `behind = 0`, `to_the_end = 0`. `used` may be more than `budget`; then `run_on` answers with error 1. A row of `returns` with `pc = 0` counts too, and
  `pc` is 0 then; no accepted program has one.
- `hand_back` looks whether word 10 is `regs[10]` plus word 33. If so, it writes words 0 to 9, word 11 = `budget - used` minus what is owed at this entry (32 bits), and
  `target = at + place`, and answers 1. Else it answers 0 and writes nothing.

Where the contracts of the handlers call these functions, `take_over` and `open_calls` answer 1, and kind 8 of `run_on` does not come (crate `handlers`, `lemmas/Always.antt` and `lemmas/Promises.antt`).

## Numbers, and what happens with wrong ones

- Every function ends and never panics, for every content of these structures. `run_on` does at most `budget - used` instructions; one costs a few nanoseconds, plus a search by halves
  among the areas, the entries or the functions (through the whole list if the flag is 0).
- No number is too large: addresses, lengths, `pc`, `used`, `budget`, keys and places may have any value of their type. There is no limit for the number of areas or rows.
- Of `enters` and `leaves` only the first 2^32 rows are used.
- Nothing is allocated, nothing is kept between two calls. Several threads may call at the same time, each with its own `Run`.
- A row of `enters`, `leaves`, `returns`, `stops`, `sites` is only used after it has been compared with what is looked for. If they do not go strictly up (the checker has seen that they do),
  an entry may be overlooked, and the run goes on in the interpreter; a way back is always found if it is there.

What nobody but the caller can promise:

1. All addresses and numbers of entries are valid for the time of the call, and nobody else writes there.
2. The bytes in `own` belong to this run alone: no other area, no other thread and nothing else in `Run` has them. (Bytes in `fixed` may be in several areas.) Behind the call the machine
   code finds them where they are, there is no copy.
3. `rows_ascend` and `areas_ascend` are 1 only for what the two functions have seen.
4. `Shared` and `Program` are those that the checker has accepted.
