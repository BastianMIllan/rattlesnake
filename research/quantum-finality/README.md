# SIMD-0772's finality rule as a program, with its safety argument proved in Rattle

> **Experimental.** Nobody outside has reviewed this, and no validator runs it. [SIMD-0772](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0772-post-quantum-consensus-safety.md)
> is a draft, and nothing of it is live.

**`pqfinal` is a program that gets validator records and ML-DSA-44 votes, and prints the blocks that are directly final by the post-quantum rule of SIMD-0772. We proved for every input that what it prints is the answer of the written rule. We also proved the
SIMD's safety argument for this program: two complete runs that begin with the same epoch and the same record never print conflicting blocks, if the records come from replay, honest validators keep the voting rule, no vote is forged, and less than 20%
of the stake is faulty.** The proofs add no axioms.

The rule and the argument are the work of the SIMD's authors, Charlie Li and Ashwin Sekar. Here a machine checks the argument, and it is tied to a program, down to the lines that the program prints.

Alpenglow's certificates are made of BLS signatures, which a large quantum computer could forge. So the SIMD adds one more vote for finalized blocks, signed with ML-DSA-44. A client may call a block directly final if the accounts with valid
votes for it, its direct proof, have at least 60% of the stake twice: in the record of the block's epoch and in the record of the next one. A record is the list of the admitted vote accounts with their stakes and keys. Only accounts that are in both records count, and
each one counts once. The ancestors of a directly final block are final, too. `pqfinal` does not print them, because it does not know the chain.

If an epoch has no direct proof, the client reports nothing for later epochs. In the SIMD, a proof that arrives late can still fill the gap. `pqfinal` reads one finished file, so for it the reports end there.

## What is proved about the program

`pqfinal < FILE` reads its input to the end. For every input, a run that ends does one of these:

- If the input is a valid file, it prints the line `final SLOT ID` for each block that the rule reports, in this order and nothing else, and exits with 0. The rule is `run` in [`Rule.antt`](proof/rule/specs/Rule.antt), 123 lines with comments. The
  rule reports nothing more after a record in which an address stands twice or that has no stake.
- If not, it prints nothing and exits with 2.
- If a read or a write fails, it exits with 1. What it has printed until then is the beginning of the right output, and its last line can be cut off. The safety theorem below is only about runs that end with 0.

It never panics, and no sum overflows. It can still abort when memory or stack runs out: Rattle's theorem about its backend allows a stack overflow at any call. The computation between reading and writing is proved to end. That the whole
program ends is not proved.

It checks signatures with the ML-DSA-44 verification of [`../quantum-signatures`](../quantum-signatures), which is proved against FIPS 204 as Mike Kelly's library rattle-mldsa writes that standard down. That page names its limits.

The proofs are about Rattle's intermediate code, and a theorem about Rattle's own backend carries them down to the x86-64 program, for programs without foreign code. This program has none.

## The safety theorem as it stands in the code

From [`proof/cli/specs/Safety.antt`](proof/cli/specs/Safety.antt):

```
no_conflict-claim =
    (w : World) (E : ℕ) (r : List Account) (one two : List Shown) (input input₂ output output₂ : List ℕ)
    → Ran input output → file input ≡ some (E, r, one)
    → Ran input₂ output₂ → file input₂ ≡ some (E, r, two)
    → HonestRule w
    → RecordsFromReplay w E r one → RecordsFromReplay w E r two
    → NotForged w E r one → NotForged w E r two
    → FaultyBelow20 w E r one → FaultyBelow20 w E r two
    → (b c : Block) → Printed output b → Printed output₂ c
    → OneChain w b c × (b.slot ≡ c.slot → b ≡ c)
```

- `Ran input output`: a complete run. `pqfinal` has read `input`, has printed `output`, and has ended with exit status 0.
- `file input ≡ some (E, r, one)`: the input is a valid file that begins in epoch `E` with the record `r`. What it shows for the epochs from there on is `one`. The second file may show other blocks, votes and
  epochs, in `two`. Assumptions 1, 3 and 4 below are asked of what each file shows.
- `Printed output b`: the line for block `b` stands in the output.
- The last line: one of the two blocks is an ancestor of the other, or they are the same block. In one slot they are the same block.
- `w : World` is the chain and the validators as they really are, which no client sees. Built into it: a block ID has one parent, a parent has a smaller slot, replay is deterministic, and the record of epoch E + 1 depends on nothing after
  the start of epoch E.

The same theorem is proved for the rule without a program (`one_chain-claim` in [`World.antt`](proof/one_chain/specs/World.antt)) and for two calls of the library function `client::run` ([`two_runs`](proof/two_runs/src/lib.rt)). Both cover
the ancestors of the reported blocks, too.

## The four assumptions

They spell out what the SIMD's proof assumes. The exact words are in [`World.antt`](proof/one_chain/specs/World.antt).

1. **`RecordsFromReplay`.** The record that a client gets for epoch E + 1 (the accounts with their stakes and keys, in the same order) is the one that replay computes on the chain of a block that it accepts in epoch E.
2. **`HonestRule`.** The next post-quantum vote of an honest validator is for the block of its last one or for a descendant of it, also after a restart.
3. **`NotForged`.** Every valid vote in an accepted proof was cast by the vote account that it names, or that account counts as faulty for both records that the proof is checked with. This is where the strength of ML-DSA-44 and the SIMD's rule of unique keys
   come in.
4. **`FaultyBelow20`.** In every record that is used, validators that break the voting rule or whose key is stolen, however late, have less than 20% of the stake.

[`proof/example`](proof/example/proofs) has three examples about them, with six ML-DSA-44 signatures under test keys that the proof checker itself verifies. The statements are in [`Limits.antt`](proof/one_chain/specs/Limits.antt).

- The four can hold together, even if the two clients are shown different things, a faulty account has signed two blocks of one slot, and the record changes with the epoch.
- 20% is the limit. With exactly 20% faulty stake and everything else in place, two clients can report two different blocks for one slot.
- The theorem needs the rule that reporting stops after an epoch without a proof. This is an example about the theorem. It says nothing about whether such a case can come about on Solana.

## What this does not show

- **Nothing here is live.** The SIMD was merged into its repository on December 23, 2026, with the status "Draft". We follow the text of [that commit](https://github.com/solana-foundation/solana-improvement-documents/blob/22a89cbdb526db9f08ec05e5cc3f813ade5e5568/proposals/0772-post-quantum-consensus-safety.md).
- **With 20% faulty stake or more, nothing is promised.** The second example above shows why.
- **A validator that has lost its last vote can count as faulty.** The SIMD lets it vote again once it sees a directly final block with no gap in the epochs before it. If this next vote does not build on the lost one, the validator belongs to the 20% here.
- **The program does not read the chain or the network.** It gets records and votes in a file, in a format of ours. It trusts the first epoch and the first record in it, and the theorem says nothing about two clients that begin differently.
- **It does not check that keys are unique.** If two accounts of a record have the same key, one signature can count for both. The SIMD leaves this check to the selection of the admitted accounts.
- **The strength of ML-DSA-44 is assumed**, not proved.
- **A break of Ed25519 is not covered.** The SIMD is meant for the case that BLS breaks first, or that the accounts that control stake and votes have already moved to stronger signatures. If Ed25519 breaks while it still authorizes stake
  changes, the stakes in the records can no longer be trusted.
- **The rest of the SIMD is missing:** the registration of keys, the selection of accounts, how votes travel, the activation, and whether blocks become final at all. Alpenglow's own finality is not covered either.
- **An epoch is slot / 432,000.** Clusters that begin with shorter warm-up epochs do not fit.
- **No axioms does not mean that nothing is trusted.** You trust that our `Rule.antt` and `World.antt` say what the SIMD says. You also trust Rattle's front end, which "silently miscompiles some programs" according to its own
  [threat model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md), its proof checker, which is new, and its model of x86-64 and Linux. The threat model is
  a summary, and [its details page](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL_DETAILS.md) has the full assumptions and the known issues. Rattle calls itself a research preview.
- **All votes are test data.** We made the keys, the votes and the blocks. Six of the test files use the stakes of mainnet's epoch 1124, but no validator signed anything here.

## The tests

The proofs cover every input. The tests ask whether the rule and the file format were written down as they were meant (`results/build.txt` has all of it).

- `tests/check.py` gives the program 3,031 files and compares three answers for each: the one that is known from how the file was made, the one of the rule in plain Python with another signature check, and the one of `pqfinal`. Among them are the 690
  stakes of epoch 1124 with 58 to 690 votes, files with exactly 60% and with one lamport less, wrong slots, contexts and keys, and 3,000 random files over one to three epochs. There was no difference.
- `tests/mistakes.py` plants 44 mistakes in the code and in the statements, one at a time, such as "50% is enough" or "nothing is asked of the faulty stake that the second run sees". The proof check refused each. That means that the proofs do
  not fit the changed text any more, not that every possible mistake would be found.

## Repeat it

You need x86-64 Linux with AVX2, git, gcc, Python 3, Bazelisk as `bazel`, network access, 11 GB of free memory and 9 GB of disk.

    RATTLE_COMPILER=/path/to/rattle/rattle/build/rattle ./build.sh

This fetches Rattle and rattle-mldsa at fixed commits, applies the [patch](../quantum-signatures/ml-dsa-44.patch) for ML-DSA-44, checks every proof, counts the proving steps that got an axiom (0 of 120), and runs the tests. It took 9
minutes here, with Bazel's downloads already on the disk. Rattle publishes no compiler. Without `RATTLE_COMPILER`, the script builds it by the steps in Rattle's README. This needs rustup, too, and Rattle's README gives four to six hours on 12 cores with 32 GiB of memory for it. We have not run this part of the script, because we had
built our compiler before, by the same steps. The script checks its SHA-256.

The SHA-256 of our `pqfinal` is in `results/build.txt`. It was the same in each of our builds; the file shows one of them. Try it yourself:

    work/pqfinal < work/cases/stakes-60-percent.bin

The input, with all numbers little-endian ([`File.antt`](proof/cli/specs/File.antt)):

    "PQFINAL1"   u64 first epoch   RECORD of this epoch
    u32 count of epochs, and for each:   RECORD of the next epoch
        u32 count of blocks, and for each:   u64 slot   [u8; 32] block ID
            u32 count of votes, and for each:   u32 place of the account in the record of the block's epoch   [u8; 2420] signature
    RECORD:   u32 count of accounts, and for each:   [u8; 32] vote account   u64 stake   [u8; 1312] key

## Other proofs

- [solana-pq-formal-proofs](https://github.com/0xNyk/solana-pq-formal-proofs) by nyk (Lean 4) came before this. For SIMD-0772 it proves in a model that two quorums of 60% share an honest validator if less than 20% of the stake is
  Byzantine, and that blocks with direct proofs lie on one chain: two in one epoch, two in neighbouring epochs, also when keys change, and one per epoch over any run of epochs without a gap. It also has stake tables in which two quorums share no honest validator, if only one epoch counts or if an epoch is skipped. Its README says that this module models the
  draft at commit `2d40958`, before the version that was merged.
- [simd-0772-verifier](https://github.com/0xNyk/simd-0772-verifier) by nyk (Rust) is a verifier for the merged version, with tests. It covers parts that are missing here: the registration of keys, the format of the votes, unique keys, and
  proofs that arrive late.
- [Crust](https://github.com/Solizardking/Crust/tree/main/crypto-notes/research/simd-0772-pq-finality-evidence) has 16 statements about the counting rule of the SIMD that Lean has checked, among them the overlap of two quorums. It says
  itself that this is the counting core of the argument, not the SIMD's safety proof.
- [solana-alpenglow-safety-lean4](https://github.com/EuclidProofs/solana-alpenglow-safety-lean4) by EuclidProofs (Lean 4) is about Alpenglow's own finality, SIMD-0326: 25 theorems on quorums, on the safety of its two paths and on the
  stake that liveness needs, according to its README.
- [one-vote-one-key](https://github.com/EuclidProofs/one-vote-one-key) by EuclidProofs (Lean 4) is about another scheme, the one-time keys of the proposed Quantumglow: two rules keep a validator from using a key twice, also after a crash
  or a restore from a backup.
- [rattle-mldsa](https://github.com/mikekelly/rattle-mldsa) by Mike Kelly has the proofs for ML-DSA-65 and ML-DSA-87 that our ML-DSA-44 patch builds on.

## What is here

| | |
|---|---|
| `proof/rule`, `proof/one_chain` | the rule; the assumptions, the safety theorem for the rule, and its proof |
| `proof/client`, `proof/cli` | the client as a library, and the program `pqfinal` with the theorem above |
| `proof/two_runs`, `proof/pair` | the theorem for two calls of the library, and a small program that calls it, because some of Rattle's checks run only on a whole program |
| `proof/example` | the three examples |
| `tests/` | the scripts above, the rule in Python, the stakes of epoch 1124, and the two example files that `tests/make_votes.py` makes |
| `build.sh`, `results/` | checks and tests everything; what it printed on December 25, 2026 |
| `NOTICE` | whose work this is, and under which licenses |

To believe the theorem, read `Rule.antt`, `World.antt`, `Safety.antt` and the three files that describe the input and the output, 479 lines with comments. They use Rattle's description of system calls and the text of FIPS 204 in rattle-mldsa, which you have to read or trust as well. The proofs need no reading: Rattle's checker reads them.
