// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! Sends jobs for our VM to a Solana node on this machine, each in one transaction, and prints what the node says about it.
//!
//!   send 127.0.0.1:8899 PAYER.json PROGRAM NAME=FILE ... NAME=ACCOUNT=FILE ...
//!
//! NAME=FILE sends the job in the transaction itself. NAME=ACCOUNT=FILE takes the job from an account of the chain, and compares
//! what it holds afterwards with FILE.

#![allow(dead_code)]
#[path = "../../../validator/load/src/rpc.rs"]
mod rpc;
#[path = "../../../validator/load/src/tx.rs"]
mod tx;

use {
    base64::{prelude::BASE64_STANDARD as B64, Engine},
    serde_json::json,
    std::{fs, thread::sleep, time::{Duration, Instant}},
    tx::{id, transaction, w, Ix},
};

/// The balances of the token accounts (165 bytes) in the memory of a job.
fn balances(job: &[u8]) -> Vec<u64> {
    let word = |at: usize| u64::from_le_bytes(job[at..at + 8].try_into().unwrap()) as usize;
    let mut at = 56;
    at += 8 + 16 * word(at);
    at += 8 + 8 * word(at);
    at += 8 + word(at).next_multiple_of(8);
    let (n, mut found) = (word(at), vec![]);
    at += 8;
    for _ in 0..n {
        let given = word(at + 24);
        if word(at + 16) == 165 && given == 165 {
            found.push(word(at + 32 + 64) as u64);
        }
        at += 32 + given.next_multiple_of(8);
    }
    found
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let payer = solana_keypair::read_keypair_file(&a[1]).expect("the payer's key");
    let (mut node, program, budget) = (rpc::Rpc::new(&a[0]), id(&a[2]), id("ComputeBudget111111111111111111111111111111"));
    let account = |node: &mut rpc::Rpc, key: &str| {
        let v = node.call("getAccountInfo", json!([key, {"encoding": "base64", "commitment": "confirmed"}])).unwrap();
        B64.decode(v["value"]["data"][0].as_str().expect("the account")).unwrap()
    };
    println!("{}", node.call("getVersion", json!([])).unwrap());
    for job in &a[3..] {
        let part: Vec<&str> = job.split('=').collect();
        let (metas, data) = if part.len() == 2 { (vec![], fs::read(part[1]).unwrap()) } else { (vec![w(id(part[1]))], vec![]) };
        // all that a transaction may ask for: 1.4 million compute units and 256 KiB of heap
        let ask = |kind: u8, n: u32| Ix { program: budget, metas: vec![], data: [&[kind][..], &n.to_le_bytes()].concat() };
        let ixs = [ask(2, 1_400_000), ask(1, 256 << 10), Ix { program, metas, data }];
        let hash = node.blockhash("confirmed").unwrap().0;
        let (bytes, signature) = transaction(&payer, &[], &ixs, &hash, None);
        println!("\n== {}: one transaction of {} bytes\nsignature {signature}", part[0], bytes.len());
        let before = (part.len() == 3).then(|| account(&mut node, part[1]));
        // with a trial run first: the node says at once what is wrong
        node.call("sendTransaction", json!([B64.encode(&bytes), {"encoding": "base64", "preflightCommitment": "confirmed"}])).expect("the node's trial run");
        let start = Instant::now();
        let got = loop {
            let v = node.call("getTransaction", json!([signature, {"encoding": "json", "commitment": "confirmed", "maxSupportedTransactionVersion": 0}])).unwrap();
            if !v.is_null() { break v }
            assert!(start.elapsed() < Duration::from_secs(40), "the node did not take it");
            sleep(Duration::from_millis(200));
        };
        println!("slot {}, error: {}, {} compute units", got["slot"], got["meta"]["err"], got["meta"]["computeUnitsConsumed"]);
        for line in got["meta"]["logMessages"].as_array().unwrap() {
            println!("  {}", line.as_str().unwrap());
        }
        if let Some(before) = before {
            let after = account(&mut node, part[1]);
            println!("token balances in the job: {:?} before, {:?} after", balances(&before), balances(&after));
            println!("the account's {} bytes are as expected: {}", after.len(), after == fs::read(part[2]).unwrap());
        }
    }
}
