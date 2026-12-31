# A Solana upgrade, built from its text alone, in Fang and in Lean

We gave an AI the text of [SIMD-0706](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0706-reject-invalid-syscalls.md), a proposed upgrade of Solana, and nothing else about it. It built the upgrade into Fang, our engine, without seeing how Anza did it. A second AI, which knew nothing of the first one, got the same text and built the upgrade into a copy of [lean-svm-jit](https://github.com/aeyakovenko/lean-svm-jit), Toly's Solana engine with proofs in Lean. A third one wrote the rule itself in Lean, together with a check and the proof that this check finds exactly the forbidden programs.

- **In Fang**, every result of 6,399,265 transactions of recorded mainnet and all 18,236 state hashes are the same as with Anza's version.
- **In lean-svm-jit**, the second AI decided every program of our tests like the first one did in Fang.
- **Both differ from Anza's version at the same place,** `ExtendProgram`, because the text doesn't say what happens there.
- **The third one found that place without a single test.** Our [gate](#the-gate-in-lean) in Lean asks for an answer at each of the five moments at which a validator examines a program's code. For two of them the AI wrote that the text says nothing, and the gate stayed closed.

This is an experiment. Nobody outside of our team has reviewed it. The author of lean-svm-jit has nothing to do with it: we changed a copy of the public code.

## Fang

| | transactions | same result as Anza's version | same state hash |
|---|---:|---:|---:|
| mainnet, 21 December 2026, from 12:19 UTC | 427,270 | 427,270 | 1,741 of 1,741 blocks |
| mainnet, 22 December 2026, from 00:22 UTC | 1,434,928 | 1,434,928 | 3,062 of 3,062 |
| mainnet, 22 December 2026, from 12:23 UTC | 4,537,067 | 4,537,067 | 13,433 of 13,433 |
| test blocks: deploy, upgrade, extend, call | 102,792 | **101,158** | **0 of 72** |
| the same without `ExtendProgram` | 81,603 | 81,603 | 72 of 72 |
| programs made final, handed over, closed | 31,120 | 31,120 | 24 of 24 |
| the upgrade switched off, compared with Agave 4.5.1 | 34,322 | 34,322 | 24 of 24 |

"Same result" means the same error or success, compute units, fee, logs, inner instructions and return data. The state hash (Solana calls it the bank hash) covers all accounts that a block has changed.

## lean-svm-jit

This engine runs single transactions, not blocks, so there's no recorded mainnet and no state hash here. We gave it 39,740 transactions of test blocks one by one: programs are deployed, upgraded, extended and called, many of them with calls that the upgrade forbids. We compared the outcome, the compute units and the payer's balance.

| | transactions | the same | calls of a refused program | different |
|---|---:|---:|---:|---:|
| without the upgrade, compared with Agave 4.5.1 | 39,740 | 39,740 | 0 | 0 |
| the second AI, compared with the first one in Fang | 39,740 | 33,239 | 6,501 | **0** |
| the second AI, compared with Anza's version | 39,740 | 32,247 | 6,501 | **992** |
| with one rule corrected, compared with Anza's version | 39,740 | 33,239 | 6,501 | 0 |

The 992 are 855 times `ExtendProgram`, and 137 later upgrades of the same programs, whose accounts then hold another amount.

"Calls of a refused program" are calls of an account that has no program, because the deployment was rejected just before. They fail on both sides. This engine reports it before the transaction starts, Agave while it runs, and that's so without the upgrade as well.

## The gate in Lean

Tests find a gap only if they happen to reach it. So we turned the question around: an AI that delivers an upgrade has to fill in [a form in Lean](gate/Gate/Solana.lean), and Lean decides whether it's complete.

1. **The rule,** short enough to be read next to the text. This is what the third AI wrote:

   ```lean
   def Forbidden (net : Net) (p : Program) : Prop :=
     v3OrLater p.version ∧      -- "sBPFv3 (or later) programs"
     ∃ n, p.Calls n ∧           -- "containing a call instruction to"
       (n = allocFree           -- "`sol_alloc_free_` (i.e. `CALL_IMM 0x83F00E8F`)"
         ∨ ¬ net.Knows n)       -- "or an unknown syscall": one that the validators don't have
   ```

2. **A check that runs, and a proof** that it rejects a program if and only if the rule forbids it. Without the proof, Lean doesn't accept the file.
3. **An answer for every moment** that can meet a program's code: the eight instructions of the loader, the replacement of core programs, and a call. An answer is a sentence of the text, word for word, or `silent`. If one is missing, Lean doesn't accept the file, and if a sentence isn't in the text, the gate says so.

For SIMD-0706 it printed this (sentences shortened here):

```
deployWithMaxDataLen: rejected. The text: "… MUST be rejected … upon deployment or upgrade."
upgrade: rejected. The text: "… MUST be rejected … upon deployment or upgrade."
extendProgram: GAP. The text says nothing
coreProgramMigration: GAP. The text says nothing
run: not rejected. The text: "Reject unknown syscalls as well as `sol_alloc_free_` for new deployments."
sol_alloc_free_: 100 compute units more. The text: "… an additional `syscall_base_cost` CUs for each invocation …"
REFUSED: the text doesn't say what happens at extendProgram, coreProgramMigration
```

Then a person has to decide. [Our decision](gate/Decisions.lean) follows what the validators do, and with it the gate opens.

After that the proven check is the referee. We gave it every program that the loader examined in the test blocks above:

| 9,100 programs, 5,776 of them to reject | decided like the proven check |
|---|---:|
| Anza's version | 9,100 |
| Fang, corrected | 9,100 |
| lean-svm-jit, corrected | 9,100 |
| Fang, as the first AI built it | 8,245 |
| lean-svm-jit, as the second AI built it | 8,245 |

The 855 differences are the same programs in both engines, and all of them are at `ExtendProgram`.

**What is proven, and what isn't:** Lean proves that the check does what the rule says. It doesn't prove that the rule means the same as the English text, so a person still has to read those five lines. And it proves nothing about Fang or lean-svm-jit: they are tested against the check. How the bytes of a program become instructions is Toly's own model of SBPF, `LeanSvmJit/Sbpf.lean`, which we use unchanged.

**Does the gate hold?** [`gate/attacks.sh`](gate/attacks.sh) changes the AI's file in eight ways that must not get through: a check that forgets unknown syscalls, one that never reads the last instruction, an open proof, an invented sentence, a gap that isn't mentioned, and so on. All eight stay outside. The gate protects against mistakes. Against somebody who attacks Lean itself, we haven't tested it. One weakness was found by the third AI, and is repaired: with an open gap, the gate still judged single programs. The form also takes only one answer for each moment. The AI pointed out that its answer for `run` rests on a weaker sentence for unknown syscalls than for `sol_alloc_free_` ([its report](gate/ai/REPORT.md)).

## What the text leaves out

SIMD-0706 says that a program of SBPFv3 or later which calls `sol_alloc_free_` or an unknown syscall "MUST be rejected the same way as any other invalid program upon deployment or upgrade". It doesn't mention `ExtendProgram`, the instruction that gives a deployed program more room. The loader checks the whole program again there.

- **Both AIs that built it** reject such a program there as well, like any other invalid one. Both name the place in their reports ([Fang](ai/REPORT.md), [lean-svm-jit](lean-svm-jit/ai/REPORT.md)) as one where the text leaves something open, with the reason for their choice.
- **Agave** lets it through. [Its code](https://github.com/anza-xyz/agave/pull/16661) has a comment for that: "do not reject already deployed programs".
- **Firedancer** lets it through too, in `common_extend_program` ([pull request](https://github.com/firedancer-io/firedancer/pull/13169)).

So somebody who builds a client from the text alone can end up with another state than the rest of the network. All 1,634 differences in Fang's test blocks come from there: 1,550 are `ExtendProgram` itself, and 84 are calls of those programs right after it. When we change only this rule, all 102,792 results and all 72 state hashes are the same, and so is everything in the first mainnet recording.

There's a second place of the same kind, which our test blocks don't reach. We found it by reading both versions: when the runtime replaces one of its core programs, Agave doesn't apply the new rule ("do not reject core programs"), and the AI's version does. The corrected version follows Agave here, too.

[SIMD-0500](https://github.com/solana-foundation/solana-improvement-documents/blob/main/proposals/0500-disable-deployment-of-sbpf-v0-v1-v2.md), an older proposal about deployments, has a sentence for both cases. One like it would close the gap in SIMD-0706:

> `ExtendProgram` and core program migrations remain unaffected.

**How serious is it?** Nothing is in danger. The upgrade isn't active, Agave and Firedancer agree, and the proposal says that mainnet has no SBPFv3 program that calls `sol_alloc_free_`. It matters for whoever builds the next client from the texts.

## What the upgrade does to real traffic

This was measured in Fang. The upgrade's other half makes every call of `sol_alloc_free_` cost 100 compute units more. The proposal says that only one of the old programs with this call is used a lot, `Memo1Uhk…`, and that it needs 600 units more when it gets one account. That's what we see. In the second recording 22 transactions cost more and in the third 997, and none of them ends differently.

In the first recording one does. Transaction 138 of slot 484199170, a token transfer with a memo, allows itself 1,164 units and used 1,058. With the upgrade it runs out of units and fails.

From such a point on, the state isn't the one of mainnet any more, and at some later block the recorded transactions no longer fit: somebody can't pay, or the block costs more than a block may. That's why each comparison ends before the hour does. Both versions start from the same recorded accounts, and the upgrade is active from the first block on.

## Check it yourself

```
cd research/blind-upgrade
./build.sh
./check.sh
./lean-svm-jit/check.sh
```

`build.sh` builds four programs: Agave 4.5.1 as published, the same with Anza's version of the upgrade, Fang with the AI's version, and that one corrected. `check.sh` makes test blocks, lets them run, and compares. `./check.sh all` is the whole table for Fang, 249,837 transactions for each of the two versions. Its last lines were on our PC:

```
== blind
off       results  34,322 of  34,322 the same, state hashes 24 of 24
all       results 101,158 of 102,792 the same, state hashes  0 of 72
noextend  results  81,603 of  81,603 the same, state hashes 72 of 72
freeze    results  31,120 of  31,120 the same, state hashes 24 of 24
          differences: 1550 extend
          differences: 84 call
== corrected
off       results  34,322 of  34,322 the same, state hashes 24 of 24
all       results 102,792 of 102,792 the same, state hashes 72 of 72
noextend  results  81,603 of  81,603 the same, state hashes 72 of 72
freeze    results  31,120 of  31,120 the same, state hashes 24 of 24
```

`lean-svm-jit/check.sh` downloads the engine at commit `4f82827`, builds it three times (as published, with the AI's upgrade, with that one corrected), and prints the table for lean-svm-jit, the gate and the referee's count. It needs [Lean](https://lean-lang.org) through `elan` and the programs of `build.sh`. To see only the gate, no engine is needed:

```
./build.sh text
git clone https://github.com/aeyakovenko/lean-svm-jit work/lean-svm-jit
git -C work/lean-svm-jit checkout 4f82827
export SBPF=$PWD/work/lean-svm-jit/LeanSvmJit/Sbpf.lean
./gate/gate.sh gate/Rule.lean work/SIMD-0706.md
./gate/gate.sh gate/Rule.lean work/SIMD-0706.md gate/Decisions.lean
./gate/attacks.sh work/SIMD-0706.md
```

The first AI's report names the SHA-256 of its program. Built from this folder the program gets another one, we think because the path of the folder is in it. The results are the same.

For the mainnet rows you need the recorded hours, about 5 GB each. [`research/one-hour/data`](../one-hour/data) says how to download or make them. Then:

```
./recorded.sh ../one-hour/windows/484398596
```

| recording | slots that were compared | the recorded block that no longer fits |
|---|---|---|
| after slot 484198446 | 484198447 to 484200187 | 484200188: a payer has too little |
| after slot 484398596 | 484398597 to 484401666 | 484401667: over the limit of a block |
| after slot 484598649 | 484598650 to 484612082 | 484612083: a payer has too little |

## How blind was it?

- **What each of them got:** its task ([Fang](ai/BRIEF.md), [lean-svm-jit](lean-svm-jit/ai/BRIEF.md), [the rule](gate/ai/BRIEF.md)), the text ([checksum](ai/text.sha256), `./build.sh text` downloads it), and the sources of its engine, which don't have the upgrade. The third one got the form in Lean instead of an engine.
- **What they were told not to do:** use the network, open any folder but their own, or ask anybody. They weren't told about each other's results or about the gap. We went through all their commands afterwards (143, 85 and 16). They used their own folders, published crates, Lean's library, files with their own output, and the first one the recorded hour that it was given.
- **What the model can't know from its training:** it's Claude Opus 5.6, whose knowledge ends in October 2026. Anza's pull request was opened on 3 November and merged on 9 December.
- **What the first one saw by accident:** a list of running programs, with the command line of our comparison. It contains the feature id of Anza's version, and nothing about how it works. The program that it handed in at the end is, byte for byte, one that it had built before that.
- **What the third one saw by accident:** one line of our notes, which said that this upgrade had been built in both engines. It says nothing about the rule or the gap.
- **What made it easier:** Agave 4.5.1 already has a switch in its verifier for unknown syscalls, which nothing used. The first AI found it and turned it on, and so did Anza. The upgrade is small: [the patch for Fang](ai/upgrade.patch) has 351 lines with everything around it.
- **What we knew:** we built the gate after both engines, when we had already seen the gap. That's why its list of moments isn't picked by us: it has every instruction of the loader. The third AI's task says that an honest `silent` is a finished delivery, but not that there is one.

Three AIs built one small upgrade once. That doesn't say how they would do with a harder one. All three are the same model, so they may well make the same mistakes.

## What isn't tested

- **The start of the upgrade at the border of an epoch.** Here it's active from the first block on. The AI's own tests cover the border on a single bank, not in the whole engine.
- **The replacement of core programs,** as said above.
- **Fang isn't a client from zero.** It's Agave 4.5.1 with our changes: a compiler of its own, a checker for its machine code that is proved in [Rattle](https://github.com/anthropics/rattle), and a faster runtime around them. Where both share code of Agave, they would share its mistakes.
- **Firedancer** wasn't run. We only read its code.
- **lean-svm-jit with recorded mainnet.** The test blocks are also simpler than those for Fang: only SBPFv3 programs without other mistakes, and with room for every upgrade from the beginning. The engine follows an older loader, and those rules have nothing to do with this upgrade.
- **The upgrade isn't proven in any engine.** Only the check in the gate is. Everything else is a comparison of results.

## What is where

| | |
|---|---|
| [`ai/BRIEF.md`](ai/BRIEF.md), [`ai/REPORT.md`](ai/REPORT.md) | the first AI's task, and what it wrote about its work. Only the paths of our PC are shortened |
| [`ai/upgrade.patch`](ai/upgrade.patch), [`ai/simd0706/`](ai/simd0706) | what it changed in Fang, and its own tests (`./build.sh tests` runs them) |
| [`engine/anza-16661.patch`](engine/anza-16661.patch) | Anza's upgrade, moved to the crates of 4.5.1 by us. The pull request was written for a later version |
| [`engine/corrected.patch`](engine/corrected.patch) | the rule that the text leaves out |
| [`engine/activate.patch`](engine/activate.patch) | `--activate` in the replay program: an upgrade is on from the first block |
| [`lean-svm-jit/ai/`](lean-svm-jit/ai) | the second AI's task, report and patch, with its 11 tests (`./lean-svm-jit/check.sh tests` runs them) |
| [`lean-svm-jit/corrected.patch`](lean-svm-jit/corrected.patch) | the rule that the text leaves out, one line |
| [`lean-svm-jit/on-pr-62.patch`](lean-svm-jit/on-pr-62.patch) | the corrected upgrade, fitted by us to a newer version of the engine: [pull request 62](https://github.com/aeyakovenko/lean-svm-jit/pull/62) at `61a23ce`. The engine's 274 tests pass with it, and 12 for the upgrade. The 39,740 test transactions end exactly as with the corrected version for `4f82827` |
| [`lean-svm-jit/tools/`](lean-svm-jit/tools) | the program that feeds the engine, and the comparison |
| [`gate/Gate/Solana.lean`](gate/Gate/Solana.lean), [`gate/gate.sh`](gate/gate.sh) | the form, and the gate |
| [`gate/Rule.lean`](gate/Rule.lean), [`gate/ai/`](gate/ai) | what the third AI wrote, its task and its report |
| [`tools/`](tools) | the generator of the test blocks and the comparison |
| [`results/`](results) | what our runs printed |
