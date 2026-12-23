# Benchmarks

The proved VM against Agave's own sBPF interpreter and JIT (solana-sbpf 0.23, as in Agave 4.3.2),
on the same runs. Each side times only the VM executing: no loading, no JIT compiling, no output.
Best of 7 repeats, on an AMD Ryzen 9 7950X3D under WSL2.

```sh
./bench.sh 3000 7     # real programs: 3000 instructions to each, M compute units per second
./micro.sh            # one loop per kind of instruction, 12M instructions each
./lean-check.sh       # lean-svm's compiled programs on all three VMs, compared run by run
```

`bench.sh` and `micro.sh` need the harness on Agave 4.3.2: `cargo fetch && cargo build --release` in
[`../agave/4.3`](../agave/4.3). They give each program its input as one region. `lean-check.sh` uses
the harness on Agave 4.5.1, as the tests in [`../difftest`](../difftest) do.

`build-lean-programs.sh` compiles lean-svm's examples (Lean 4 to sBPF v3) with its own compiler
from a checkout of lean-svm, into `lean/`. The lean-svm rows and `lean-check.sh` need them.

## Real programs

Millions of compute units per second. "vs int" is the proved VM's time over Agave's
interpreter's: below 1 is faster.

| Program | ours | Agave interpreter | Agave JIT | vs int |
|---|---:|---:|---:|---:|
| SPL p-token | 138.7 | 105.8 | 198.0 | **0.76x** |
| SPL Token-2022 | 118.6 | 115.2 | 238.3 | **0.97x** |
| Stake | 118.2 | 115.6 | 259.7 | **0.98x** |
| SPL Memo 3 | 286.3 | 223.5 | 675.7 | **0.78x** |
| SPL Associated Token Account | 157.3 | 126.5 | 388.3 | **0.80x** |
| Config | 182.4 | 142.6 | 298.3 | **0.78x** |
| lean-svm Counter (sBPF v3) | 126.1 | 115.0 | 222.3 | **0.91x** |
| lean-svm Vault (sBPF v3) | 217.3 | 157.1 | 269.4 | **0.72x** |
| lean-svm Amm (sBPF v3) | 141.5 | 110.3 | 252.9 | **0.78x** |
| lean-svm Lending (sBPF v3) | 148.3 | 110.0 | 246.2 | **0.74x** |
| lean-svm DutchAuction (sBPF v3) | 146.3 | 111.2 | 244.0 | **0.76x** |
| lean-svm BondingCurve (sBPF v3) | 145.5 | 108.8 | 247.2 | **0.75x** |

Faster than Agave's interpreter on all 12. The two closest, head to head over 15 repeats:
Token-2022 21.43 ms against Agave's 22.26 ms (0.96x), Stake 10.93 ms against 11.36 ms (0.96x).

The JIT compiles to native code, so an interpreter, proved or not, isn't meant to match it.

## Loops

Millions of instructions per second, 12M instructions each.

| Loop | ours | Agave interpreter | Agave JIT |
|---|---:|---:|---:|
| 64-bit arithmetic | 414 | 387 | 3000 |
| 32-bit arithmetic | 462 | 375 | 1714 |
| Loads and stores | 300 | 226 | 429 |
| Branches | 480 | 387 | 2400 |

## Before and after

| Program | first | round 1 | round 2 | round 3 |
|---|---:|---:|---:|---:|
| SPL p-token | 44.7 | 124.0 | 131.3 | 138.7 |
| SPL Token-2022 | 35.8 | 92.3 | 113.8 | 118.6 |
| Stake | | 97.2 | 120.5 | 118.2 |
| SPL Memo 3 | 38.4 | 188.0 | 267.8 | 286.3 |
| Config | | 136.4 | 176.0 | 182.4 |
| lean-svm Counter | | | 114.4 | 126.1 |
| lean-svm Vault | 52.9 | 188.5 | 205.5 | 217.3 |
| 64-bit arithmetic loop (M instructions/s) | 49 | 279 | 414 | |

"first" is the VM as it was first proved, before any work on speed: every step moved the whole
state (registers, memory, frames, log) by value, several times.

What changed, all in the proved VM (`vm/src/lib.rt`), every contract still proved.

Round 1:

1. `quick` takes the common steps in place: arithmetic and byte swaps that don't fault, `lddw`,
   jumps, loads and stores that land in memory, and calls and returns that stay in the program.
   Its contract is that it leaves the state exactly as the spec's `step` would. Anything else
   (syscalls, faults, the end of the program) still goes through `step`.
2. `fetch` and `read` index the bytes directly when the whole slot or access is in range,
   instead of checking the end at each byte.
3. Small hot functions are inlined, and the runner is built with `whole_program`.

Round 2, 128-bit arithmetic out of the hot paths:

1. `quick` checks that the slot at pc is whole with one 64-bit compare, and reads it with
   `fetch_whole`, which has no end check at all (its contract requires the slot to be whole).
2. `run` takes the first of the spec's `budget + 1` steps before its loop, so the fuel for the rest
   fits in 64 bits.
3. `fits`, `read` and `call_in` compare in 64 bits.
4. The syscall copies (`append_from`, `put_from`, used by memcpy, memmove, memcmp and the logs)
   copy by index when all the bytes are in range, instead of with a 128-bit index and an end check
   per byte; `read_at` sizes its buffer up front.

Round 3, calls, copies and the cost of starting a run:

1. Calls find their function by halves. A `Table` holds the functions and whether their keys
   strictly ascend, checked once when it is made (`keys_ascend`), with that fact kept as a ghost
   field. `run_table` has the same theorem as `run`; when the keys ascend, `search` finds a call's
   function by halves, and its contract is that it returns exactly the spec's `lookup`. The
   runner sorts each program's table by key once, as Agave's registry keeps it. Token-2022 has 499
   functions, so this is 9 compares a call instead of up to 499.
2. Every step, the first one too, tries the fast path: the fuel counts the steps after the one at
   the top of the loop, so it still fits in 64 bits. This took a quarter off the fixed cost of a
   run, which is most of the time of a small program such as lean-svm's Counter.
3. The syscall copies copy all their bytes at once, through a range of the slice with
   `extend_from_slice` and `copy_from_slice`, when all the bytes are in range.

Two things tried and left out: skipping the scan of the 28 syscall keys on each call (no
measurable gain), and copies through `split_at` (correct, but no faster than the byte loops; the
same copies through a range are).

Proofs of the new code are in `vm/proofs/Fast.antt`, `vm/proofs/Syscalls.antt` (the copies),
`vm/proofs/Search.antt` (the facts about ascending keys and `lookup`), `vm/proofs/Order.antt`
(`keys_ascend` and `search`), `vm/proofs/Bulk.antt` (the copies at once against the spec's
byte-by-byte ones) and `vm/proofs/Invariants.antt` (the loop invariants).

## Still exact

After round 1: 0 differences against Agave in 16.5M new hunt runs (V0 and V3, interpreter
and JIT), in 10,000 generated cases with and without syscalls, in 6,000 V3 cases, on the real
SPL programs, on 40,730 damaged ELFs, and on all 9 lean-svm programs.

After round 2, with fresh seeds: 0 differences against Agave in 16.5M new hunt runs (8.5M V0,
8M V3, interpreter and JIT), in 10,000 generated V0 cases with and without syscalls (also against
Anza's own test answers), in 6,000 V3 cases, on 1,562 runs of the real SPL programs, on 40,730
damaged ELFs (34,230 V0, 6,500 V3), and on 18,000 runs of the 9 lean-svm programs.

After round 3, with fresh seeds: 0 differences against Agave in 16.5M new hunt runs (8.5M V0,
8M V3, interpreter and JIT), in 10,000 generated V0 cases with and without syscalls (also against
Anza's own test answers), in 6,000 V3 cases, on 1,553 runs of the real SPL programs, on 40,730
damaged ELFs (34,230 V0, 6,500 V3), and on 18,000 runs of the 9 lean-svm programs. The generated
cases and the hunt run their function tables through `run_table`, so they test the search by
halves too.
