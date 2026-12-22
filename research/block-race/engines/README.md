# The engines

Every contestant is Agave 4.5.1 from crates.io plus patches. No source file of anybody else is copied into this repository: a folder holds only
the patches against the published crates (or against a commit of another repository) and the files that we wrote ourselves.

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
| `trjitt` | the same clocks; the adapter of its authors, moved from solana-sbpf 0.23 to 0.27.0 | 104 lines in 2 crates, 163 lines in the adapter |
| `rattlesnake` | the compiler (`sbpf-ceil`, mostly `src/jit/g2.rs`) and everything around it | about 3,200 lines in 11 crates, 12,300 lines in new files |

`files/*/src/prof.rs` and `files/sigt` hold the clocks and counters. They are the same in `agave` and `agave-next`; the others have a few more counters. Code that is switched off in the
race is still in the files of rattlesnake: they are the raced files, not cleaned up. Some comments point to notes that are not published.
Files that begin with "THROWAWAY prototype (unproved)" are exactly that.

## The other projects

`setup.sh` fetches them from their own repositories at these commits. Three routines of our own signature code (`rattlesnake/files/sig8`: decompression of a point, a square root and the chain of
multiplications for it) follow curve25519-dalek 4.1.3, whose licence is in `rattlesnake/LICENSE-curve25519-dalek`. The Jacobi symbol in `rsfast.rs` follows
`src/modinv64_impl.h` of libsecp256k1 (MIT), whose licence is in `rattlesnake/LICENSE-libsecp256k1`. The SHA-256 compression in the same file follows the x86 back end of the sha2 crate (MIT or Apache-2.0).
The two files `flat.rs` in `rattlesnake/files` do the work of functions in Agave's `bank.rs`, `transaction_processor.rs` and `account_loader.rs` in a shorter way and take some lines from them (about 80 of 730).

| project | commit | licence |
|---|---|---|
| [aeyakovenko/lean-svm-jit](https://github.com/aeyakovenko/lean-svm-jit) | `ec0f91e5554dedd1ac675e524960830e1af5ca2e` | Apache-2.0 |
| [aeyakovenko/sbpf](https://github.com/aeyakovenko/sbpf), only `src/lean_jit.rs`: the adapter of its authors. It is compiled in and can be chosen, but the race uses ours | `7cab76ec924d43ffaeb3dd5c3e71045959bfbf60` | Apache-2.0 |
| [emberian/trjitt](https://github.com/emberian/trjitt) | `07b430f6ffdf41b4d631d20aa6b7232373addcc5` | Apache-2.0, see its NOTICE |

- **trjitt** is a library written in Lean. Its authors name Lean 4.37.0-rc2. We had 4.36.0, and four proofs did not pass there:
  `trjitt/lean-4.36-proof-repairs.patch` repairs the proofs and names the older version. It changes no definition, so the machine code that
  trjitt makes for a program is not affected.
- **lean-svm-jit** and **trjitt** come with their own proofs about the code they make. We did not check these proofs, and nothing here says anything about them.
  Their speed inside another program than this one, or with another adapter, can be different.
- **lean-svm-jit is uneven here.** In 96 of the 128 raced blocks its programs ran 1.70 times as fast as Agave's, in the other 32 together 0.89 times, and in 14 blocks they were slower than Agave's.
  Mostly the same blocks were slow in every round: of the 14, ten were slower than Agave's in all ten rounds, three in nine and one in six. Our best explanation: when a memory check in its machine code fails, the program goes on in a slow path, and that costs about 2 microseconds each time. Without this loss we
  estimate 1.42x instead of 1.24x for all 128 blocks, level with trjitt. Whether the cause lies in the engine or in our adapter is open.
- If you maintain one of these projects and know a better setting or adapter: the race is easy to repeat, and we would like to correct it.

## Two remarks about the lists

- `lean-svm-jit/patch.sha256`: in the raced tree, `sbpf/Cargo.toml` named the folder of our copy of lean-svm-jit. Here it names `work/src/lean-svm-jit`, and the list has the
  SHA-256 of this version. That line is the only difference. With the old line in its place the program came out byte for byte like the raced one.
- `agave` and `agave-next`: the source trees that the list of fingerprints names (`../FINGERPRINTS.txt`) had been edited after the two programs were built: a
  counter for processor instructions, off by default, in `main.rs` and `raw.rs` of the replay program. The folder here has the files as they were when the programs were built. Built from them under the folder names of the day, both programs came out byte for byte like the raced ones.
