#!/usr/bin/env python3
"""Do the tests notice a mistake in the engine? Puts one mistake after the other into a copy of the engine and runs the tests there.

    python3 mistakes.py COPY        # COPY: a copy of the whole repository, which is changed
"""
import os, re, subprocess, sys

copy = os.path.abspath(sys.argv[1])
assert copy != os.path.abspath(os.path.join(os.path.dirname(__file__), "..")), "not in the repository itself"
runtime = os.path.join(copy, "rattlesnake/patch/solana-runtime/src")
ACCOUNT, BANK, WRITER = "epoch_stakes_account.rs", "bank.rs", "bank/epoch_stakes_accounts.rs"
MISTAKES = [
    ("seven epochs are kept, not eight", ACCOUNT, "RETAINED_EPOCHS: u64 = 8", "RETAINED_EPOCHS: u64 = 7"),
    ("the lamports of others are ignored", WRITER, "existing_lamports.max(self.get_minimum_balance_for_rent_exemption(data.len()))",
     "{ let _ = existing_lamports; self.get_minimum_balance_for_rent_exemption(data.len()) }"),
    ("published after the commissions are paid", BANK, "        self.update_epoch_stakes_accounts();\n", "", ("""        // the vote reward account state should be created at the epoch boundary in which we
""", """        self.update_epoch_stakes_accounts();
        // the vote reward account state should be created at the epoch boundary in which we
""")),
    ("the owner is not looked at when closing", WRITER, ".is_some_and(|account| *account.owner() == OWNER)", ".is_some()"),
    ("only one epoch is closed after a jump", WRITER, "for epoch in 0..oldest_retained", "for epoch in oldest_retained.saturating_sub(1)..oldest_retained"),
    ("nothing is published in the genesis block", BANK, "            bank.update_epoch_stakes_accounts();\n", ""),
    ("the stake history is read by position", ACCOUNT, "stake_history.iter().any(|item| item.epoch == epoch)", "stake_history.get(epoch).is_some()"),
    ("the stored signer index is not checked", ACCOUNT, "if entry.bls_signer_index != index {", "if false {"),
    ("no check of Alpenglow and the admission ticket", ACCOUNT, "if !is_active(&feature_id) {", "if false && !is_active(&feature_id) {"),
    ("the epoch of the activation is ignored when closing", WRITER, "activation_epoch.max(epoch_stakes_account::oldest_retained(self.epoch()))",
     "{ let _ = activation_epoch; epoch_stakes_account::oldest_retained(self.epoch()) }"),
    ("a stray account of a skipped epoch counts as published", ACCOUNT, "if !was_published {", "if !was_published && load_account(&address(epoch)).is_none() {"),
    ("the identity count comes before the key check", "epoch_stakes.rs", """            let Some((bls_pubkey_compressed, bls_pubkey)) =
                bls""", """            *node_pubkey_counts.entry(node_pubkey).or_insert(0usize) += 1;
            let Some((bls_pubkey_compressed, bls_pubkey)) =
                bls"""),
    ("no check against the manifest", "epoch_stakes.rs", "if *entry != in_manifest {", "if false && *entry != in_manifest {"),
]

def run():
    tests = ["cargo", "test", "--offline", "-j", "6", "--no-fail-fast", "--test", "chains", "--test", "limits", "--test", "format", "--test", "snapshots", "--test", "strays", "--",
             "--test-threads", "6", "--skip", "the_limit"]
    out = subprocess.run(tests, cwd=os.path.join(copy, "stakes-tests"), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True).stdout
    assert "could not compile" not in out, out[-3000:]
    return sorted(set(re.findall(r"^test (\w+) ... FAILED", out, re.M))), len(re.findall(r"^test \w+ ... ok", out, re.M))

failed, good = run()
print("no mistake:", good, "tests pass,", failed or "none", "fail", flush=True)
assert not failed
for name, file, old, new, *more in MISTAKES:
    path = os.path.join(runtime, file)
    text = open(path).read()
    changed = text
    for a, b in [(old, new), *more]:
        assert changed.count(a) == 1, (name, changed.count(a))
        changed = changed.replace(a, b)
    open(path, "w").write(changed)
    try:
        failed, good = run()
    finally:
        open(path, "w").write(text)
    print("noticed" if failed else "NOT NOTICED", "-", name, "-", ", ".join(failed), flush=True)
