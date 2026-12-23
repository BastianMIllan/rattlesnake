# difftest

The differential tests: the same cases on Agave 4.5.1 and on the proved VM. They compare the result
or the kind of fault, the compute units, the call depth, a hash of all memory and every log line,
and for a fault of the virtual machine itself also its place in the program. They do not compare the
registers, apart from the result in `r0`. They need [`agave-run`](../agave), the
[`runner`](../runner), and the generator here:

```sh
cargo fetch && cargo build --release      # target/release/difftest
```

`difftest gen`, `gen-sys`, `gen3` and `gen3-sys` write random sBPF programs with their memory,
for version 0 or 3, with or without syscalls; `difftest cmp` compares two sets of answers. `gen`
also records the answers of `solana-sbpf` 0.32's interpreter.

| Script | What it checks |
|---|---|
| `run.sh [N] [jobs] [seed]` | Generated version 0 programs, against `solana-sbpf`'s interpreter |
| `run-sys.sh [N] [jobs] [seed]` | Generated version 0 programs that call syscalls, against `agave-run` |
| `run-v3.sh [N] [seed] [gen3\|gen3-sys]` | Generated version 3 programs |
| `run-programs.sh [N] [seed] [program...]` | Ten real SPL and Core BPF programs on generated instructions |
| `run-elf.sh [budget] [seed]` | The ELF loader, on damaged copies of real programs and test ELFs |
| `v3-elfs.sh [N] [M] [seed]` | Every version 3 test ELF of `solana-sbpf`: loaded, run, and damaged |
| `[V3=1] hunt.sh [rounds] [N] [jobs] [seed]` | The bug hunt: Agave's interpreter, Agave's JIT and the proved VM on every case |
| `whole.py [programs] [jobs] [seed]` | Whole generated programs with loops, deep calls and long copies, and every kind of access at the ends of every region |
| `watch-hunt.sh [jobs]` | A live view of a running hunt |
| `demo.sh` | Token transfers with p-token and Token-2022 on all three VMs, side by side |

The hunt saves every disagreement to `finds/` as a case that can be run again on its own. It uses two
more scripts:

- [`split.py`](split.py) cuts the input of each generated case into several regions, some of them
  read-only and some with a gap behind them. That is how Agave gives a program its input: each
  account's data is a region of its own. The hunt runs every generated case with one region and with
  several.
- [`unmodeled.py`](unmodeled.py) compares the runs that reach a syscall that the specification does
  not have. It runs them again with a budget that ends at this syscall, and the state there has to be
  the same.

The generated programs of the hunt are short: at most 14 instructions, with a small stack.
`whole.py` runs programs that look more like real ones. [`programs.py`](programs.py) makes them, as
ELF files: up to ten functions that call each other, up to the limit of 64 calls and over it, each
with its frame on a stack of 256 KiB, with loops, read-only data and copies of up to 12,000 bytes.
Each input runs again with budgets around the units that it used. [`edges.py`](edges.py) makes one
program that does every kind of load, store and system call at every address near the start and the
end of each region.

Two kinds of cases are counted apart. Some generated function tables name a slot behind the end of the
program. No loader makes such a table, and Agave's JIT can panic on it. Where it panics, the hunt
compares only Agave's interpreter with the proved VM. Some damaged ELFs have become sBPF version 1 or
2, which our loader refuses.

For the real programs, [`inputs.py`](inputs.py) makes the regions as Agave makes them from an
instruction and its accounts. The scripts find the prebuilt programs and test ELFs in Cargo's registry
through [`crates.sh`](crates.sh).
