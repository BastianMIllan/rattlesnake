<img src="../.github/banners/j3-benchmarks.png" width="100%" alt="J3 Benchmarks">

# J3 · Verified sBPF memory access on x86-64

How much of the cost of a guest load or store comes from finding its memory region?
We changed the x86-64 instructions used to look up a region and updated the AnTT proof
of that lookup. On a synthetic loop that reads and writes eight accounts, the new path
took **9.46% less time** in the median paired comparison against the original J3 path.

Both builds ran the same six fixed sBPF v0 programs. The results below measure
Rattlesnake against itself. They tell us where to look next in a full replay.

## C218 results

| Synthetic loop | Original (ms) | New (ms) | Median paired change | Pairs with lower time |
|:--|--:|--:|--:|--:|
| Arithmetic | 37.904 | 37.900 | +0.06% | 6/12 |
| Branch | 37.483 | 37.694 | +0.82% | 4/12 |
| Mixed | 94.628 | 96.195 | +1.36% | 3/12 |
| Load | 279.738 | 239.913 | −14.36% | 12/12 |
| Store | 415.360 | 345.644 | −16.91% | 12/12 |
| Eight accounts | 337.867 | 303.612 | −9.46% | 12/12 |

Each time column is a median. We compute `100 × (new / original − 1)` within each
pair and then take the median of the 12 percentages. This can differ from dividing
the two time columns. Negative means less time. All 144 measurements are in the
[raw CSV](bench/results/c218.csv).

The eight-account reductions ranged from 5.23% to 13.38%. Median reductions were
9.07% on CPU 18 and 9.68% on CPU 24. All three memory loops improved in every pair.
The other loops had small increases in paired time. The experiment cannot attribute
those changes to a particular cause. These are repeated runs on one host.

### What changed

J3 packs the guest bytes into a buffer, describes each region with a 64-byte row
and maps each 8 KiB page to a candidate row. Both builds already use a page index
and branchless selection between adjacent rows. Two details changed in
[`look`](specs/Native.antt) relative to [original J3](https://github.com/BastianMIllan/rattlesnake/commit/0343b14ca54277b92c35b461f3877838800447bb).

1. An x86-64 indexed load scales the page number by eight as part of the addressing mode.
2. `LEA` computes the adjacent row address while preserving the flags from the comparison.
   `CMOV` selects that row when the access starts at or beyond its first byte. The old
   sequence built a mask and added the resulting offset.

The read and write paths still check the access width against the region's permitted end.
The store limit for a read-only region is its start. An access the native path cannot handle
must leave the right state and compute budget for the interpreter to resume.

### What the proof covers

Start with [`run_accounts`](src/lib.rt) and its contract against `sbpf.run` on
`specs.accounts_bench` with the memory represented by `specs.memory_of`. The native path
specializes code for the fixed program at build time. If the layout check fails, the wrapper
runs the interpreter. Otherwise it runs native blocks and finishes through the interpreter.

- [Run.antt](proofs/Run.antt) contains `entry-math`, `pick-at` and `look-ok`, including the row boundary.
- [Rows.antt](proofs/Rows.antt) and [Table.antt](proofs/Table.antt) describe the memory representation.
- [Whole.antt](proofs/Whole.antt) connects the native result to interpreter resumption.
- [Spec.antt](../vm/specs/Spec.antt) defines the reference semantics.

The theorem concerns the represented memory and the sBPF specification. The benchmark's
unconfined fixture builder, clock and reporting code sit outside that equivalence claim.
The native entry points here cover fixed programs. General deployment of arbitrary ELF
programs and agreement with Agave require separate validation.

## Check the published data

From the repository root, with Python 3.9 or later, run

```sh
python3 jit/bench/compare.py --published
```

This verifies the archived CSV's SHA-256, checks pairs and run order, compares recorded
end states across builds and recomputes the table. It cannot establish how the data was
collected. Rebuilding and running both programs exercises the interpreter checks and proofs.

## Rebuild and measure

Use a full Git clone of this branch and x86-64 Linux with AVX2, Bash, Git, tar, Python 3.9+
and Bazelisk as `bazel`. Follow [the project's toolchain instructions](../README.md#building)
through step 1. Build [Rattle at the pinned revision](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle)
in a sibling checkout. The J3 comparison needs no RPC or Agave build.

[prepare.sh](bench/prepare.sh) reads the current commit into two temporary directories.
It takes just `jit/specs/Native.antt` and `jit/proofs/Run.antt` from `0343b14` for the
original arm. This keeps the paired harness identical. The historical harness used a
different sampling method. The script leaves both source trees available for inspection.

```sh
set -eu
out=$(bash jit/bench/prepare.sh)
for arm in original indexed; do
  (cd "$out/$arm" && bazel build -c opt //jit/bench:bench)
done
python3 jit/bench/compare.py \
  --original "$out/original/bazel-bin/jit/bench/bench" \
  --indexed "$out/indexed/bazel-bin/jit/bench/bench" \
  --pairs 12 --out "$out/run.csv"
python3 jit/bench/compare.py --verify "$out/run.csv"
```

The default uses one permitted logical CPU. To repeat the two-CPU design, pass
`--cpus 18 24` to the measurement command, substituting two available CPU IDs.
Choose a pair count divisible by twice the number of CPUs. The output path must be new.

### Measurement boundary

- AMD Ryzen 9 7950X3D, Ubuntu under WSL2. Six pairs per logical CPU, three in each order.
  Each arm starts a fresh process and runs six loops in fixed order, 50 million iterations
  apiece. No forced cache flush. The two placements are on the same machine.
- Before timing the pairs, both builds run the six programs against the interpreter.
  Each timed result must match that reference on successful exit, return value, all 11
  registers, program counter, compute units and a 64-bit memory checksum. A checksum
  comparison is weaker than a byte-by-byte comparison.
- [The timer](bench/src/main.rt) covers the `jit::run_*` call, including the wrapper's
  layout check, native execution, state reconstruction and interpreter completion.
  Process startup, fixture creation, packing, the first layout preflight, compilation,
  end-state checksumming and output are outside the timer.
- The store loop mixes loads and stores on a 4 KiB input. The accounts loop follows
  pointers into eight 1 KiB data regions with 10 KiB unmapped gaps and intervening metadata.
- For C218 we invoked the pinned Rattle compiler directly using prebuilt library inputs.
  Both arms passed the VM and JIT proof checks and the `-O3 --whole-program` verdict.
  The Bazel recipe above uses the repository targets. A fresh Bazel bootstrap has yet
  to be independently reproduced. Binary digests identify the measured artifacts.

| Artifact | SHA-256 |
|:--|:--|
| Rattle compiler | `f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0` |
| Original | `6402c90ef59a249168daf027e7339f1ed0d8d15d505cd81e7250d96f2853570a` |
| Indexed load + CMOV | `d03fc385c23d30f92ea21441502cb1e2d1bc6312e44b30cf0f2bc98b14d796fe` |

## Where we need help

Can adjacent accesses share a region lookup while preserving the exact faulting instruction,
writes already performed and remaining compute budget? A useful test case would place
one store just inside a writable region and the next across its boundary, then vary
the budget at each instruction. We also welcome independent measurements on other CPUs.
Please include the commit, toolchain, CPU model and affinity, raw CSV and any regressions
in a [GitHub issue](https://github.com/BastianMIllan/rattlesnake/issues).

**Separate replay context.** In experiment C212 a different hybrid engine took 8.06%
longer than Agave JIT in the median of 12 paired runs across 16 sparsely reconstructed
mainnet slots (483398302–483398317, 4,710 signed transactions including 1,491 failures).
That experiment included startup and shutdown and used Agave for most calls. The hybrid
worker and replay inputs are outside this release. Measuring J3 on complete blocks from
independently restored parent state remains an open goal.
