# SIMD-0706 as a rule in Lean

**The rule.** A program is forbidden if it is sBPFv3 or later and its code contains a call instruction to `sol_alloc_free_` (0x83F00E8F) or to a number that belongs to no syscall of the validators. The place of the call doesn't matter, reached or not: the text says "containing".

**State.** Lean accepts the rule and the proof. The gate stops at two moments for which the text has no answer: `extendProgram` and `coreProgramMigration`. A person has to decide them.

| Moment | Answer | Reason |
|---|---|---|
| deploy, upgrade | rejected | "MUST be rejected [...] upon deployment or upgrade" |
| run | not rejected | The Summary rejects "for new deployments"; calling a program that is already there is none. For `sol_alloc_free_` the text also says it directly: preexisting programs pay more for each call, so they still run. |
| extendProgram | silent | Never mentioned. The text doesn't say whether extending counts as a "deployment". |
| coreProgramMigration | silent | Never mentioned. The text doesn't say whether the validator's own replacement counts as an "upgrade". |
| buffers, authority, close | silent | Never mentioned, and no code is examined there, so the gate doesn't need an answer. |

**Cost.** Each call of `sol_alloc_free_` costs 100 units more, in every program version. This fits the text's own example: Memo with one account makes 4·1+2 = 6 calls and pays 600 more.

## What the text leaves open
1. **Extending a program.** Useful for the decision: if forbidden programs are rejected here, an owner who needs more room for a new version without `sol_alloc_free_` can't extend the old one first.
2. **Core programs** that the validator replaces itself.
3. **Programs that are already there and call an unknown syscall.** My "not rejected" rests on "for new deployments" alone; the sentence about preexisting programs names only `sol_alloc_free_`. This is my weakest answer. The gate allows one answer per moment, not one per kind of forbidden program.
4. **"Unknown" is not defined.** I read it as: not in the validators' list. Whether a syscall counts that exists but isn't switched on yet, the text doesn't say. The rule takes the list as an input.
5. **Older versions.** The Summary names no version, the Detailed Design says "sBPFv3 (or later)". I followed the Detailed Design. For v0 to v2 the rule adds nothing; whatever rejects them today stays.

## What is not proven
- Proven: for every list of syscalls and every program, the check finds exactly the programs that the rule forbids. Not proven: that the rule and the answers say what the text means. A person has to compare them.
- That the model of sBPF (`Sbpf.lean`) and the list in `syscalls.txt` match the real validators. In particular, a file that the model can't read gets no verdict.
- The error with which a program is rejected ("the same way as any other invalid program"), and when during a call the 100 units are taken.
- Other loaders: the gate knows only the moments of the upgradeable loader.
- That an engine really does all this. I tested the check with 14 small programs at 3 moments (42 verdicts, all as the text says); that is a test, not a proof.

**Note on the gate.** With `CASES` it prints "accept" at an undecided moment instead of stopping. Such a line is not an answer of the text.

**What I knew before.** I don't know how anybody built this upgrade. A line in my notes index, loaded before I started, said that a build of SIMD-0706 exists, without any detail about its rule. Every answer comes from the text; that extending goes through the validator's deployment code comes from the comment in `Solana.lean`.
