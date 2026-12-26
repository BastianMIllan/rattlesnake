# A Solana program on popcorn

[popcorn](https://github.com/sujayakar/popcorn) is a microkernel in Rattle by Sujay Jayakar, one of the people who created
Rattle. It is proved down to the bytes of its boot image. When it has started, it asks for the machine code of a process, at
most 256 bytes, and runs it. We gave it a small Solana program. This folder has the bytes, and what you need to check where
they come from.

## Try it

Build and start popcorn as its README says. When it asks for machine code, paste the line from [`fib.hex`](fib.hex). In QEMU
it takes about 25 seconds, and then it prints:

```
0 2 2 4 6 10 16 26 42 68 110 178 288 466 754 1220 1974 3194 5168 8362 13530 21892 35422 57314 92736 150050 242786 392836 635622 1028458 1664080 2692538
```

These are the first 32 Fibonacci numbers, each of them doubled: popcorn's own worker process doubles what it gets.

| File | What it is | What popcorn prints |
|---|---|---|
| [`fib.hex`](fib.hex) | The program with 200,000 compute units | All 32 numbers |
| [`fib-1000.hex`](fib-1000.hex) | The same with 1,000 compute units | Nine numbers, then zeros |
| [`fib-flipped.hex`](fib-flipped.hex) | `fib.hex` with one flipped bit: `5b`, a `pop`, has become `53`, a `push` | All 32 numbers, and then that a process has ended on trap 14. The kernel carries on |

We used popcorn at commit `ac889a3`, built with its proofs as its `run.sh` does it, in QEMU 11.2.0 with four processors.
Commit `b6dfc57` of December 26 has a new memory layout. We ran the three files there too, and popcorn printed the same.

## What is in the 202 bytes

- **147 bytes are machine code that Fang wrote** for [`fib.so`](fib.so), a Solana program of 16 instructions. It logs the
  numbers with `sol_log_64_`. The proved [checker](../../fang/checker) has accepted this code. Four of its jumps and calls
  lead to routines of our engine, which popcorn does not have. After the check we pointed them to the other 55 bytes.
- **55 bytes are ours, and they have no proof.** They ask popcorn for a page of memory for the stack, set the compute units,
  call the program, and send what it logs to popcorn's worker.

[`make.py`](make.py) puts the bytes together again from the files of this folder, and compares them with the three `.hex`
files. It needs only Python:

```
$ python3 research/popcorn/make.py
55 bytes at the start: ours, not proved
147 bytes behind them: Fang's machine code, with 4 other jump distances
  byte 119: led to sol_log_64_ in our engine, leads to our code for it now
  byte 171: led to deepr in our engine, leads to the end now
  byte 187: led to fin_ix in our engine, leads to the end now
  byte 198: led to fin_ix in our engine, leads to the end now
all other bytes are Fang's: True
fib.hex: 202 bytes, the same
fib-1000.hex: 202 bytes, the same
fib-flipped.hex: 202 bytes, the same
```

[`program.py`](program.py) writes `fib.so`. [`fib.bin`](fib.bin) is the machine code as Fang wrote it, with its tables, and
[`shared.bin`](shared.bin) has the routines that all programs share. Both are from one run of the engine.

## Ask the checker yourself

[Check it yourself](../../fang/README.md#check-it-yourself) says what you need for this build.

```
$ bazel build //fang/example:check
$ bazel-bin/fang/example/check research/popcorn/fib.bin
program   Fibonacci, for popcorn, not on the chain
sBPF      version 0, 16 instructions
loaded    1 100000000 264 e91e5795139d1f34 100000080 128 0 1 1e1278fa6de54f4d 1
code      211 bytes of x86-64, and 134320 bytes that all programs share
shared    accepted
answer    accepted
time      0.6 ms
```

The flipped bit of `fib-flipped.hex` is at place aa of this file:

```
$ bazel-bin/fang/example/check research/popcorn/fib.bin --change aa 53
...
changed   byte aa from 5b to 53, in the code of the sBPF instructions 14 to 15
shared    accepted
answer    refused, reason 9: the code of a block is not right, or a way from it
time      0.4 ms
```

We asked about each bit of the 147 bytes: all 1,176 versions with one flipped bit are refused.

## What we compared

`fib.so` uses 3,433 compute units and logs the same 32 numbers in the interpreter of solana-sbpf, in Agave 4.3.2 and with
Fang. With 1,000 compute units it stops after nine numbers in all three, as it does on popcorn.

## What this does not show

- There is no theorem about the 202 bytes as a whole. The checker's answer is about the code as Fang wrote it, in our engine.
  popcorn's proof is about the kernel, and not about what a process computes.
- It is one small program that needs one system call. Most Solana programs are much larger than 256 bytes.
- popcorn is not our project, and this folder has none of its files.
