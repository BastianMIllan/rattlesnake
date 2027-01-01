#!/usr/bin/env python3
# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
# patch.py stakes|open13 FROM TO : puts the recorder into a copy of a test program. Each place has to be there exactly as often as it says, else it stops.
import sys
which, src, dst = sys.argv[1:]; t = open(src).read()
def r(a, b, n=1):
    global t
    if t.count(a) != n: sys.exit(f"patch.py: {t.count(a)} times instead of {n}: {a[:120]}")
    t = t.replace(a, b)
r("use {\n", "mod rec;\nuse {\n")
r("    bank.store_account(&key(\"reserve\"), &r); bank.store_account(k, a);\n", "    rec::store(bank, k, a, || { bank.store_account(&key(\"reserve\"), &r); bank.store_account(k, a) });\n")
SAVE = "Bank::calculate_and_set_block_id_for_dcou(&self.bank); let info = snapshot_bank_utils::bank_to_full_snapshot_archive(&config, &self.bank).map_err(|e| format!(\"saving: {e:?}\"))?;"
if which == "stakes":
    r("mod rec;\nuse {\n", "mod rec;\nuse {\n    agave_snapshots::snapshot_archive_info::SnapshotArchiveInfoGetter,\n")
    r("detail: bool, kept: Vec<tempfile::TempDir> }\nimpl Chain {", "detail: bool, kept: Vec<tempfile::TempDir>, rec: rec::Rec }\nimpl Chain {")
    r("        let (bank, forks) = Bank::new_for_tests(&g).wrap_with_bank_forks_for_tests();\n", "        let (b, rec) = rec::Rec::start(&g, false, || Bank::new_for_tests(&g)); let (bank, forks) = b.wrap_with_bank_forks_for_tests(); rec.at(&bank);\n")
    r("detail: s.vals.len() < 50, kept: vec![] }", "detail: s.vals.len() < 50, kept: vec![], rec }")
    r("fn done(&self) { self.fill(); self.bank.freeze();", "fn done(&self) { self.rec.inside(|| { self.fill(); self.bank.freeze() }); self.rec.within(&self.bank);")
    r("self.done(); self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), self.leader, slot); }", "self.done(); self.bank = self.rec.child(&self.bank, slot, || Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), self.leader, slot)); }")
    r("let (hash, leader) = (self.bank.hash(), self.leader);\n", "let (hash, leader) = (self.bank.hash(), self.leader); let mut file = None;\n")
    r(SAVE, "rec::stage(rec::SAVING); " + SAVE + " rec::stage(rec::OURS); file = rec::manifest(&self.bank, info.path(), rec::place(&self.bank, info.path())); rec::stage(rec::LOADING);")
    r("        match r {\n            Ok(Ok(b)) =>", "        self.rec.load(&self.bank, file, false, r.as_ref().ok().and_then(|r| r.as_ref().ok()));\n        match r {\n            Ok(Ok(b)) =>")
    r("self.bank = bank; self.forks = forks;", "self.bank = bank; self.rec.at(&self.bank); self.forks = forks;")
    r("if only.as_ref().is_some_and(|o| !name.contains(o.as_str())) { return } println!(\"chain: {name}\");",
      "if only.as_deref() == Some(\"list\") { return println!(\"{name}\") } if only.as_ref().is_some_and(|o| name != o) { return } println!(\"chain: {name}\"); rec::name(name);")
    r("lamports); self.run(&format!(\"pay {lamports} to {what}\"), &[i]) }", "lamports); let (r, b) = (self.rec.clone(), self.bank.clone()); r.transfer(&b, &to, lamports, || self.run(&format!(\"pay {lamports} to {what}\"), &[i])) }")
    r("let first = Bank::new_from_parent_with_bank_forks(&c.forks, parent.clone(), c.leader, 9 * 32);", "let other = c.rec.fork(); let first = c.rec.child(&parent, 9 * 32, || Bank::new_from_parent_with_bank_forks(&c.forks, parent.clone(), c.leader, 9 * 32));")
    r("let second = Bank::new_from_parent_with_bank_forks(&c.forks, parent, c.leader, 9 * 32 + 1); for (i, b) in [second, first].into_iter().enumerate() { c.bank = b;", "let second = other.child(&parent, 9 * 32 + 1, || Bank::new_from_parent_with_bank_forks(&c.forks, parent.clone(), c.leader, 9 * 32 + 1)); let own = c.rec.clone(); for (i, (b, x)) in [(second, other), (first, own)].into_iter().enumerate() { c.bank = b; c.rec = x;")
else:
    r("detail: bool, kept: Vec<tempfile::TempDir> }\nimpl Chain {", "detail: bool, kept: Vec<tempfile::TempDir>, rec: rec::Rec }\nimpl Chain {")
    r("let g = genesis(s); let (bank, forks) = Bank::new_for_tests(&g).wrap_with_bank_forks_for_tests();\n", "let g = genesis(s); let (b, rec) = rec::Rec::start(&g, MUTE.load(Ordering::Relaxed), || Bank::new_for_tests(&g)); let (bank, forks) = b.wrap_with_bank_forks_for_tests(); rec.at(&bank);\n")
    r("names, detail: false, kept: vec![] }", "names, detail: false, kept: vec![], rec }")
    r("        let mut hash = self.bank.last_blockhash(); while !self.bank.is_complete() { hash = hashv(&[hash.as_ref(), b\"tick\"]); self.bank.register_tick_for_test(&hash); } self.bank.freeze();\n",
      "        self.rec.inside(|| { let mut hash = self.bank.last_blockhash(); while !self.bank.is_complete() { hash = hashv(&[hash.as_ref(), b\"tick\"]); self.bank.register_tick_for_test(&hash); } self.bank.freeze() }); self.rec.within(&self.bank);\n")
    r("self.done(); self.bank = Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), self.leader, slot); }", "self.done(); self.bank = self.rec.child(&self.bank, slot, || Bank::new_from_parent_with_bank_forks(&self.forks, self.bank.clone(), self.leader, slot)); }")
    r("self.done(); (how.frozen)(&self.bank);", "self.done(); (how.frozen)(&self.bank); self.rec.reduced(&self.bank); let (mut file, partly) = (None, how.limit.is_some());")
    r(SAVE + " (how.archive)(&self.bank, info.path());", "rec::stage(rec::SAVING); " + SAVE + " rec::stage(rec::OURS); let at = rec::place(&self.bank, info.path()); (how.archive)(&self.bank, info.path()); file = rec::manifest(&self.bank, info.path(), at); rec::stage(rec::LOADING);")
    r("        self.taken(what, r, hash, how.loaded, accounts)\n", "        self.rec.load(&self.bank, file, partly, r.as_ref().ok().and_then(|r| r.as_ref().ok())); self.taken(what, r, hash, how.loaded, accounts)\n")
    r("self.bank = bank; self.forks = forks;", "self.bank = bank; self.rec.at(&self.bank); self.forks = forks;")
    r("let base = self.bank.slot(); go(self); self.next(); self.done();\n", "let base = self.bank.slot(); go(self); self.next(); self.done(); let mut file = None; rec::stage(rec::SAVING);\n")
    r("bank_to_incremental_snapshot_archive(&config, &self.bank, base).map_err(|e| format!(\"saving: {e:?}\"))?;", "bank_to_incremental_snapshot_archive(&config, &self.bank, base).map_err(|e| format!(\"saving: {e:?}\"))?; rec::stage(rec::OURS); file = rec::manifest(&self.bank, more.path(), rec::place(&self.bank, more.path())); rec::stage(rec::LOADING);")
    r("        self.taken(what, r, hash, |_| (), accounts)\n", "        self.rec.load(&self.bank, file, false, r.as_ref().ok().and_then(|r| r.as_ref().ok())); self.taken(what, r, hash, |_| (), accounts)\n")
    r("let r = self.bank.process_transaction(&tx);", "let r = self.rec.transfer(&self.bank, to, lamports, || self.bank.process_transaction(&tx));")
    r("let d = want(b, e).unwrap(); store(b, &pda(e), &ours(b.get_minimum_balance_for_rent_exemption(d.len()), d).into()) };", "let d = want(b, e).unwrap(); store(b, &pda(e), &ours(b.get_minimum_balance_for_rent_exemption(d.len()), d).into()); rec::published(b, vec![e]) };")
    r("let first = Bank::new_from_parent_with_bank_forks(&c.forks, parent.clone(), c.leader, 9 * 32); let second = Bank::new_from_parent_with_bank_forks(&c.forks, parent, c.leader, 9 * 32 + 1);",
      "let other = c.rec.fork(); let first = c.rec.child(&parent, 9 * 32, || Bank::new_from_parent_with_bank_forks(&c.forks, parent.clone(), c.leader, 9 * 32)); let second = other.child(&parent, 9 * 32 + 1, || Bank::new_from_parent_with_bank_forks(&c.forks, parent.clone(), c.leader, 9 * 32 + 1)); let own = c.rec.clone();")
    r("for b in [second, first] { c.bank = b;", "for (i, (b, x)) in [(second, other), (first, own)].into_iter().enumerate() { c.bank = b; c.rec = x;")
    # the test program itself is wrong here: it makes slot 289 in both forks, which no set of forks takes, so the second one never got further
    r("c.next(); c.epochs(10..=10); c.done() } sure(\"both forks publish 9 and close 1\"", "let s = c.bank.slot() + 4; c.to(s); c.to(320 + 10 * i as u64); c.look(); c.next(); c.done() } sure(\"both forks publish 9 and close 1\"")
    r("let b = Bank::warp_from_parent(c.bank.clone(), c.leader, 6 * 32); c.bank = c.forks.write().unwrap().insert(b).clone_without_scheduler();", "c.bank = c.rec.forced(&c.bank, 6 * 32, || { let b = Bank::warp_from_parent(c.bank.clone(), c.leader, 6 * 32); c.forks.write().unwrap().insert(b).clone_without_scheduler() });")
    r("continue } println!(\"chain: {name}\");", "continue } println!(\"chain: {name}\"); rec::name(name);")
# nothing may make a block, or change the chain's accounts, without the recorder
for w, by in [("new_from_parent", ["child(&"]), ("warp_from_parent", ["forced(&"]), ("new_for_tests(&g)", ["Rec::start("]), ("store_account(", ["rec::store(", "rec::store("]), ("store_accounts(", []), ("process_transaction(", ["transfer(&"]),
              ("SnapshotMinimizer::minimize", ["let small = |b: &Bank|"]), ("bank_from_snapshot", ["catch_unwind"]), ("commit_transactions", ["let (mut r, _) ="]), ("deactivate", []), ("set_epoch_stakes", []), ("transfer_from", [])]:
    for i, l in enumerate(t.split("\n")):
        if l.count(w) > sum(l.count(x) for x in by) and not (w == "bank_from_snapshot" and "snapshot_bank_utils::bank_from_snapshot_archives(&[accounts.path().into()]" in l): sys.exit(f"patch.py: line {i+1} has {w} without the recorder")
if not t.count("rec::stage(rec::SAVING)") == t.count("rec::stage(rec::OURS)") == t.count("rec::stage(rec::LOADING)") == t.count("self.rec.load("): sys.exit("patch.py: a snapshot is saved without its three stages")
if t.count("self.rec.load(") != t.count("snapshot_bank_utils::bank_from_snapshot_archives("): sys.exit("patch.py: a snapshot is loaded without the recorder")
open(dst, "w").write(t)
