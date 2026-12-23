# runner

The command-line runner around the proved VM, for the differential tests and the benchmarks.
`bazel build //runner:runner` builds it as `bazel-bin/runner/runner`.

It is written in Rattle's Rust dialect, so it is proved memory safe, but it is not proved
correct: it reads files and prints answers. [`main.rt`](src/main.rt) reads test cases and prints
one answer line per case, in the same format as [`agave-run`](../agave). [`elf.rt`](src/elf.rt)
loads sBPF version 0 and 3 ELF files as Agave 4.5.1 does; the differential tests compare it with
Agave's loader on real programs and on damaged copies of them.

| Command | What it does |
|---|---|
| `runner cases.bin` | Runs generated sBPF version 0 cases |
| `runner v3 cases.bin` | Runs generated sBPF version 3 cases |
| `runner load elfs.bin` | Loads each ELF in the file and prints what it made of it, or why it refused it |
| `runner exec prog.so inputs.bin` | Loads a program and runs it on each input, with the memory Agave gives a program |
| `runner show prog.so inputs.bin` | The same, followed by the accounts as the program left them |
| `runner time prog.so inputs.bin` | The same runs, timing only the VM |

The case and answer formats are at the top of [`main.rt`](src/main.rt).
