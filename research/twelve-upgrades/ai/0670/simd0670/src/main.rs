//! Runs the tests in this process, in the way that the switches choose (see ways.rs), and prints a line for each group of transactions. The tests in
//! tests/ compare these lines between all ways, and with those of the engine before the upgrade.
//!
//! simd0670 K/N SEEDS CHAINS [without]: part K of N, so many transactions by chance in each group, with the first of `CHAINS`. `without`: only what
//! needs no feature.
//! RS_ROWS=1: every transaction in a line of its own, RS_ROWS=text: with all that it has left behind.

use {
    sha2::{Digest, Sha256},
    simd0670::{chain, lab::Lab, model, rules, ways, *},
    std::collections::BTreeMap,
};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (part, parts) = args[1].split_once("/").expect("K/N");
    let (part, parts): (usize, usize) = (part.parse().unwrap(), parts.parse().unwrap());
    let seeds: u64 = args[2].parse().unwrap();
    let chains: usize = args[3].parse().unwrap();
    let only_without = args.get(4).is_some_and(|x| x == "without");
    let rows = std::env::var("RS_ROWS").unwrap_or_default();

    let mut k = 0;
    let mut mine = || {
        k += 1;
        (k - 1) % parts == part
    };
    let mut errors = BTreeMap::<String, u64>::new();
    let mut group = |name: String, lab: &mut Lab| {
        let (mut all, mut ok) = (Sha256::new(), 0);
        for row in lab.rows.drain(..) {
            ok += row.receipt.ok() as u64;
            *errors.entry(row.receipt.status.split("Custom(").next().unwrap().to_string()).or_default() += 1;
            match &rows[..] {
                "" => {}
                "text" => println!("{}\n{}", row.name, row.receipt.text()),
                _ => println!("{} {} {}\n  {}", row.receipt.hash(), row.receipt.units, row.receipt.status, row.name),
            }
            all.update(row.receipt.hash());
        }
        println!("{name}: {ok} successful, {}", &hex(&all.finalize())[..32]);
    };
    let mut i = 0;
    for chain in CHAINS.into_iter().take(chains) {
        for loader in [Loader::V1, Loader::V2, Loader::V3] {
            for sbpf in [Sbpf::V0, Sbpf::V3] {
                i += 1;
                // the called program: of both kinds, and of the two loaders whose programs others can call
                let b = program([Loader::V3, Loader::V2][i % 2], [Sbpf::V0, Sbpf::V3][i / 2 % 2], 1);
                let a = program(loader, sbpf, 0);
                let name = format!("{chain:?} {loader:?} {sbpf:?} calls {:?} {:?}", b.loader, b.sbpf);
                if mine() && !only_without {
                    let mut lab = Lab::new(chain, a, b);
                    rules::all(&mut lab);
                    group(format!("rules, {name}"), &mut lab);
                    model::compare(&mut lab, i as u64 * seeds..(i as u64 + 1) * seeds);
                    group(format!("model, {name}"), &mut lab);
                }
                if mine() {
                    for line in chain::without(chain, a, b, seeds.div_ceil(4)) {
                        println!("without, {name}, {line}");
                    }
                }
            }
        }
        if mine() && !only_without {
            println!("blocks, {chain:?}: {}", chain::same_state(chain));
        }
        if mine() && !only_without {
            println!("activation, {chain:?}: {}", chain::activation(chain));
        }
    }
    let lab = World::new(CHAINS[0], vec![]);
    for (who, n) in ways::ran(&lab.bank) {
        println!("# ran {who} {n}");
    }
    for (status, n) in errors {
        println!("# result {n} {status}");
    }
}
