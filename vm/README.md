# vm

The proved sBPF interpreter, its specification and its proofs. `bazel build //vm:vm
//vm:vm.tests` checks all of them.

| Path | What it holds |
|---|---|
| [`src/lib.rt`](src/lib.rt) | The interpreter: decoding, the in-place fast path, memory regions, calls and frames, the syscalls, the verifier, and `run`, `run_table` and `verify`, whose contracts are the theorem |
| [`specs/Spec.antt`](specs/Spec.antt) | The specification of sBPF versions 0 and 3 in AnTT: one step, a run, the verifier and the syscalls, written from `solana-sbpf` and Agave's syscalls |
| [`specs/Tests.antt`](specs/Tests.antt) | Small programs that the specification runs when it is checked, each pinning a rule that is easy to get wrong to the answer of `solana-sbpf`'s interpreter |
| [`proofs/`](proofs) | The answers to the goals that Rattle's tactic doesn't close alone, and the loops' invariants |

## Proofs

| File | Covers |
|---|---|
| [`Lib.antt`](proofs/Lib.antt) | The default tactic, and the modules below |
| [`Invariants.antt`](proofs/Invariants.antt) | Every loop's invariant and measure |
| [`Loops.antt`](proofs/Loops.antt) | The two loops of the theorem, `run_with` and `verify` |
| [`Reading.antt`](proofs/Reading.antt) | Reading the program's bytes |
| [`Memory.antt`](proofs/Memory.antt) | Loads and stores |
| [`Calls.antt`](proofs/Calls.antt) | Calls, returns and frames |
| [`Fast.antt`](proofs/Fast.antt) | The fast path: each in-place step leaves the state as the specification's `step` does |
| [`Syscalls.antt`](proofs/Syscalls.antt) | The syscalls and their copies |
| [`Sha.antt`](proofs/Sha.antt) | SHA-256 |
| [`Search.antt`](proofs/Search.antt), [`Order.antt`](proofs/Order.antt) | The function table: checking that keys ascend, and finding a key by halves |
| [`Bulk.antt`](proofs/Bulk.antt) | Copies done all at once, against the specification's byte-by-byte ones |
| [`Lists.antt`](proofs/Lists.antt) | Facts about lists that the tactic is given |
