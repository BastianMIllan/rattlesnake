# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
"""Plants one mistake after the other in the program and in the claims about it, and checks that each one is refused.

    python3 -I tests/mistakes.py [NAME ...]        after build.sh

Each mistake is made in the source file itself, which is put back afterwards. A trial of its crate (such as client.dev or pqfinal.dev)
then has to say which claims do not hold any more. The unchanged crates have to pass before and after. A mistake in a claim makes it
false, or makes it say something that its proof does not show. The trials of the example need about 3 GB of memory.

The variable BAZEL names the command, as build.sh sets it: work/bazel.sh. Where a mistake takes a step out of a function or adds a loop, the proofs are
changed with it, so that only the claim itself is left to fail."""
import os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
os.chdir(HERE + "/../proof")

CLIENT, FILE, TEXT, MAIN = "client/src/lib.rt", "cli/src/file.rt", "cli/src/text.rt", "cli/src/main.rt"
TRIAL = {CLIENT: "//client:client.dev", FILE: "//cli:pqfinal.dev", TEXT: "//cli:pqfinal.dev", MAIN: "//cli:pqfinal.dev"}
PARTS, INVARIANTS = "cli/proofs/Parts.antt", "client/proofs/Invariants.antt"
SAFETY, LIMITS, TWO = "cli/specs/Safety.antt", "one_chain/specs/Limits.antt", "two_runs/src/lib.rt"
EXAMPLE, SKIPPING = "example/proofs/Example.antt", "example/proofs/Skipping.antt"
TRIAL |= {SAFETY: "//cli:pqfinal.dev", TWO: "//two_runs:two_runs.dev"}
TRIAL |= {LIMITS: "//example:example.dev", EXAMPLE: "//example:example.dev", SKIPPING: "//example:example.dev"}
PROOF = "cli/proofs/Safety.antt"


def answer(goal):
    """The answer to this goal in PARTS: taken out when the mistake removes the goal."""
    return (PARTS, f"pub {goal} : needs.{goal}-goal\nunfolding file\n{goal} known = grind\n", "")


# name, what is wrong, the text as it is, the text with the mistake, the file if it is not the client's, and changes of the proofs
MISTAKES = [
    ("half", "50 % of the stake is enough", "part >= all / 5 * 3 + (all % 5 * 3 + 4) / 5", "part >= all / 2 + all % 2"),
    ("more-than", "exactly 60 % is not enough", "part >= all / 5 * 3", "part > all / 5 * 3"),
    ("rounded-down", "the 60 % are rounded down", "(all % 5 * 3 + 4) / 5", "all % 5 * 3 / 5"),
    ("overflow", "the products can overflow", "part >= all / 5 * 3 + (all % 5 * 3 + 4) / 5", "5 * part >= 3 * all"),
    ("this-epoch-only", "the next epoch's stake is not checked",
     "is_three_fifths(stake(record, &signers), total(record)) && is_three_fifths(stake(next, &signers), total(next))",
     "is_three_fifths(stake(record, &signers), total(record))"),
    ("next-epoch-only", "this epoch's stake is not checked",
     "is_three_fifths(stake(record, &signers), total(record)) && is_three_fifths(stake(next, &signers), total(next))",
     "is_three_fifths(stake(next, &signers), total(next))"),
    ("wrong-stake", "the next epoch is checked with this epoch's stake", "is_three_fifths(stake(next, &signers), total(next))",
     "is_three_fifths(stake(record, &signers), total(next))"),
    ("not-in-next", "an account counts though the next record does not have it",
     "if admits(next, &account.address) && is_valid(", "if is_valid("),
    ("no-signature", "the signature is not checked", "if admits(next, &account.address) && is_valid(&account.key, block, &vote.signature) {",
     "if admits(next, &account.address) {"),
    ("no-bound", "a vote's place is not checked", "if vote.account < record.len() {", "if vote.account <= record.len() {"),
    ("vote-twice", "an account's stake counts for each entry in the list", """        if is_among(signers, &account.address) {
            sum += account.stake as u128;
        }
""", """        for one in signers {
            if *one == account.address {
                sum = sum.saturating_add(account.stake as u128);
            }
        }
""", CLIENT, (INVARIANTS, "\nstake = record {\n", "\nstake = record {\n  loop-one = λ now. now.sum < 2 ^ 128;\n  loop-one-measure = λ now. length now.one-iterator;\n")),
    ("context", "votes are signed with another context", '*b"ALPENGLOW_PQF"', '*b"ALPENGLOW_PQE"'),
    ("big-endian", "the slot is signed with its highest byte first", "block.slot.to_le_bytes()", "block.slot.to_be_bytes()"),
    ("no-distinct", "an address may stand twice in a record", "is_distinct(record) && total(record) > 0", "total(record) > 0"),
    ("sorted-equal", "equal neighbours count as sorted", """        i += 1;
    }
    false
}

/// Whether each address""", """        i += 1;
    }
    true
}

/// Whether each address"""),
    ("no-stake", "a record without stake is fine", "is_distinct(record) && total(record) > 0", "is_distinct(record)"),
    ("next-unchecked", "the next record is not checked",
     "is_well_formed(record) && is_well_formed(next) && is_direct(", "is_well_formed(record) && is_direct("),
    ("any-epoch", "a block of another epoch is reported too", "epoch_of(&proof.block) == epoch && is_direct(", "is_direct("),
    ("epoch-length", "an epoch has one slot more", "SLOTS_PER_EPOCH: u64 = 432_000", "SLOTS_PER_EPOCH: u64 = 432_001"),
    ("skips-epoch", "it goes on after an epoch without a reported block", "        if here.is_empty() {\n            return blocks;\n        }\n", ""),
    ("old-record", "it keeps the old record", "        record = &one.next;\n", ""),
    ("old-epoch", "it does not count the epochs", "        epoch += 1;\n", ""),
    ("small-sum", "the stake is added up in 64 bits", "    let mut sum: u128 = 0;\n    for account in record {\n        sum += account.stake as u128;\n    }\n    sum\n",
     "    let mut sum: u64 = 0;\n    for account in record {\n        sum += account.stake;\n    }\n    sum as u128\n"),
    ("extra-bytes", "bytes behind the file's end are ignored", "    if rest.len() > 0 {\n        return None;\n    }\n", "", FILE,
     answer("file-file-returns-then-len-gt0")),
    ("wrong-place", "a vote's place is counted from 1", "account: place as usize,", "account: (place as usize).saturating_sub(1),", FILE),
    ("one-less", "the last item of a list is not read", "let mut left = count;", "let mut left = count.saturating_sub(1);", FILE),
    ("any-file", "the first word is not checked", """    if array::<8>(word) != *b"PQFINAL1" {
        return None;
    }
""", "", FILE, answer("file-file-returns-then-not-eq")),
    ("hex-digits", "the hex digits after 9 are wrong by one", "b'a' - 10 + n", "b'a' - 9 + n", TEXT),
    ("swapped-hex", "the two hex digits of a byte are swapped", """        out.push(digit(byte / 16));
        out.push(digit(byte % 16));
""", """        out.push(digit(byte % 16));
        out.push(digit(byte / 16));
""", TEXT),
    ("few-digits", "a slot is printed with at most 19 digits", "decimal(20, block.slot)", "decimal(19, block.slot)", TEXT),
    ("silent", "it prints nothing and says that all went well", "    cli::write_output(&text)\n", "    0\n", MAIN),
    ("says-fine", "a wrong file gives the status 0", "        return cli::INVALID\n", "        return 0\n", MAIN),
    # The theorem about two runs of pqfinal
    ("long-slot", "a printed slot may have more than 20 digits", "(b.slot < 2 ^ 64)", "(b.slot < 2 ^ 67)", SAFETY),
    ("failed-run", "a run with a failed call counts too", "Ended 0 calls", "Ended 1 calls", SAFETY),
    ("any-status", "`Ended` is not what the contract of `main` says", "(status ≡ 2) × (output ≡ [])", "(status ≡ 0) × (output ≡ [])", SAFETY),
    ("one-block", "all blocks that the two runs print are the same", "(b.slot ≡ c.slot → b ≡ c)", "(b ≡ c)", SAFETY),
    ("two-records", "the two runs begin with different records",
     """(r : List Account) (one two : List Shown) (input input₂ output output₂ : List ℕ)
    → Ran input output → file input ≡ some (E, r, one)
    → Ran input₂ output₂ → file input₂ ≡ some (E, r, two)
""", """(r r₂ : List Account) (one two : List Shown) (input input₂ output output₂ : List ℕ)
    → Ran input output → file input ≡ some (E, r, one)
    → Ran input₂ output₂ → file input₂ ≡ some (E, r₂, two)
""", SAFETY, (PROOF, """no_conflict w E r one two input input₂ output output₂ ran is ran₂ is₂ rule R R₂ U U₂ F F₂ b c pb pc =
    one_chain w E r one two rule R R₂ U U₂ F F₂ b c
      (b, in-run E r one input output ran is b pb, itself refl) (c, in-run E r two input₂ output₂ ran₂ is₂ c pc, itself refl)
""", """no_conflict w E r r₂ one two input input₂ output output₂ ran is ran₂ is₂ rule R R₂ U U₂ F F₂ b c pb pc =
    one_chain w E r one two rule R R₂ U U₂ F F₂ b c
      (b, in-run E r one input output ran is b pb, itself refl) (c, in-run E r₂ two input₂ output₂ ran₂ is₂ c pc, itself refl)
""")),
    ("no-limit-for-two", "nothing is asked of the faulty stake that the second run sees",
     "FaultyBelow20 w E r one → FaultyBelow20 w E r two\n", "FaultyBelow20 w E r one → FaultyBelow20 w E r one\n", SAFETY),
    # The theorem about two calls of client::run
    ("other-epoch", "the second client begins in another epoch", "client::run(epoch, start, two))", "client::run(epoch / 2, start, two))", TWO),
    # The checks of the theorem
    ("quarter", "the faulty account of the example has 25 % of the stake in epoch 2", "[ F-with 2, A-with 9 ]", "[ F-with 3, A-with 9 ]", EXAMPLE),
    ("wrong-vote", "the vote for c has the signature for b", "record { account = 2; signature = F-c-σ; }", "record { account = 2; signature = F-b-σ; }", EXAMPLE),
    ("honest-twice", "an honest account has voted for b and for c", "(cond (same address address-B) [ block-c ] [ block-b, block-d ])",
     "(cond (same address address-B) [ block-b, block-c ] [ block-b, block-d ])", EXAMPLE),
    ("no-skip", "clients that end the run report two blocks in one slot", "In b (run_skipping E r one) × In c (run_skipping E r two)",
     "In b (run E r one) × In c (run E r two)", LIMITS),
    ("one-record", "the other chain gives the same record", "cond (eqb x.slot 5) record-G record-AG", "record-AG", SKIPPING),
]


def trial(target):
    p = subprocess.run([os.environ.get("BAZEL", HERE + "/../work/bazel.sh"), "run", target, "--"], capture_output=True, text=True)
    return p.returncode, p.stdout + p.stderr


def failures(text):
    """The functions with their goals that are not proved, and the answers in proofs/ that fail."""
    out, name, lines = [], "?", text.split("\n")
    for line, after in zip(lines, lines[1:] + [""]):
        if m := re.match(r"error: `([^`]+)` has goals", line):
            name = m[1]
        elif m := re.match(r"    goal ([^ ,]+), line", line):
            out.append(f"{name}-{m[1]}")
        elif line.startswith("error") and (m := re.search(r"--> (\w+/proofs/\w+\.antt):(\d+)", after)):
            above = open(m[1]).read().split("\n")[:int(m[2])]
            named = [n[1] for l in above if (n := re.match(r"(?:pub )?([\w?-]+)(?: \{.*?\})? :(?: |$)", l))]
            out.append(f"{named[-1] if named else '?'} (in {m[1]})")
        elif line.startswith("error"):
            out.append(line)
    return ", ".join(dict.fromkeys(out)) or "no error found"


def main():
    names = sys.argv[1:]
    mistakes = [m[:4] + ((m[4:5] or (CLIENT,))[0], m[5:]) for m in MISTAKES if not names or m[0] in names]
    right = {path: open(path).read() for path in [*TRIAL, PARTS, INVARIANTS, PROOF]}
    for name, _, old, _, path, others in mistakes:
        for where, text in [(path, old)] + [(o[0], o[1]) for o in others]:
            if right[where].count(text) != (4 if name == "one-less" else 1):
                sys.exit(f"{name}: its text stands {right[where].count(text)} times in {where}")

    def unchanged():
        for target in sorted({TRIAL[m[4]] for m in mistakes}):
            code, text = trial(target)
            print(f"unchanged, {target}: {'passes' if code == 0 else 'REFUSED'}", flush=True)
            if code:
                sys.exit(text[-3000:])

    unchanged()
    accepted = []
    for name, what, old, new, path, others in mistakes:
        try:
            for where, before, after in [(path, old, new), *others]:
                open(where, "w").write(right[where].replace(before, after))
            code, text = trial(TRIAL[path])
            why = failures(text) if code else ""
        finally:
            for where in [path] + [o[0] for o in others]:
                open(where, "w").write(right[where])
        if code == 0:
            accepted.append(name)
        print(f"{name} | {what} | {'ACCEPTED' if code == 0 else 'refused'} | {why}", flush=True)
    unchanged()
    print(f"{len(mistakes)} mistakes, " + ("each one refused" if not accepted else f"ACCEPTED: {accepted}"))
    sys.exit(bool(accepted))


main()
