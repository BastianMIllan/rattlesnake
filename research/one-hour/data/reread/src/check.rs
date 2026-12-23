// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//! Reads a whole window: workers look at the blocks one by one, the calling thread puts the results in order.
use crate::{
    accounts::{Accounts, Counts},
    block::{self, Facts, REC, ROW, Sums},
    bytes::{Key, R, hex, u32_at, u64_at, unb58},
    ledger::Ledger,
    tx::Programs,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    os::unix::fs::FileExt,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

pub struct Options {
    pub threads: usize,
    /// check the signatures of every n-th block, 0: none
    pub signatures: usize,
    /// compare with window.json
    pub sums: bool,
    pub quiet: bool,
    /// file for the transactions that name a loader
    pub loaders: Option<String>,
    /// addresses: every transaction that names one is printed
    pub find: Vec<String>,
}
fn load(p: &str) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap()
}
fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_else(|| panic!("{k} is missing"))
}
fn sum_of(p: &str) -> String {
    let (f, mut h, mut b, mut at) = (File::open(p).unwrap(), Sha256::new(), vec![0; 8 << 20], 0);
    loop {
        let n = f.read_at(&mut b, at).unwrap();
        if n == 0 {
            return hex(&h.finalize());
        }
        h.update(&b[..n]);
        at += n as u64;
    }
}
/// Row 0: the parent slot, only hashes, leader, height and time.
fn parent_row(r: &[u8], parent: &Value, last_hash: &Key) -> R<()> {
    let empty = |a: usize, b: usize| r[a..b].iter().all(|x| *x == 0);
    let same = |a: usize, k: &str| r[a..a + 32] == unb58(text(parent, k));
    let wrong = if u32_at(r, 16) != 4 || !empty(20, 72) || !empty(296, ROW) || !empty(92, 96) {
        "form"
    } else if u64_at(r, 0) != parent["slot"].as_u64().unwrap() || u64_at(r, 8) != parent["parent_slot"].as_u64().unwrap() {
        "slot"
    } else if u64_at(r, 72) != parent["block_height"].as_u64().unwrap() {
        "height"
    } else if !same(224, "bank_hash") || !same(160, "block_id") || !same(96, "leader") {
        "bank hash, block id or leader"
    } else if r[256..288] != last_hash[..] {
        "blockhash is not the newest of the queue"
    } else {
        return Ok(());
    };
    Err(format!("row of the parent: {wrong}"))
}
pub fn check(dir: &str, o: &Options) -> (Vec<String>, Value) {
    let mut bad: Vec<String> = vec![];
    let slots = std::fs::read(format!("{dir}/slots.idx")).unwrap();
    let (blocks, receipts) = (File::open(format!("{dir}/blocks.bin")).unwrap(), File::open(format!("{dir}/receipts.bin")).unwrap());
    let parent = load(&format!("{dir}/parent/parent.json"));
    let epoch = parent["epoch"].as_u64().unwrap();
    let schedule = std::fs::read(format!("{dir}/parent/schedule-{epoch}.bin")).unwrap();
    let ranks: Vec<(Key, Key)> = load(&format!("{dir}/parent/ranks.json")).as_array().unwrap().iter().map(|r| (unb58(text(r, "vote")), unb58(text(r, "identity")))).collect();
    let map = load(&format!("{dir}/parent/mainnet-rank-map-{epoch}.json"));
    let map: BTreeMap<Key, u64> = map["entries"].as_array().unwrap().iter().map(|r| (unb58(text(r, "vote_pubkey")), r["rank"].as_u64().unwrap())).collect();
    let published: Vec<u64> = ranks.iter().map(|r| map[&r.0]).collect();
    let queue: Vec<Key> = load(&format!("{dir}/parent/hashes.json")).as_array().unwrap().iter().map(|r| unb58(text(r, "hash"))).collect();
    let roots = std::fs::read(format!("{dir}/parent/roots.bin")).unwrap();
    let p = parent["slot"].as_u64().unwrap();
    if queue.len() != 301 || roots.len() != 2400 || u64_at(&roots, 0) != p || roots.chunks_exact(8).map(|x| u64_at(x, 0)).collect::<Vec<_>>().windows(2).any(|w| w[1] >= w[0]) {
        bad.push("parent: queue of blockhashes or roots".into());
    }
    let row = |i: usize| &slots[ROW * i..ROW * (i + 1)];
    let n = slots.len() / ROW;
    if slots.len() % ROW != 0 || n < 2 {
        bad.push("slots.idx: length".into());
        return (bad, json!(null));
    }
    if let Err(e) = parent_row(row(0), &parent, queue.last().unwrap()) {
        bad.push(e);
    }
    // numbering, skipped slots, places
    let mut live = vec![]; // row, row of the parent
    let (mut before, mut place, mut first, mut skipped) = (0usize, 0u64, 0u64, 0u64);
    for i in 0..n {
        let r = row(i);
        if u64_at(r, 0) != p + i as u64 {
            bad.push(format!("row {i}: slot {}", u64_at(r, 0)));
        }
        if i > 0 && u32_at(r, 16) & 1 != 0 {
            skipped += 1;
            if u32_at(r, 16) != 1 || r[8..16].iter().chain(&r[20..]).any(|x| *x != 0) {
                bad.push(format!("slot {}: skipped, but its row is not empty", p + i as u64));
            }
            continue;
        }
        if let Err(e) = block::leader(r, &schedule, &ranks, &published) {
            bad.push(e);
        }
        if i == 0 {
            continue;
        }
        if u32_at(r, 16) & !2 != 0 || u64_at(r, 24) != place || u64_at(r, 40) != first {
            bad.push(format!(
                "slot {}: flags {}, place {} (should be {place}), first transaction {} (should be {first})",
                p + i as u64,
                u32_at(r, 16),
                u64_at(r, 24),
                u64_at(r, 40)
            ));
        }
        place = (u64_at(r, 24) + u64_at(r, 32)).next_multiple_of(8);
        first = u64_at(r, 40) + u32_at(r, 48) as u64;
        live.push((i, before));
        before = i;
    }
    let (size, count) = (blocks.metadata().unwrap().len(), receipts.metadata().unwrap().len());
    if place != size || first * REC as u64 != count {
        bad.push(format!("blocks.bin has {size} bytes, the rows end at {place}; receipts.bin has {count}, the rows end at {}", first * REC as u64));
    }
    let accounts = Accounts::open(dir);
    // a feature decides whether the vote program counts as a cheap one
    let feature = |k: &str| accounts.as_ref().and_then(|a| a.data(k).ok()).is_some_and(|d| d.len() == 9 && d[0] == 1);
    let programs = Programs::new(feature(VOTE_FEATURE));
    let mut account_part: Option<(Counts, String, Vec<String>)> = None;
    let mut sums: BTreeMap<String, String> = BTreeMap::new();
    let mut total = Sums::default();
    let mut ledger = Ledger::new(&programs, accounts.as_ref(), &queue);
    ledger.find = o.find.iter().map(|k| unb58(k)).collect();
    let (next, done) = (AtomicUsize::new(0), (Mutex::new((0usize, BTreeMap::<usize, (Facts, Vec<u8>)>::new())), Condvar::new()));
    let live = &live;
    std::thread::scope(|s| {
        let of_accounts = accounts.as_ref().map(|a| {
            let before = (parent["parent_slot"].as_u64().unwrap(), unb58(text(&parent, "parent_hash")));
            let last = *queue.last().unwrap();
            s.spawn(move || {
                let mut bad = vec![];
                let (n, sum) = a.check(p, before, &last, &mut bad);
                (n, sum, bad)
            })
        });
        let of_files = o.sums.then(|| {
            let names: Vec<String> = load(&format!("{dir}/window.json"))["files"].as_object().unwrap().keys().filter(|k| *k != "accounts.bin").cloned().collect();
            s.spawn(move || names.into_iter().map(|k| (k.clone(), sum_of(&format!("{dir}/{k}")))).collect::<BTreeMap<_, _>>())
        });
        for _ in 0..o.threads {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some((i, before)) = live.get(k) else { return };
                    {
                        // not more than 64 blocks ahead, so that memory stays small
                        let mut g = done.0.lock().unwrap();
                        while k > g.0 + 64 {
                            g = done.1.wait(g).unwrap();
                        }
                    }
                    let r = row(*i);
                    let (at, len) = (u64_at(r, 24), u64_at(r, 32) as usize);
                    let mut packed = vec![0; len.next_multiple_of(8).min(size.saturating_sub(at) as usize)];
                    let inside = u64_at(r, 40).saturating_add(u32_at(r, 48) as u64).saturating_mul(REC as u64) <= count;
                    let mut recs = vec![0; if inside { REC * u32_at(r, 48) as usize } else { 0 }];
                    let ok =
                        inside && packed.len() >= len && blocks.read_exact_at(&mut packed, at).is_ok() && receipts.read_exact_at(&mut recs, REC as u64 * u64_at(r, 40)).is_ok();
                    let f = if ok {
                        let signatures = o.signatures > 0 && k % o.signatures == 0;
                        let mut f = block::check(r, row(*before), &packed[..len], &recs, &programs, signatures);
                        if packed[len..].iter().any(|x| *x != 0) {
                            f.problems.push(format!("slot {}: bytes behind the block are not zero", u64_at(r, 0)));
                        }
                        f
                    } else {
                        Facts { problems: vec![format!("slot {}: its place lies outside the files", u64_at(r, 0))], ..Default::default() }
                    };
                    done.0.lock().unwrap().1.insert(k, (f, recs));
                    done.1.notify_all();
                }
            });
        }
        for (k, (i, _)) in live.iter().enumerate() {
            let (f, recs) = {
                let mut g = done.0.lock().unwrap();
                loop {
                    if let Some(x) = g.1.remove(&k) {
                        g.0 = k + 1;
                        done.1.notify_all();
                        break x;
                    }
                    g = done.1.wait(g).unwrap();
                }
            };
            let r = row(*i);
            let slot = u64_at(r, 0);
            total.add(&f.sums);
            bad.extend(f.problems.iter().cloned());
            for (about, id, finality) in &f.certificates {
                // validators have signed this block id. Votes for a block count even if its slot was skipped in the end
                if (p..slot).contains(about) {
                    let q = row((about - p) as usize);
                    if u32_at(q, 16) & 1 != 0 && !finality {
                        ledger.stats.votes_for_a_block_left_out += 1;
                    } else if u32_at(q, 16) & 1 != 0 || q[160..192] != id[..] {
                        bad.push(format!("slot {slot}: a certificate names another block id for slot {about}"));
                    } else {
                        ledger.stats.certificates_that_fit += 1;
                    }
                } else if *about >= slot {
                    bad.push(format!("slot {slot}: a certificate for slot {about}"));
                }
            }
            ledger.block(slot, r[256..288].try_into().unwrap(), &f, &recs, &mut bad);
            if !o.quiet && (k + 1) % 2048 == 0 {
                eprintln!("{} blocks, {} transactions, {} problems", k + 1, total.transactions, bad.len());
            }
        }
        account_part = of_accounts.map(|h| h.join().unwrap());
        sums = of_files.map_or(BTreeMap::new(), |h| h.join().unwrap());
    });
    {
        // a reader that stops early (head) is no error
        use std::io::Write;
        let mut out = std::io::stdout().lock();
        let _ = ledger.found.iter().try_for_each(|l| writeln!(out, "{l}"));
    }
    if let Some(f) = &o.loaders {
        std::fs::write(f, ledger.loaders.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    }
    let leaders: BTreeSet<&[u8]> = live.iter().map(|(i, _)| &row(*i)[96..128]).collect();
    let mut found = json!({"transactions":total.transactions,"failed":total.failed,"signatures":total.signatures,"units":total.units,"entries":total.entries,
        "bytes_of_blocks":total.body,"leaders":leaders.len(),"logs_cut":total.cut,"transaction_versions":total.versions});
    let mut counts = json!(null);
    if let Some((n, sum, b)) = account_part {
        bad.extend(b);
        counts = json!({"present":n.present,"absent":n.absent,"bytes":n.bytes,"programs":n.programs,"programs_closed_before":n.closed});
        sums.insert("accounts.bin".into(), sum);
    }
    if o.sums {
        let w = load(&format!("{dir}/window.json"));
        if w["totals"] != found {
            bad.push(format!("window.json: totals {} but counted {found}", w["totals"]));
        }
        if (w["slots"].as_u64(), w["produced"].as_u64(), w["skipped"].as_u64()) != (Some(n as u64 - 1), Some(live.len() as u64), Some(skipped)) {
            bad.push("window.json: number of slots".into());
        }
        for (k, v) in w["files"].as_object().unwrap() {
            if sums.get(k).map(String::as_str) != v.as_str() {
                bad.push(format!("window.json: SHA-256 of {k}"));
            }
        }
        if accounts.is_some() && ["present", "absent", "bytes"].iter().any(|k| w["accounts"][k] != counts[k]) {
            bad.push(format!("window.json: accounts {} but counted {counts}", w["accounts"]));
        }
    }
    found["fees"] = json!(total.fees);
    let st = &ledger.stats;
    let report = json!({"slots":n-1,"blocks":live.len(),"skipped":skipped,"blocks_without_transactions":total.without_transactions,"totals":found,"accounts":counts,
        "charged_but_not_run":total.fee_only,"errors_by_kind":total.errors.iter().map(|(k,v)|(k.to_string(),json!(v))).collect::<serde_json::Map<_,_>>(),
        "every_fee_recomputed":total.transactions,"whole_receipts_recomputed":total.simple,"lookups_that_fit":st.lookups_that_fit,"lookups_not_resolved":st.lookups_not_resolved,
        "first_not_resolved":ledger.not_resolved.iter().take(12).collect::<Vec<_>>(),"balances_of_payers_recomputed":st.balances_that_fit,"transactions_with_a_nonce":st.nonces,
        "tables_made":st.tables_made,"tables_extended":st.tables_extended,"certificates_that_fit":st.certificates_that_fit,"certificates_for_votes_on_a_block_left_out":st.votes_for_a_block_left_out,"signatures_of_every_nth_block":o.signatures,
        "vote_program_is_ordinary":programs.vote_is_ordinary,"checked_against_window_json":o.sums,"problems":bad.len()});
    (bad, report)
}
/// Feature that takes the vote program from the list of cheap programs.
pub const VOTE_FEATURE: &str = "AnAP9zPV4KL7czAPQbFhpDKV2tx7g4UGNbK9wvXwjaRo";
