# ML-DSA-44 verification, proved in Rattle and compared with five libraries

> **Experimental.** Nobody outside has reviewed this. The proved check is not what Solana runs. [SIMD-0772](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0772-post-quantum-consensus-safety.md),
> which lets validators sign finalization votes with ML-DSA-44, is a draft, and nothing of it is live.

ML-DSA is the signature scheme of [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final), and ML-DSA-44 is its smallest size. Mike Kelly's library [rattle-mldsa](https://github.com/mikekelly/rattle-mldsa), with code ported from Cryspen's
[libcrux](https://github.com/cryspen/libcrux), has proofs for the two larger sizes. This folder has a patch that adds the verification of ML-DSA-44 signatures with its proof, and a comparison of the proved program with five libraries.
Most of the proof is Mike Kelly's, and the code is Cryspen's.

## Result

**The proof.** We added ML-DSA-44 signature verification to rattle-mldsa and proved it in [Rattle](https://github.com/anthropics/rattle): for every 1,312-byte public key, every 2,420-byte signature and every message and context, it returns
what ML-DSA.Verify (FIPS 204, Algorithm 3) returns, as that library writes the standard down in Rattle's proof language, with the two open-ended sampling loops capped at 2^64 passes. The proof adds no axioms.

**The comparison.** Five libraries on 13 code paths gave the same answers as the proved program: **13,612,860 random cases (8,372,344 to accept, 5,240,516 to refuse), 25,532 border cases and 195 published test vectors on every path, 0 differences.**

| Library | Version | Code paths that ran | Random cases | Border cases | Differences |
|---|---|---|---:|---:|---:|
| RustCrypto's `ml-dsa`, called as in Agave's open pull request [131](https://github.com/anza-xyz/agave-block-production/pull/131) | 0.1.3 | portable; the same compiled for this processor | 13,612,860 | 25,532 | 0 |
| Anza's draft `solana-ml-dsa`, pull request [248](https://github.com/anza-xyz/cryptography/pull/248) | commit `f2f4532` | portable; x86-64 without AVX; AVX2; AVX-512 without VL; AVX-512; compiled for this processor | 13,612,860 | 25,532 | 0 |
| Cryspen's `libcrux-ml-dsa` | 0.0.13 | portable; AVX2 | 13,612,860 | 25,532 | 0 |
| AWS's `aws-lc-rs` | 1.20.0, with `aws-lc-sys` 0.48.0 | AVX2; without AVX | 13,612,860 | 25,532 | 0 |
| nyk's [`fd-mldsa44`](https://github.com/0xNyk/fd-mldsa44) | commit `913ea32` | AVX-512 | 30,269,181 | 25,532 | 0 |

The 13,612,860 cases (`results/random.txt`) are part of the 30,269,181 that `fd-mldsa44` got in a longer run (18,615,300 to accept, 11,653,881 to refuse; `results/random-fd-mldsa44.txt`). The published vectors are the 15 of NIST ACVP that fit this function and all 180 of Wycheproof. As of
December 25, 2026, both pull requests are open, the second one as a draft. The table says that the answers were equal on these cases. It does not say that a library is right on all others.

## Speed

**The proved check is portable code, and its time is in the range of the other portable builds. The builds that use vector code for the whole check are about 2 to 7 times as fast.**

| Microseconds for one check | on core 5 | on core 3 |
|---|---:|---:|
| **the proved check**, portable | 67.4 | 62.8 |
| RustCrypto, built with the settings of Agave's pull request, portable | 81.2 | 78.6 |
| the same with `keccak` 0.2.4 instead of 0.2.2, which chooses vector code for Keccak by itself | 52.0 | 53.2 |
| RustCrypto, compiled for this processor | 80.5 | 80.0 |
| Anza's draft: portable; without AVX | 57.1; 59.1 | 58.9; 56.4 |
| Anza's draft: AVX2; AVX-512 without VL | 16.2; 12.7 | 13.9; 12.4 |
| Anza's draft: AVX-512; compiled for this processor | 10.3; 8.8 | 10.4; 9.2 |
| libcrux: portable; AVX2 | 67.5; 31.2 | 68.8; 31.9 |
| aws-lc: without AVX; AVX2 | 47.2; 14.1 | 49.0; 14.6 |
| fd-mldsa44: AVX-512 | 13.5 | 14.9 |

One series on December 25, 2026, on an AMD Ryzen 9 7950X3D (`results/speed.txt`): processor time in user mode on one core, the same 2,000 valid signatures with 40-byte messages for every path, with the reading of key and signature, best of 7 rounds. Another test
was running on the other half of the processor, so the numbers are rough. The settings of Agave's pull request are its profile `release-with-lto`, its `target-cpu` x86-64-v2 and the versions in its lock file. The compiler was Rust 1.100.1,
not the 1.99.1 that Agave names.

## What the statement means

This is the contract in `mldsa/src/ml_dsa_44.rt`, with the two lengths written out:

```
pub fn verify(verification_key: &[u8; 1312], message: &[u8], context: &[u8], signature: &[u8; 2420]) -> Result<(), VerificationError>
    ensures twin {
        fips.Verify fips.ML_DSA_44 verification_key.now (fips.BytesToBits message.now) signature.now context.now
            ≡ specs.verify_result result
    }
```

- There is no `requires`: the contract asks nothing of the caller beyond the types.
- `fips.Verify` is Algorithm 3 in the library's transcription of FIPS 204, [`fips204/specs/Fips204.antt`](https://github.com/mikekelly/rattle-mldsa/blob/5e0d88b5c39bbae434aeb791908c11a0920e0ad0/fips204/specs/Fips204.antt).
  Our patch does not change that file.
- `specs.verify_result`, in `mldsa/specs/Lib.antt`, translates the result. `Ok` is the standard's "true". The error for a context of more than 255 bytes is its ⊥. The three other errors are its "false".
- `≡` holds in both directions: what the standard accepts is accepted, and what it refuses is refused.
- `fips.BytesToBits message.now` is the message, a string of whole bytes. The standard also has messages with a number of bits that 8 does not divide. The function cannot take those.
- The statement covers every context, so also the two that SIMD-0772 names: `ALPENGLOW_PQF` for votes and `ALPENGLOW_PQ_POP` for the registration of a key.

To believe the statement, read these files, the transcription of FIPS 202 in [rattle-sha3](https://github.com/mikekelly/rattle-sha3) that SHAKE comes from, and `docs/SPEC-REVIEW.md`, the library's list of the places where its transcription
departs from the text of FIPS 204. The proofs need no reading: Rattle's checker reads them. After `build.sh`, the files are in `work/rattle-mldsa`.

Rattle does not use rustc. The proofs are about Rattle's intermediate code, and a theorem about its own backend carries them down to the x86-64 program, for programs without foreign code ([README](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md)).
This program has none, because the contract of a foreign function becomes an axiom ([threat model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md)).

## What this does not show

- **The standard in the proof is not NIST's text.** It is Mike Kelly's transcription of it, and we know of no outside review. The comparison is a test of the transcription too: libraries that other people wrote gave the same answers.
- **The cap is not in the standard.** RejNTTPoly and SampleInBall draw until they have enough values. In the proof they stop after 2^64 passes. Appendix C of FIPS 204 advises against a cap, and allows none below 298 and 121 passes. We know
  of no input that reaches ours.
- **No axioms does not mean that nothing is trusted.** You trust Rattle's front end, which "silently miscompiles some programs" according to its own
  [threat model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md), its proof checker, which is new, and its model of x86-64 and Linux, which is tested but not proved to match real
  systems. The threat model has the full list. Rattle calls itself a research preview.
- **Verification only, and pure ML-DSA only.** For ML-DSA-44 there is no key generation, no signing, no HashML-DSA, and no way to pass in a μ from outside.
- **The program around the function has no specification.** The test vectors run through `mldsacli`, which reads lines of text. It refuses 7 of Wycheproof's 180 cases, those with a key or a signature of the wrong length, before it calls the
  proved function. Passing published vectors is not a validation by NIST.
- **The proof claims nothing about time, memory or side channels.** A Rattle program can also abort when its stack or its heap runs out.
- **Mistakes planted in the proved code prove little.** We put in 34, one at a time, and the proof check refused each (`results/planted-proof.txt`). That means that the existing proof does not fit the changed code any more.
- **ARM did not run**, neither the NEON nor the SHA-3 code of these libraries.

## How the cases are made

When a byte of a good signature is changed, the comparison of hashes at the end fails, whatever else is wrong. Such cases say nothing about the other rules. The border cases are built so that one rule decides.

**The trick is a public key with t1 = 0.** In line 9 of Algorithm 8, w′ = A z − c t1·2^d is then A z, whatever the challenge c is. So the hash c̃ can be computed at the end, for any z and any hint. The signature is then right in everything,
or in everything except one rule: one coefficient of z too large by one, two hints in the wrong order, one unused byte that is not 0. The hash also checks the rounding of all 1,024 coefficients of w′. Keys of this kind are well-formed, so a
verifier has to accept these signatures.

- The border cases (`compare/gen/src/border.rs`) cover the norm of z at each of its 1,024 places, the bytes of the hint, the 44 steps of the rounding and its special case below q, contexts of every length up to 255 bytes and longer ones,
  messages of 0 to 100,000 bytes, unusual keys and wrong lengths. The random cases mix the same methods with an ordinary signer and with changed bytes.
- Every one of the 8,380,417 values that a coefficient of w′ can have before the rounding occurred in an accepted signature of the random run, at least once without a hint and at least once with one.
- How a case was made says what the right answer is. A plain reference written from the text of the standard (`compare/common/src/fips.rs`) had to agree on every case, and so had the proved program.
- We planted 24 mistakes in the reference, one at a time: a limit off by one, a missing rule, a wrong wrap. The border cases find 24 of 24 (`results/vectors-and-borders.txt`).
- We counted the instructions of every path to see that it ran the code in its name (`results/instructions.txt`).

`compare/python` has a second reference, with key generation and signing, in plain Python. Its author had read the library's specification before. It agreed with the proved program in 34,482 cases, 4,524 of them valid (`results/python.txt`). 19 of the valid ones
have the largest norm that is allowed, 10 have 80 hints, the most that are allowed, and 21 of the others have the smallest norm that is refused.

## Repeat it

You need x86-64 Linux with AVX2, git, gcc, curl, Python 3 and network access. The proofs:

    RATTLE_COMPILER=/path/to/rattle/rattle/build/rattle ./build.sh

This fetches Rattle and rattle-mldsa at fixed commits, applies the patch, builds the library and `mldsacli`, which checks every proof, counts the proving steps that got an axiom, and runs the test vectors. It needs Bazelisk as `bazel`, 10 GB
of free memory and 9 GB of disk, and took 6 minutes here (`results/proof.txt`). Rattle publishes no compiler. Without `RATTLE_COMPILER`, the script builds it by the steps in Rattle's README, which gives four to six hours on 12 cores with
32 GiB of memory for that. We have not run this part of the script, because we had built our
compiler before, by the same steps. It has the SHA-256 that rattle-mldsa's README names, and the script checks this.

The comparison, which needs rustup and 1 GB of disk, and takes 4 minutes:

    compare/build.sh
    compare/nyk.sh
    compare/compare.sh

`nyk.sh` needs a processor with AVX-512. Without one, leave it out: `compare.sh` runs what is there, and says what is missing. It also runs without the proved program. The random cases:

    compare/compare.sh random 60
    compare/compare.sh same

The one makes new cases for 60 seconds. The other makes the 13,612,860 of the table, which took 23 minutes here with 12 processes (`WORKERS=12`). A difference stops the script, and the case is kept.

The times, the instructions and the Python reference:

    compare/speed.sh
    compare/instructions.sh
    python3 -I compare/python/ref44.py work/mldsacli 1 24
    python3 -I compare/python/edge.py work/mldsacli 1 700

## Other proofs of ML-DSA

- [rattle-mldsa](https://github.com/mikekelly/rattle-mldsa) itself proves verification, key generation and signing for ML-DSA-65 and ML-DSA-87. Its `docs/CLAIMS.md` has the exact statements.
- [ml-dsa-fv](https://github.com/eth-act/ml-dsa-fv) (Lean 4, November 2026) proves that EVM bytecode computes ML-DSA.Verify for ML-DSA-44, against its own transcription of FIPS 204, for the empty context, with a bound on the gas.
- [libcrux-ml-dsa](https://github.com/cryspen/libcrux/tree/main/libcrux-ml-dsa): its README says that the portable and the AVX2 code for field arithmetic, NTT and serialization is formally verified.
- [mldsa-native](https://github.com/pq-code-package/mldsa-native): its README says that CBMC proves the absence of several classes of undefined behaviour in its C code, and that its AArch64 and x86-64 assembly is proved functionally correct in
  HOL Light. aws-lc takes its ML-DSA code from there.

## What is here

| | |
|---|---|
| `ml-dsa-44.patch` | the patch on rattle-mldsa at commit `5e0d88b`. It adds 342 lines of code, 742 of proofs and 44 of definitions to `mldsa/`; the rest is the test program, tests and documents |
| `build.sh` | checks the proofs and runs the test vectors |
| `compare/` | the cases, the reference, one small program for each library, and the scripts above. `cpufeatures-masked` is a copy of the crate `cpufeatures` that can hide features of the processor from Anza's draft |
| `results/` | the raw results of December 25, 2026 |
| `NOTICE` | whose work this is, and under which licenses: rattle-mldsa (MIT, Mike Kelly), libcrux (Apache-2.0, Cryspen) and the others |
