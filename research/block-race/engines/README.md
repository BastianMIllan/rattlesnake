# The engines

Every contestant is Agave 4.5.1 from crates.io plus patches. No source file of anybody else is copied into this repository: a folder holds only
the patches against the published crates (or against a commit of another repository) and the files that we wrote ourselves.
The files are older than the name Fang: `rattlesnake` is Fang, and `rattlesnake-engine` is its compiler alone.

| in a folder | what it is |
|---|---|
| `crates.txt` | the crates that are changed, with version and the SHA-256 of the published package |
| `patches/DIR.patch` | our changes to this crate. They are applied without any tolerance (`patch -F0`) |
| `files/DIR/` | our own new files for this crate, and our own small crates |
| `replay.patch`, `replay-files/` | what this contestant changes in the replay program (`../replay`) |
| `jemalloc.patch` | the control with Agave's own allocator |
| `patch.sha256`, `bank.sha256` | every file of the finished source trees that the raced program was built from. `setup.sh` compares each file |

## What is changed

| contestant | changed | by how much |
|---|---|---|
| `agave` | clocks around programs and around signature checks | 7 lines in 2 crates |
| `agave-next` | the same clocks; solana-sbpf 0.32.0 in place of 0.27.0, and what the other crates need for its new interface | about 150 lines in 7 crates |
| `lean-svm-jit` | the same clocks; our adapter that puts the engine behind solana-sbpf 0.27.0 | 85 lines in 2 crates, a new file of 927 lines |
| `trjitt` | the same clocks; the adapter of its author, moved from solana-sbpf 0.23 to 0.27.0 | 104 lines in 2 crates, 163 lines in the adapter |
| `rattlesnake` | the compiler (`sbpf-ceil`, mostly `src/jit/g2.rs`) and everything around it | about 3,200 lines in 11 crates, 12,300 lines in new files |
| `agave-parrot`, not in the race ([below](#the-branch-parrotperf)) | the same clocks; Anza's branch `parrot/perf` of solana-sbpf in place of 0.27.0, and what the other crates need for its interface | about 130 lines in 7 crates |

`files/*/src/prof.rs` and `files/sigt` hold the clocks and counters. They are the same in `agave`, `agave-next` and `agave-parrot`; the others have a few more counters. Code that is switched off in the
race is still in the files of rattlesnake: they are the raced files, not cleaned up. Some comments point to notes that are not published.
In comments "rival" means one of the other engines, and `authors.py` is a script of ours that is not here.
Files that begin with "THROWAWAY prototype (unproved)" are exactly that.

## The other projects

`setup.sh` fetches them from their own repositories at these commits. Three routines of our own signature code (`rattlesnake/files/sig8`: decompression of a point, a square root and the chain of
multiplications for it) follow curve25519-dalek 4.1.3, whose licence is in `rattlesnake/LICENSE-curve25519-dalek`. The check of a single signature with half-size scalars (`verify_h4`, off in the race) uses the method of
Antipa, Brown, Gallant, Lambert, Struik and Vanstone, "Accelerated Verification of ECDSA Signatures" (2005), and of later work. The tests of `sig8` are not in this folder. The Jacobi symbol in `rsfast.rs` follows
`src/modinv64_impl.h` of libsecp256k1 (MIT), whose licence is in `rattlesnake/LICENSE-libsecp256k1`. The SHA-256 compression in the same file follows the x86 back end of the sha2 crate (MIT or Apache-2.0).
The two files `flat.rs` in `rattlesnake/files` do the work of functions in Agave's `bank.rs`, `transaction_processor.rs` and `account_loader.rs` in a shorter way and take some lines from them (about 80 of 730).

| project | commit | licence |
|---|---|---|
| [aeyakovenko/lean-svm-jit](https://github.com/aeyakovenko/lean-svm-jit) | `ec0f91e5554dedd1ac675e524960830e1af5ca2e` | Apache-2.0 |
| [aeyakovenko/sbpf](https://github.com/aeyakovenko/sbpf), only `src/lean_jit.rs`: the adapter of its authors. It is compiled in and can be chosen, but the race uses ours | `7cab76ec924d43ffaeb3dd5c3e71045959bfbf60` | Apache-2.0 |
| [emberian/trjitt](https://github.com/emberian/trjitt) | `07b430f6ffdf41b4d631d20aa6b7232373addcc5` | Apache-2.0, see its NOTICE |
| [anza-xyz/sbpf](https://github.com/anza-xyz/sbpf), branch `parrot/perf`, only for `agave-parrot` | `927ed7ed277d29e9d920554a37941e318399f49b` | Apache-2.0 |

- **trjitt** is a library written in Lean. Its author names Lean 4.37.0-rc2. We had 4.36.0, and six proofs in four files did not pass there:
  `trjitt/lean-4.36-proof-repairs.patch` repairs the proofs and names the older version. It changes no definition, so the machine code that
  trjitt makes for a program is not affected.
- **lean-svm-jit** and **trjitt** come with their own proofs about the code they make. We did not check these proofs, and nothing here says anything about them.
  Their speed inside another program than this one, or with another adapter, can be different.
- **lean-svm-jit is uneven here.** In 96 of the 128 raced blocks its programs ran 1.70 times as fast as Agave's, in the other 32 together 0.89 times, and in 14 blocks they were slower than Agave's.
  Mostly the same blocks were slow in every round: of the 14, ten were slower than Agave's in all ten rounds, three in nine and one, almost level, in four. With the adapter of its authors all 14 were slower than Agave's too, and two more
  (4 rounds, `LEANA` in [`pages.jsonl`](../results/after-the-race/pages.jsonl), every block with its median), so our adapter does not seem to be the main reason. Two things can cost time there, and the engine counts both. The numbers in brackets are
  from the checking run of all 192 blocks, with the warm-up and the first compiling (`batches` and `deopts` in the line `f-LEAN` of [`checks.jsonl`](../results/checks.jsonl)).
  - **Compiling (253,186 batches).** In its lazy mode the raced version keeps at most 4 MiB of machine code per program (`ARENA_CAP_BYTES`). When this space is full, it drops the code of the program and compiles it
    again piece by piece, if need be inside the clock. After the race we compared two builds that differ in this one number, on the 64 open blocks (4 rounds on a busy machine, the second of two replays in one process). With 64 MiB
    the programs ran 1.29 times as fast as with 4 MiB [1.17, 1.53]. With 4 MiB they were slower than Agave's in 8 of the 64 blocks, with 64 MiB in none. One program needs 9.7 MB there, the only one above the limit: inside the clock
    it was compiled in 50,729 batches with 4 MiB, and not at all with 64 MiB ([both against Agave](../results/after-the-race/lean-code-limit.txt), [against each other](../results/after-the-race/lean-code-limit-against-4.txt)).
    In a later run of all 192 blocks with the settings of the race, made for counting and not for times, 163,740 of the 253,186 batches fell inside the clock, 156,091 of them for this one program; that run is not in this folder.
  - **Failed checks (987,865).** The engine joins the checks of several memory accesses. If a joined check fails, the program leaves the fast code for one block. In the same test this happened 169,833 times inside the clock with
    either limit. We did not measure what it costs.

  We did not repeat the test on the raced blocks. The race has the engine as its authors published it. The larger limit is an experiment of ours, not a setting of the engine; with it lean-svm-jit would probably have been
  faster in the race. The raced commit is also not the one that the authors' fork of solana-sbpf names (`423fc4a`), which we have not measured.
- If you maintain one of these projects and know a better setting or adapter: the race is easy to repeat, and we would like to correct it.

## The branch parrot/perf

`agave-parrot` came after the race. solana-sbpf has two compilers: its normal JIT, and parrot, which copies finished pieces of machine code and patches a few fields in them. Release 0.32.0 has both; in the race it ran with its
normal JIT. [`parrot/perf`](https://github.com/anza-xyz/sbpf/tree/parrot/perf) is an experimental branch of Anza that works on parrot. It calls itself 0.29.0 and has seven commits of its own. On 22 December 2026 it lacked 39 later commits of the
main branch, and with them two speed-ups that 0.32.0 has: #340 for parrot and #358 for the normal JIT.

`./setup.sh agave-parrot` fetches the branch at the commit above and builds it into Agave. In the branch itself only the clock of the race is new. The contestants `agave-parrot` and `agave-parrot-jit` are the same program with
other settings:

| setting | meaning | `agave-parrot` | `agave-parrot-jit` |
|---|---|---|---|
| `PAR_ENGINE` | `parrot`, `jit` (the normal JIT of the branch) or `interpreter` (the one that parrot builds) | `parrot` | `jit` |
| `PAR_NOOP` | random no-ops in the machine code: one per so many instructions, 256 in Agave, 0 for none | 0 | 0 |
| `PAR_BLIND=0` | constants of a program are not hidden; only the normal JIT looks at this setting | not set | 0 |

Both run without these protections because we wanted the fastest setting of the branch. On the 64 open blocks parrot without no-ops was 1.02 times as fast as with them [0.94, 1.06] (6 rounds; these lines are not in this folder).
On the raced blocks, both series together, parrot was 0.96 times as fast as Agave [0.91, 1.03], and 0.94 times inside programs [0.90, 0.99] ([table](../results/after-the-race/parrot-both-series.txt)). The normal JIT was
1.02 times as fast as Agave [0.98, 1.13] ([table](../results/after-the-race/parrot-and-its-jit.txt)). `NEXT_PARROT=1` makes `agave-next` use the parrot of 0.32.0; we have not measured that on the raced blocks.

The program stops if the feature `virtual_address_space_adjustments` is off, because the branch has no gaps between stack frames. It is on in all blocks here. If Anza deletes the branch, a clone may lack the commit; then
`git fetch origin 927ed7ed277d29e9d920554a37941e318399f49b` in `work/src/anza-sbpf` may still get it.

## Two remarks about the lists

- `lean-svm-jit/patch.sha256`: in the raced tree, `sbpf/Cargo.toml` named the folder of our copy of lean-svm-jit. Here it names `work/src/lean-svm-jit`, and the list has the
  SHA-256 of this version. That line is the only difference. With the old line in its place the program came out byte for byte like the raced one.
- `agave` and `agave-next`: the source trees that the list of fingerprints names (`../FINGERPRINTS.txt`) had been edited after the two programs were built: a
  counter for processor instructions, off by default, in `main.rs` and `raw.rs` of the replay program. The folder here has the files as they were when the programs were built. Built from them under the folder names of the day, both programs came out byte for byte like the raced ones.
