# difftest

The differential tests: the same cases on Agave 4.3.2 and on the proved VM, every answer compared
in full (result or fault, compute units, call depth, a hash of all memory, and every log line).
They need [`agave-run`](../agave), the [`runner`](../runner), and the generator here:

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
| `watch-hunt.sh [jobs]` | A live view of a running hunt |
| `demo.sh` | Token transfers with p-token and Token-2022 on all three VMs, side by side |

The hunt saves every disagreement to `finds/` as a case that can be run again on its own. The
scripts find the prebuilt programs and test ELFs in Cargo's registry through
[`crates.sh`](crates.sh).
