# Tests of SIMD-0670, "ABIv1 invoke signed V2 syscall"

Whole transactions on a `Bank` of this engine. `programs/driver.c` is a program that carries out a list of steps from its instruction data: write, copy,
make a call into another program in one of the three ways, look at the results. So one program can do everything that a careless or hostile program could.

    cargo test --offline -- --nocapture --test-threads=1        # about a minute with 12 processors
    SIMD0670_SEEDS=4000 cargo test --offline with_the_feature   # more transactions by chance

* `src/rules.rs`: each sentence of the text and each mistake that a program can make, with the expected result.
* `src/model.rs`: transactions by chance. The same calls with the older system calls (C, Rust) and with the new one have to leave the same behind: result, units,
  log, inner instructions, return data, all accounts.
* `src/chain.rs`: the state hash of blocks; the activation at the start of an epoch, with programs that were deployed before; deployment; and transactions without
  the feature.
* `src/ways.rs`: the ways in which this engine runs a program (interpreter, the compiler of Agave, its own compilers, helpers, the shorter ways around them). The
  switches are read once in a process, so `tests/all.rs` starts the binary of this crate for each way and compares the lines. It also checks that the right one was at
  work: which code each program has or, in the ways with helpers and with code made on the spot, how many units each of them has run.

`tests/before.txt` was written by the engine as it was before the upgrade: unpack commit 13bfa09 somewhere else, copy this folder beside its `rattlesnake`, and

    for k in 0 1 2 3 4 5; do target/debug/simd0670 $k/6 200 3 without; done | grep -v "^#" | LC_ALL=C sort

One transaction in full: `RS_ROWS=text target/debug/simd0670 0/100 0 3`.

`programs/build.sh` makes the programs again (clang with the target sbf); the results are kept here, so the tests do not need it.
