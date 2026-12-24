# Fang's memory check

> This was the first piece of the [proof](..): theorems about one piece of Fang's machine code alone, the check in
> front of a load or store, together with the load or store right behind it. The [checker](../checker) next to it
> covers the whole machine code, and has its own theorems about such checks.

[Fang](../../README.md#fang) is an experimental compiler from sBPF, the instruction set of Solana programs, to
x86-64. The memory of a program is a few regions, such as its stack and its heap, and each of them lies somewhere
else in the memory of the validator. So in front of many loads and stores, Fang writes a check. It finds a region,
goes straight on only if this region has all the bytes and allows the access, and gets the distance from the
program's addresses to the real ones. The check has 8 instructions for 1, 4 or 8 bytes, and 10 for other lengths, as
here for 16 bytes:

```asm
lea    r11, [rbx + 8]                    ; the program's address (mov r11, rbx if nothing is added)
rorx   r10, r11, 13                      ; its page of 8 KiB
and    r10d, 0x3fffff
movsxd r10, dword [rdi + r10*4 + 124]    ; a guess for this page: which row of a table to use
sub    r11, [rdi + r10]                  ; minus the address where the row begins
add    r11, 15                           ; the last of the 16 bytes. For 1, 4 and 8 bytes, which have
jb     miss                              ;   limits of their own, these two lines are left out
cmp    r11, [rdi + r10 + 40]             ; the row's limit for stores
jae    miss
mov    r11, [rdi + r10 + 8]              ; the distance
mov    [r11 + rbx + 8], rax              ; the store, or the first of several
```

## What is proved

There are three theorems. They hold for every address register but r10, r11 and rsp, for all 32-bit offsets, and for
checks of 1 to 256 bytes. The load or store has 1, 2, 4 or 8 of these bytes. The theorems suppose that **the tables
are right**: every guess names a row, what passes the limits of a row lies in one region of the program, at the row's
distance, and stores pass only if the program may write there. No table lies in a region. They also suppose that the
validator has the program's regions in its memory with the right bytes, that the thread may read and write them as the
program may, that no two regions share a byte, and that the registers that the load or store reads have the program's
numbers.

- **`check_right`**: The thread gets straight through the check only if one region has all the bytes and allows the
  access. Then r11 has the distance. Otherwise it goes to `miss`, and only if the row refuses the bytes. Memory does
  not change, and of the 16 general registers only r10 and r11 do. The flags change too, and the theorems do not speak
  of vector registers.
- **`load_right`**: The check with a load right behind it. If the thread gets straight through, the load's register has
  the number that the [sBPF specification](../../vm/specs/Spec.antt) says. Otherwise the thread goes to `miss`, and only
  if the row refuses the bytes. Memory does not change, and of the general registers only r10, r11 and the load's do.
- **`store_right`**: The check with a store right behind it. If the thread gets straight through, the program's memory
  is as the specification says, no byte outside of the program's regions has changed, and the tables are still right.
  Otherwise the thread goes to `miss`, and only if the row refuses the bytes, and memory does not change. Of the general
  registers only r10 and r11 change.

The exact statements are in [`specs/Claims.antt`](specs/Claims.antt), which also explains the notation. An
[example](lemmas/Example.antt) with two regions, and tables as Fang fills them, meets all premises: the last eight
bytes of a region are loaded and stored, and one byte more, or a store to a read-only region, ends at `miss`.

## What it covers

We replayed 16 mainnet blocks (slots 483398302 to 483398317, 4,710 transactions) with counters in the machine code,
and compared this code with the proved check. These are not the blocks of the [race](../../research/block-race): Fang
was built and tuned on them, so other blocks can give other shares. 57.2 million loads and stores ran in the machine
code:

| Loads and stores | Share | Theorem |
|---|---|---|
| right behind a check | 28.0 % | `load_right`, `store_right` |
| behind a check, after another instruction | 1.5 % | only `check_right` |
| without a check of their own, because of an earlier one | 20.4 % | none |
| in the stack frame, without a check | 48.8 % | none |
| at a fixed address in the heap, without a check | 0.9 % | none |
| at other addresses made from the stack pointer | 0.4 % | none |

The first two lines also count the loads and stores that the thread came to through `miss`. They are at most 0.5 % of
all, and no theorem speaks of them.

The raced engine often writes `mov r11, reg` in the other encoding that x86-64 has for it, opcode 89 in place of 8b.
The table counts both. With exactly the proved bytes, the first two lines are only 12.5 % together, not 29.5 %.
[`engine.patch`](engine.patch) makes Fang write 8b. With it, the replay has the same results, and all 2,049,881 checks
in the code for these blocks have the proved bytes.

## What is not proved

- The code that fills and changes the tables. No theorem of this folder speaks of it. In the engine of
  [`library/`](../library) the functions of [`tables/`](../tables) do this work, and they have proofs. The machine
  code itself writes new guesses behind `miss`, and when a program goes one call deeper than before, it lets stores
  into one more stack frame. That is in the theorem of the [checker](../checker). In the older engines Rust code
  fills the tables.
- That the regions in the tables are the ones that the runtime means. Rust names them, in every engine.
- That the stack and the heap are cleared between programs. The function that does it has a
  [proof](../entry/README.md#the-functions), but Rust has to call it with the right memory.
- The code behind `miss`. It looks for the right region, and then it can go back to the load or store.
- The loads and stores without a theorem in the table, and the routines that copy, fill or compare memory. These
  routines have checks of their own, with other instructions.
- That Fang writes these bytes. A program compares them: [`bytes/`](bytes) has it, with the commands.
- Everything else in Fang: arithmetic, jumps, calls, compute units, errors and system calls. The page [above](..)
  says for which of these there is a proof.
- That the theorems speak of real threads, to the letter. Rattle's model of the processor has only threads without a
  thread segment (`fs.base` is 0), and each thread of a Rust program has one. The check does not use it. The model also
  has no byte of memory with two addresses. But wherever memory has only been read, as in parts of the tables, Linux
  shows one and the same page of zeros. A page gets memory of its own before the first write.
- That the processor has `rorx` (BMI2). The theorems suppose a processor of the level x86-64-v3, which has it, and
  the raced engine does not ask.
- Anything about time, caches or speculation. The model of the processor says nothing about them.

You have to trust Rattle, the [sBPF specification](../../vm/specs/Spec.antt) and the statements in
[`specs/`](specs). Rattle here means its proof checker, the program `rattle` around it, and its model of the
processor. The model supposes 64-bit code that does not change, one thread that has the memory for itself, a Linux
that serves page faults, no debugger, and no byte of memory with two addresses. The specification is tested against
Agave 4.5.1, the version that Fang is made from.

## Check it yourself

Build Rattle's compiler, as step 1 of [Building](../../README.md#building) says. Rattle's README gives four to six hours
on 12 cores, with 32 GB of memory, for this. Then, in this repository:

```sh
bazel build //fang/memory:memory    # checks every proof; ends with "Build completed successfully"
fang/memory/mistakes.sh             # plants ten mistakes in copies; ends with "All mistakes were refused."
fang/memory/recheck.sh              # Rattle's second, small checker; each theorem has "axioms: none", then "passed"
```

With four jobs at a time these take five seconds, half a minute and seven seconds, if Rattle's logic and library are
built already. When the first command runs for the first time, it also checks those.
[Check it yourself](../README.md#check-it-yourself) on the page above says how long that takes.
