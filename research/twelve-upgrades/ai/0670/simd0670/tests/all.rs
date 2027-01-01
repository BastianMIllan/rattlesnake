//! Starts the binary of this crate once for each way in which the engine runs a program, in several parts, and compares what they have printed.
//! SIMD0670_SEEDS=n: other than the usual number of transactions by chance in each group.

use {
    simd0670::ways::{self, Way},
    std::{
        collections::BTreeMap,
        process::Command,
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering::Relaxed},
        },
    },
};

/// parts of a way, and how many run at the same time
const PARTS: usize = 6;
const JOBS: usize = 12;

struct Output {
    /// sorted
    lines: Vec<String>,
    ran: BTreeMap<String, u64>,
    results: BTreeMap<String, u64>,
}

/// One test after the other: together they would need too many processors.
static TURN: Mutex<()> = Mutex::new(());

fn run(ways: &[Way], seeds: usize, only: &[&str]) -> Vec<Output> {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let next = AtomicUsize::new(0);
    let texts: Vec<Mutex<String>> = ways.iter().map(|_| Mutex::default()).collect();
    std::thread::scope(|scope| {
        for _ in 0..JOBS {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Relaxed);
                    let Some(way) = ways.get(i / PARTS) else { return };
                    let mut command = Command::new(env!("CARGO_BIN_EXE_simd0670"));
                    for (name, _) in std::env::vars().filter(|(name, _)| name.starts_with("RS")) {
                        command.env_remove(name);
                    }
                    command.args([&format!("{}/{PARTS}", i % PARTS), &seeds.to_string(), &way.chains.to_string()]).args(only);
                    let out = command.envs(way.switches.iter().copied()).output().unwrap();
                    let err = String::from_utf8_lossy(&out.stderr);
                    let end: String = err.chars().rev().take(1500).collect::<Vec<_>>().into_iter().rev().collect();
                    assert!(out.status.success(), "{}, part {}: {}\n{end}", way.name, i % PARTS, out.status);
                    *texts[i / PARTS].lock().unwrap() += &String::from_utf8(out.stdout).unwrap();
                }
            });
        }
    });
    texts.into_iter().map(|text| output(&text.into_inner().unwrap())).collect()
}

fn output(text: &str) -> Output {
    let mut out = Output { lines: vec![], ran: BTreeMap::new(), results: BTreeMap::new() };
    for line in text.lines() {
        let Some(note) = line.strip_prefix("# ") else {
            out.lines.push(line.to_string());
            continue;
        };
        if let Some((who, n)) = note.strip_prefix("ran ").and_then(|x| x.split_once(" ")) {
            *out.ran.entry(who.to_string()).or_default() += n.parse::<u64>().unwrap();
        } else if let Some((n, status)) = note.strip_prefix("result ").and_then(|x| x.split_once(" ")) {
            *out.results.entry(status.to_string()).or_default() += n.parse::<u64>().unwrap();
        }
    }
    out.lines.sort();
    out
}

/// Every line has to be the same, and the programs must really have been run by those whom the way is about.
fn compare(ways: &[Way], outputs: &[Output], right: &[String]) {
    for (way, out) in ways.iter().zip(outputs) {
        let right: Vec<&String> = right.iter().filter(|line| simd0670::CHAINS[..way.chains].iter().any(|c| line.contains(&format!("{c:?}")))).collect();
        assert_eq!(right.len(), out.lines.len(), "{}: another number of lines", way.name);
        for (right, line) in right.iter().zip(&out.lines) {
            assert_eq!(*right, line, "{}", way.name);
        }
        for (who, n) in &out.ran {
            assert_eq!(way.by.contains(&who.as_str()), *n > 0, "{}: {who} has run {n}", way.name);
        }
        println!("{}: {} lines are the same; run by {:?}", way.name, right.len(), out.ran);
    }
}

fn seeds(usual: usize) -> usize {
    std::env::var("SIMD0670_SEEDS").map_or(usual, |x| x.parse().unwrap())
}

/// With the feature: the rules, the comparison with the older calls, the blocks and the activation, in every way.
#[test]
fn with_the_feature() {
    let ways = ways::all();
    let outputs = run(&ways, seeds(100), &[]);
    let results = &outputs[0].results;
    let ok = results["Ok(())"];
    let all: u64 = results.values().sum();
    println!("{all} transactions in each way, {ok} successful, {} kinds of errors", results.len() - 1);
    // (most of the rules are about mistakes of a program)
    assert!(ok > 1000 && results.len() > 20, "too little happens: {results:?}");
    compare(&ways, &outputs, &outputs[0].lines);
}

/// Without the feature: the same as before the upgrade. The file was written by the engine without it (commit 13bfa09), see README.md.
#[test]
fn without_the_feature() {
    let ways = ways::all();
    let outputs = run(&ways, 200, &["without"]);
    let before = output(include_str!("before.txt"));
    assert_eq!(before.lines.len(), 108);
    compare(&ways, &outputs, &before.lines);
}
