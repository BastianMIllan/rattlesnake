# agave

`agave-run`: the reference side of every comparison. It runs the same cases as
[`runner`](../runner) on Agave 4.3.2's own crates, that is `solana-sbpf` 0.23 with the syscalls
of `solana-syscalls` and a real `InvokeContext`, and prints its answers in the same format.

```sh
cargo fetch && cargo build --release      # target/release/agave-run
```

| Command | What it does |
|---|---|
| `agave-run cases.bin` | Runs generated sBPF version 0 cases |
| `agave-run v3 cases.bin` | Runs generated sBPF version 3 cases |
| `agave-run load elfs.bin` | Loads each ELF with Agave's loader |
| `agave-run exec prog.so inputs.bin` | Loads a program and runs it on each input |
| `agave-run show prog.so inputs.bin` | The same, followed by the accounts as the program left them |
| `agave-run time prog.so inputs.bin` | The same runs, timing only `execute_program` |
| `agave-run syscalls` | Prints the keys of the syscalls that the loader registers |

With `AGAVE_JIT=1`, every command runs programs on Agave's JIT instead of its interpreter.

`solana-program-binaries` is a dev-dependency only so that `cargo fetch` brings the prebuilt SPL
and Core BPF programs that the tests and benchmarks run.
