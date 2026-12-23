# agave

`agave-run`: the reference side of every comparison. It runs the same cases as
[`runner`](../runner) on Agave 4.5.1's own crates, that is `solana-sbpf` 0.27 with the syscalls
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
| `agave-run config` | Prints the settings of the virtual machine |

With `AGAVE_JIT=1`, every command runs programs on Agave's JIT instead of its interpreter.

`solana-program-binaries` is a dev-dependency only so that `cargo fetch` brings the prebuilt SPL
and Core BPF programs that the tests and benchmarks run.

## Settings

The settings are those of mainnet. [`v4_5.rs`](src/v4_5.rs) lists every feature that Agave's runtime
asks for, with its state on 21 December 2026, in the last of the blocks that
[`research/block-race`](../research/block-race) replays. Agave's own functions make the rest from this list:
`create_program_runtime_environment` makes the settings of the virtual machine and registers 39
syscalls, and `create_vm` lays out the memory.

The harness calls the virtual machine, not the loader around it. So a run has no accounts, only the
memory that they would take, and what the loader does before and after a run is not part of the
comparison:

- It charges compute units for a heap of more than 32 KiB.
- After a fault it charges all units that are left.
- When a program stores behind the end of an account's data, it can make the account longer. The
  harness reports an access violation there, as the specification says.

## Agave 4.3.2

[`4.3/Cargo.toml`](4.3/Cargo.toml) builds the same source on Agave 4.3.2 with `solana-sbpf` 0.23, as
`4.3/target/release/agave-run`. The speed tables were measured against this version, so
[`bench/`](../bench) uses it. It has no feature but `virtual_address_space_adjustments`. What
differs between the two versions is in [`v4_5.rs`](src/v4_5.rs) and [`v4_3.rs`](src/v4_3.rs).
