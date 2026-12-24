# The checker at work

This program gives machine code to the [checker](../checker) and prints the answer. The folder has the
machine code that Fang's compiler wrote for three programs of Solana mainnet: `token.bin`,
`associated-token.bin` and `memo.bin`. You can change any byte of it and ask again.
[Check it yourself](../README.md#check-it-yourself) says what you need for the build.

```
$ bazel build //fang/example:check
$ bazel-bin/fang/example/check fang/example/token.bin
program   Token, TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA
sBPF      version 0, 12826 instructions
loaded    1 100000000 105744 cdc6aa73b11d94e4 100000120 102608 225 29 f088d273bfae0b5c 1
code      223973 bytes of x86-64, and 134944 bytes that all programs share
shared    accepted
answer    accepted
time      3.9 ms
```

If you have the program from the chain as an ELF file, the [runner](../../runner) prints the numbers of the
line `loaded` for it, with hashes of its bytes and of its functions: `bazel-bin/runner/runner exec FILE /dev/null`.

## Change a byte

In a transfer, instruction 5183 of the Token program, `sub64 r3, r2`, takes the amount from the sender's
balance. Its machine code is `48 29 d1`, `sub rcx, rdx`, at place 14c11. With `01` in the middle it is
`add rcx, rdx`: the sender would get the amount too, instead of paying it.

```
$ bazel-bin/fang/example/check fang/example/token.bin --change 14c12 1
...
changed   byte 14c12 from 29 to 01, in the code of the sBPF instructions 5183 to 5190
shared    accepted
answer    refused, reason 9: the code of a block is not right, or a way from it
```

With `--change 14c3f 10`, the memory check in front of the next store asks for the right to read, and not
for the right to write. That is refused too. The checker gives a reason and no place: this program takes
the instructions in the line `changed` from a table in the file.

Places are hexadecimal and count from the first byte of the program's code, which is byte 1000
(hexadecimal) of the file:

```sh
objdump -D -b binary -m i386:x86-64 -M intel --start-address=0x15c11 --stop-address=0x15c57 fang/example/token.bin
```

`--try 1000` does this 1,000 times: another value for one byte at a random place. A seed can follow.

```
$ bazel-bin/fang/example/check fang/example/token.bin --try 1000
...
accepted  byte 79a3 from 0d to 42, in the code of the sBPF instructions 1782 to 1783
...
tried     1000 changes of one byte with seed 1
refused   991
accepted  9
```

By the theorem, an accepted change cannot make a run wrong if the
[promises](../README.md#twelve-promises-of-the-rust-code) hold. The next section asks about all changes of
one byte.

## Every byte, every value

`--every` asks about every other value of every byte of the code, one change at a time. This is the whole
list for Memo. It takes about 14 minutes on 16 threads.

```
$ bazel-bin/fang/example/check fang/example/memo.bin --every /tmp/memo.answers 16
...
asked     21610740 changes, 21610740 of them now
accepted  154736
refused   2063460, reason 8: the entry code of a function is not right, or a shared routine for calls
refused   19392544, reason 9: the code of a block is not right, or a way from it
```

The file has one byte for each change: 0 for accepted, else the reason. Its first 255 bytes are for the first
byte of the code, one for each other value in ascending order. If you stop the program and start it again, it
asks only what is missing. We did this for the three programs:

| Program | Bytes of machine code | Changed versions | Refused | Accepted |
|---|---:|---:|---:|---:|
| Token | 223,973 | 57,113,115 | 56,495,049 | 618,066 |
| Associated Token | 132,334 | 33,745,170 | 33,462,123 | 283,047 |
| Memo | 84,748 | 21,610,740 | 21,456,004 | 154,736 |
| Together | 441,055 | 112,469,025 | 111,413,176 | 1,055,849 |

The theorem does not say why a change does no harm. We wanted to see that for each accepted one.
[`kinds.py`](kinds.py) sorts them. It knows the first two kinds of the table by their place, and the other way
to the interpreter by the target of the jump. For every other change it runs the code around it twice in a
small model of the processor, as it was and changed, up to 24 times with random numbers in the registers and
in the memory. The model shares no code with the checker or with Fang.

```sh
python3 fang/example/kinds.py fang/example/memo.bin /tmp/memo.answers
```

| Why it does no harm | Token | Associated Token | Memo |
|---|---:|---:|---:|
| A guess: the shift in `rorx r10, r11, 13` | 598,995 | 248,880 | 131,835 |
| Filling that never runs | 16,320 | 16,320 | 16,320 |
| A value that nothing uses | 88 | 15,867 | 5,123 |
| The same instruction in another form | 1,480 | 1,133 | 849 |
| The same result with the numbers in the registers | 312 | 369 | 202 |
| The other way to the interpreter | 784 | 478 | 407 |
| A memory check for another piece | 87 | 0 | 0 |

The script found one of these reasons for every accepted change. When it met a case that it did not know, we
looked at it and extended the script, until no case was left.

- **A guess.** The shift in `rorx r10, r11, 13` says where a memory check looks first. The check compares
  afterwards, so a wrong guess costs time and nothing else.
- **Filling.** The first 64 bytes are all `int3` and never run.
- **A value that nothing uses.** The instruction makes a number, and what is different in it is overwritten
  before anybody uses it. Often it is the upper part of a number of which only the lowest byte is stored.
- **The same instruction** in another form, or an instruction that has the same result with the numbers that
  the registers hold there. An example is a register set to 0 that is 0 already.
- **The other way to the interpreter.** Two shared routines give the run to the interpreter in front of an
  instruction, one for some steps and one to the end. The change takes the other one.
- **A memory check for another piece.** It asks for as many bytes as before, but from a lower or higher address
  on, and it still covers all that the accesses behind it touch.

## Larger changes

[`damage.py`](damage.py) writes lists of larger changes, and `--list` asks about each line of such a list:

```sh
python3 fang/example/damage.py fang/example/memo.bin /tmp/damage
bazel-bin/fang/example/check fang/example/memo.bin --list /tmp/damage/skip.txt /tmp/skip.answers 16
```

The three programs together:

| What was changed | Changed versions | Refused | Accepted |
|---|---:|---:|---:|
| One instruction, filled with `nop` | 93,608 | 93,608 | 0 |
| Two neighbouring instructions, exchanged | 53,740 | 42,167 | 11,573 |
| One register in an instruction, replaced by another one | 1,793,192 | 1,792,063 | 1,129 |
| A constant or a distance of 4 or 8 bytes in an instruction, replaced by another number | 340,752 | 340,582 | 170 |
| The target of a jump or a call | 766,400 | 766,400 | 0 |
| A conditional jump, with the opposite condition | 10,804 | 10,804 | 0 |
| A memory check, skipped | 12,784 | 12,784 | 0 |
| The limit or the address of a memory check | 273,082 | 272,983 | 99 |
| A block, replaced by code of another place or another program | 96,155 | 96,153 | 2 |
| Together | 3,440,517 | 3,427,544 | 12,973 |

The other numbers, the targets and the foreign code are drawn at random. The other rows have every change of
their kind, as `damage.py` describes it.

No change of a target, no opposite condition and no skipped memory check in these lists was accepted. The
lists do not have the one other target that the checker does accept, the other way to the interpreter: 1,669
of the changes of one byte above lead there. For the accepted ones
[`kinds.py`](kinds.py) found the same reasons as above: 11,613 are the same code in another form, most of them
two exchanged instructions that do not depend on each other. 583 change a value that nothing uses, 678
have the same result with the numbers in the registers, and 99 are memory checks for another piece.

Each program also got the machine code of each of the two others under its name, once with its own tables
and once with those of the other program. All 12 were refused, and early: nine because a table or the
place where the program starts did not fit, three at the entry code of a function.

## Running what was accepted

The checker never runs the code. So we also changed the engine in [`library/`](../library), as it was at
commit `e2cb7b8`: in front of the first run of each code it tries random changes of one byte, asks the
checker, and keeps every change that is accepted. Then the changed code runs.

- **Mainnet.** We replayed 16 blocks 18 times and 192 blocks 3 times, each time with other changes, in all
  226,140 transactions. The engine asked 3,903,275 times and kept 32,769 changes in the code of
  617 programs. Every bank hash and every result of a transaction was that of the chain. `kinds.py`
  found one of the reasons above for every change that was kept, one instruction at a time.
- **Random programs.** 484,724 programs with 2,100,141 kept changes ran next to Agave's interpreter,
  1,205,210 runs in all. There was no difference.

To see whether the test with the random programs notices a wrong change at all, we switched the checker of the
engine off and left one refused change in the code of each program. We tried this 63 times, with 21 kinds of
random programs. Each time the test ended early: 61 times with a crash and twice because the engine stopped
itself, half of them after 4 runs or fewer, and the last one after 842. In 17 of them it had seen a wrong result
before. So the changed code does run. It does not follow that these runs would notice every wrong change, and
we did not try this with the blocks of mainnet.

This changed engine is not in the repository.

## What this does not show

It is no proof, and it does not replace one. It tests the answers of the checker for the code of three
programs, and only for changes of these kinds. The 134,944 bytes that all programs share stay as they
are. Nobody has proved that this program reads the files right and changes the byte that it names. The
reasons in the table come from a script that tries random numbers, not from a proof. In the runs, not every
changed place was reached, and we did not sort the changes in the random programs.

[`every-byte.txt`](every-byte.txt) has all numbers, and the SHA-256 of the files of answers. The files
themselves are too large for the repository. The commands above make them again.

## The files

All numbers are little-endian. [`door.rt`](../checker/src/door.rt) explains the names, in `Shared` and `Program`.

| Byte | A program | `shared.bin`, the code that all programs share |
|---|---|---|
| 0 | `fangprog` | `fangshar` |
| 8 | 8 bytes each: `text_at`, `constants_at`, distance from the shared code to this code | 8 bytes each: `sys`, `slow`, `finish`, `first_write` |
| behind it | 4 bytes each: `version`, `entry`, `first`, `heap_end`, size of the code | 4 bytes each: the 15 `places`, size of the code |
| behind it | 48 bytes each: name, address on the chain | |
| 4096 | The code | The code |
| behind it | The lists `text`, `constants`, `functions`, `stops`, `sites`, `returns`, `enters`, `leaves`, `entries`, `blocks` | The lists `checks`, `system` |

Each list starts with its number of rows, in 4 bytes. A row of `text` is an instruction of 8 bytes, one of
`constants` is a byte, and the others have the fields that `door.rt` gives them. In `system`, `place` counts from
the first byte of the shared code. The checker takes the list `system` as it is: it says which system calls there
are.

## What is proved, and what is not

- **Proved:** the function `check` in [`main.rt`](src/main.rt). If it returns true, `Right` in
  [`Engine.antt`](../checker/specs/Engine.antt) holds for this machine code. For `--every` and `--list` the
  function `ready` asks about the shared part once, and `again` about each changed version. Both are proved,
  too. The build checks these proofs and all proofs below them.
- **Not proved:** that the rest of the program reads the files right and prints this answer.
- **Nothing runs here.** The program only reads the machine code. `shared.bin` has the addresses of four
  functions in the process that wrote it, and those of the system calls are made up.

The three programs are of sBPF version 0. They are open source under the Apache License 2.0:
[Token](https://github.com/solana-program/token),
[Associated Token Account and Memo](https://github.com/solana-labs/solana-program-library).
