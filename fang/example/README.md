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

By the theorem, an accepted change cannot make a run wrong. We tried 85,000 changes in the three files, and
701 were accepted. With a disassembler we found what they change:

- 629: the shift in `rorx r10, r11, 13`. It guesses where a memory check looks first. The check compares
  afterwards, so a wrong guess costs time and nothing else.
- 49: the first 64 bytes, all `int3`, which never run.
- 23 others: a value that nothing uses (17), a jump to the other one of the two routines that hand over to
  Agave's interpreter (3), another form of the same instruction (2), a register set to 0 that is 0 already (1).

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
  [`Engine.antt`](../checker/specs/Engine.antt) holds for this machine code. The build checks this proof and
  all proofs below it.
- **Not proved:** that the rest of the program reads the files right and prints this answer.
- **Nothing runs here.** The program only reads the machine code. `shared.bin` has the addresses of four
  functions in the process that wrote it, and those of the system calls are made up.

The three programs are of sBPF version 0. They are open source under the Apache License 2.0:
[Token](https://github.com/solana-program/token),
[Associated Token Account and Memo](https://github.com/solana-labs/solana-program-library).
