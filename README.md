<p align="center">
  <img src=".github/logo.svg" width="220" alt="A rattlesnake's tail, drawn in pixels">
</p>

<h1 align="center">rattlesnake</h1>

<p align="center">A Solana sBPF virtual machine whose interpreter is proved correct.</p>

## Mainnet replay evidence

[Audit 16 reconstructed Solana mainnet slots](research/mainnet-16/README.md) · 4,710 signed
transactions, 1,491 expected failures, and 16 matching archived bank hashes. Agave JIT
won all 60 paired comparisons against five hybrid candidates. The report includes raw
timings, receipts and an offline verifier. These runs used the hybrid bank harness.
The separate J3 compiler experiment below uses synthetic loops.

## J3 research preview

[Read the J3 results and reproduce the experiment](jit/README.md). This branch adds a
proved sBPF-to-x86-64 translation path and six fixed test programs. A shorter region lookup
reduced execution time on all three memory loops. The largest change was **16.91% less
time on the store loop** relative to the original J3 implementation. The mixed loop took
1.36% longer. The experiment measures synthetic programs on one machine.

The sections below describe the interpreter. Their Agave comparisons use a different harness.

## Interpreter

rattlesnake is written in [Rattle](https://github.com/anthropics/rattle), and its entry point
carries a theorem: for every program, input and compute budget, the interpreter stops exactly
where a formal specification of sBPF says it should, in the same state. Every build checks the
proof again. The specification is then tested against Agave, Solana's validator client, on
millions of runs with no difference. On every program we benchmark, the proved interpreter is
also faster than Agave's own interpreter.

## The theorem

From [`vm/src/lib.rt`](vm/src/lib.rt):

```rust
pub fn run(
    v3: bool, prog: &[u8], text: u64, funcs: &[Func], sys: &[u64],
    budget: u64, entry: u64, regs: [u64; 11], mem: Vec<Region>,
) -> Outcome
    ensures { result ≡ sbpf.run v3 prog.now text funcs.now sys.now budget entry regs mem }
```

`sbpf.run` is the specification, [`vm/specs/Spec.antt`](vm/specs/Spec.antt): about 900 lines of
AnTT, Rattle's logic, written from Anza's `solana-sbpf` and Agave's syscalls. The contract says
that the machine code returns the same `Outcome` as the specification: whether the program exits
or faults and why, and its registers, every byte of memory, the call frames, the compute units
used and the log.

The crate is `#![total]`, so the proof also shows that `run` always returns, never panics and
has no undefined behavior. `run_table` carries the same theorem for a function table that is
searched by halves, and `verify`, the load-time verifier, is proved against the specification's
verifier in the same way.

## What it covers

- sBPF versions 0 and 3: 64- and 32-bit arithmetic, byte swaps, `lddw`, jumps, loads and stores
  on memory regions with Agave's access checks, calls and returns with their frames, `callx`,
  and exact compute metering. Version 3 adds 32-bit jumps, relative calls, static syscalls and
  `callx` on `dst`.
- The verifier, for both versions.
- Eleven syscalls, with Agave's costs and checks: `abort`, `sol_panic_`, `sol_log_`,
  `sol_log_64_`, `sol_log_compute_units_`, `sol_log_pubkey`, `sol_memcpy_`, `sol_memmove_`,
  `sol_memset_`, `sol_memcmp_` and `sol_sha256`. A run that reaches any other syscall stops with
  `NotModeled`, and the tests count those runs apart instead of comparing them.

## Tested against Agave

A proof shows that the code matches the specification. It cannot show that the specification
matches Solana. So every case runs on Agave 4.3.2's interpreter, on Agave's JIT (which validators
run) and on rattlesnake, and the answers are compared in full: result, compute units, call depth,
a hash of all memory, and every log line.

The latest full check, with fresh seeds:

| Check | Runs | Differences |
|---|---:|---:|
| Bug hunt, generated programs and real programs, sBPF v0 | 8,500,000 | 0 |
| Bug hunt, generated programs, sBPF v3 | 8,000,000 | 0 |
| Generated cases with and without syscalls, v0 and v3 | 16,000 | 0 |
| SPL Memo, p-token, Token-2022 and Stake on generated instructions | 1,553 | 0 |
| ELF loader on damaged copies of real programs and test ELFs | 40,730 | 0 |
| lean-svm's nine example programs, compiled from Lean 4 to sBPF v3 | 18,000 | 0 |

The plain generated v0 cases are also checked against the answers of `solana-sbpf`'s own
interpreter. [`difftest/`](difftest) has every script.

## Speed

Millions of compute units per second, best of 7, on an AMD Ryzen 9 7950X3D under WSL2. "vs
interpreter" is rattlesnake's time over Agave's interpreter's, so below 1 is faster.

| Program | rattlesnake | Agave interpreter | Agave JIT | vs interpreter |
|---|---:|---:|---:|---:|
| SPL p-token | 138.7 | 105.8 | 198.0 | 0.76x |
| SPL Token-2022 | 118.6 | 115.2 | 238.3 | 0.97x |
| Stake | 118.2 | 115.6 | 259.7 | 0.98x |
| SPL Memo 3 | 286.3 | 223.5 | 675.7 | 0.78x |
| SPL Associated Token Account | 157.3 | 126.5 | 388.3 | 0.80x |
| Config | 182.4 | 142.6 | 298.3 | 0.78x |
| lean-svm Counter (v3) | 126.1 | 115.0 | 222.3 | 0.91x |
| lean-svm Vault (v3) | 217.3 | 157.1 | 269.4 | 0.72x |
| lean-svm Amm (v3) | 141.5 | 110.3 | 252.9 | 0.78x |
| lean-svm Lending (v3) | 148.3 | 110.0 | 246.2 | 0.74x |
| lean-svm DutchAuction (v3) | 146.3 | 111.2 | 244.0 | 0.76x |
| lean-svm BondingCurve (v3) | 145.5 | 108.8 | 247.2 | 0.75x |

Every speedup is in the proved code, and each one kept the theorem.
[`bench/README.md`](bench/README.md) has the method, the loops and what changed in each round.
The JIT compiles programs to native code, which no interpreter is meant to match.

## What is trusted

- **The specification.** It is checked against Agave by the tests above, not by proof.
- **Rattle.** Its proofs are about the compiler's intermediate representation, and its backend
  theorem carries them to the executable; its front end and proof checker are trusted. A
  program can still run out of stack or heap. Rattle's
  [threat model](https://github.com/anthropics/rattle/blob/main/rattle/docs/THREAT_MODEL.md)
  lists the rest.
- **The runner around the VM.** [`runner/`](runner) reads test cases and ELF files and prints
  the answers. It is written in Rattle's Rust dialect, so it is proved memory safe, but its ELF
  loader is not proved to match Agave's; the differential tests compare the two loaders instead.

## Layout

| Folder | What it holds |
|---|---|
| [`jit/`](jit) | J3 compiler, AnTT proofs, paired benchmark and raw measurements |
| [`vm/`](vm) | The interpreter (`src/lib.rt`), the specification (`specs/`) and the proofs (`proofs/`) |
| [`runner/`](runner) | The command-line runner: ELF loader, test-case reader, timing |
| [`agave/`](agave) | `agave-run`, a harness that runs the same cases on Agave 4.3.2's interpreter and JIT |
| [`difftest/`](difftest) | The case generators, the differential tests and the bug hunt |
| [`bench/`](bench) | The benchmarks |

## Building

You need x86-64 Linux with AVX2, [Bazelisk](https://bazel.build/install/bazelisk) installed as
`bazel`, Rust 1.97 or later, and Python 3.

1. Clone Rattle next to this repository, check out the commit we build with, and build its
   compiler as [its README](https://github.com/anthropics/rattle/blob/main/rattle/README.md)
   says:

   ```sh
   git clone https://github.com/anthropics/rattle
   git -C rattle checkout 3237c1496bb7566637d2bacf51c67d8c984d4e56
   ```

2. In this repository, check every proof and build the runner:

   ```sh
   bazel build //vm:vm //vm:vm.tests //runner:runner
   ```

   The build fails if any proof does not check.

3. Build Agave's harness and the case generator. `cargo fetch` also brings the prebuilt Solana
   programs and the test ELFs that the scripts read:

   ```sh
   (cd agave && cargo fetch && cargo build --release)
   (cd difftest && cargo fetch && cargo build --release)
   ```

4. Compare with Agave, and time it:

   ```sh
   difftest/run-v3.sh 3000 1        # 3,000 generated sBPF v3 programs
   difftest/hunt.sh 1 10000 8       # a short bug hunt on 8 cores
   difftest/demo.sh                 # token transfers on all three VMs, side by side
   bench/bench.sh                   # the speed table above
   ```

## Status

rattlesnake is a research project. It builds on Rattle, which is itself a research preview. It
is not affiliated with Anthropic, Anza or the Solana Foundation, it has not been audited, and it
is not meant to run in production.

## License

Apache License 2.0: see [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE).
