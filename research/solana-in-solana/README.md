# Solana inside Solana

Our VM runs Solana programs, and its source is written and proved in Rattle. Here the VM is a Solana program itself:
[`rattlesnake.so`](rattlesnake.so), 76,480 bytes. It runs other Solana programs on the chain, and it can run itself.

## Three transactions

[`node.sh`](node.sh) starts a node of Agave 4.5.1 of its own on your machine, with our VM on its chain, and sends it three
transactions. Each of them stays within what Solana gives to one transaction: 1.4 million compute units and 256 KiB of heap.

| What runs in our VM | Compute units alone | Compute units in our VM |
|---|---|---|
| A program that nobody ever deployed. It is in the transaction itself, which has 1,210 bytes, and logs the first 32 Fibonacci numbers | 3,433 | 41,443 |
| Solana's token program (p-token 1.0.0, the file that ships with Agave 4.5.1) with a transfer between two test accounts, whose balances change as they should | 76 | 15,469 |
| Our VM, and in it a program that logs 7 Fibonacci numbers | 10,714 | 1,334,563 |

[`results/node.txt`](results/node.txt) has the complete logs. When our VM is done, it logs one more line. These are the last
lines of the third transaction, from the VM inside and from the VM around it:

```
Program log: 0x5afe, 0x2f6, 0x0, 0x0, 0xf00        758 compute units, result 0, no fault
Program log: 0x5afe, 0x29da, 0x0, 0x0, 0x27a00     10,714 compute units, result 0, no fault
```

## Four deep

The same 32 numbers, with one more VM around them in every line. From the third line on this needs more than a transaction
gets, so it ran on the engine of Agave 4.5.1 without a node, with a higher limit:

| VMs around the program | Compute units | Heap in bytes |
|---|---|---|
| 0 | 3,433 | |
| 1 | 41,443 | 7,536 |
| 2 | 5,096,069 | 105,832 |
| 3 | 690,322,247 | 479,464 |
| 4 | 93,747,021,622 | 2,509,520 |

The numbers are the same at every depth. And each VM counted exactly the compute units for what ran in it that Agave's
engine had measured for the same thing one line higher.

## Compared with Agave

[`compare.sh`](compare.sh) does every run twice: on Agave 4.5.1, and in our VM as a Solana program. Both print the result or
the fault, the compute units, the instruction where it stopped, the calls that were open, a hash of all memory, and the log.
The two lines have to be the same.

| `./compare.sh 10000 7` | Runs | Different |
|---|---|---|
| Ten programs that ship with Agave 4.5.1, with 10,000 generated inputs each | 84,429 | 0 |
| Every kind of access at the ends of every region of memory, for sBPF versions 0 and 3 | 180,832 | 0 |
| 400 generated programs, half of them version 0 and half version 3, with 200 inputs each | 80,000 | 0 |
| All | 345,261 | 0 |

82,471 of these runs ended with 0, 112,534 with an error, and 150,256 were stopped by a fault. We left out 15,571 runs that
call something our VM does not have, 8,807 of them in the stake program. [`results/compare.txt`](results/compare.txt) has
every line.

## What is proved, and what is not

- **Proved in Rattle:** the source of the VM, [`vm/src/lib.rt`](../../vm/src/lib.rt). For every program, every memory and every
  limit of compute units its result is the one that our [specification](../../vm/specs) of Solana's sBPF gives. The theorem has
  no precondition, so it also holds for programs that Solana's verifier would refuse.
- **Tested, not proved:** the way from this source to the bytes of `rattlesnake.so`. [`strip.py`](strip.py) takes out what
  only Rattle's prover reads, and checks that every line that is left is a line of the VM. Then Rust and Solana's own tools
  compile it. No theorem speaks about the file that comes out. A proof about its bytes is the next step that we want to take.
- **Not proved:** [`program/src/lib.rs`](program/src/lib.rs), the 169 lines around the VM. They read the program and its
  memory from the transaction or from an account, write the memory back, and log.
- **Outside of all this:** loading and verifying the program that runs inside. Our VM gets it as Solana's loader leaves it.
- Our VM knows programs of the sBPF versions 0 and 3 and eleven system calls. It has no calls to other programs, so a
  program that needs them does not run in it.
- It ran on a node of our own. We have not put it on devnet or mainnet.

## Check it yourself

You need Linux on x86-64, Rust and Python 3.

```
cd research/solana-in-solana

# makes rattlesnake.so from the source of our VM and compares it with the file here. It needs Solana's platform tools v1.57
./build.sh

# the VM in the VM. With 3 it takes a second, with 4 about two minutes
(cd host && cargo build --release)
python3 fib.py 32 fib32.so
host/target/release/host levels rattlesnake.so fib32.so 3

# the comparison, here with fewer inputs. It needs agave-run: ../../agave
./compare.sh 1000 1

# the three transactions. They need the programs that ../validator/setup.sh makes with "agave" and "programs"
(cd send && cargo build --release)
./node.sh
```

## Others

[rat-sdk](https://github.com/fwmu/rat-sdk) also goes from Rattle through Rust to a Solana program, and
[rattlec](https://github.com/RattleSolana/rattlec) has a compiler of its own for it.
