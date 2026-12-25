//! Makes the cases and gives them to every path.
//!
//!     gen border FILE SEED                 write the border cases (seed 1: those of the results)
//!     gen check FILE                       only the reference: does it give the expected answers?
//!     gen compare FILE PATHS DIR           every case to every path, one table
//!     gen planted FILE MUTANTS DIR         which cases find which planted mistake
//!     gen drive PATHS DIR SECONDS SEED BATCH OUT [FIRST COUNT]
//!                                          random cases, in batches of at least BATCH
//!     gen merge OUT...                     add up what several `drive` counted
//!     gen one FILE N OUT                   copy case N to a file of its own
//!
//! Batch n of seed s starts the generator at s·1,000,000 + n, so a batch is the same on every
//! machine. DIR is for the files that go to and come from the programs. `drive` stops at the first
//! batch with a difference, keeps the case beside OUT, and writes a file STOP there.
mod border;
mod sign;
use border::*;
use common::{case::*, fips::*};
use sign::*;
use std::{collections::BTreeMap, fs, io::Write, path::Path, process::Command, time::Instant};

/// How often accepted signatures met each border. Only an accepted signature counts, because only
/// there c̃ checks the rounding of all 1,024 coefficients of w′approx. `cov` has one bit for each
/// value r in 0..q that such a coefficient had: without a hint, and with one.
struct Stats {
    n: BTreeMap<&'static str, u64>,
    cov: [Vec<u64>; 2],
}
impl Stats {
    fn new() -> Self {
        let w = Q as usize / 64 + 1;
        Stats { n: BTreeMap::new(), cov: [vec![0; w], vec![0; w]] }
    }
    fn add(&mut self, k: &'static str, by: u64) {
        *self.n.entry(k).or_default() += by
    }
    fn see(&mut self, c: &Case, s: &Option<Seen>) {
        self.add("cases", 1);
        let Some(s) = s else {
            self.add("refused before the arithmetic", 1);
            return;
        };
        let nz = s.z.iter().flatten().map(|x| x.abs()).max().unwrap();
        if nz == BOUND - 1 && c.exp == 1 {
            self.add("accepted with |z| = g1-b-1", 1)
        }
        if nz == BOUND {
            self.add("refused with |z| = g1-b", 1)
        }
        if nz >= BOUND {
            self.add("refused with |z| >= g1-b", 1)
        }
        if c.exp != 1 {
            return;
        }
        self.add("accepted", 1);
        self.add("coefficients of w' in accepted cases", 1024);
        let mut t = [0u64; 16];
        for i in 0..4 {
            for n in 0..256 {
                let (r, h) = (s.w[i][n], s.h[i][n] as usize);
                let (r1, r0) = decompose(r);
                self.cov[h][r as usize / 64] |= 1 << (r % 64);
                t[0] += h as u64;
                if r0 == 0 {
                    t[1] += 1;
                    t[2] += h as u64
                }
                if r0 == GAMMA2 {
                    t[3] += 1;
                    t[4] += h as u64
                }
                if r0 == -GAMMA2 {
                    t[5] += 1;
                    t[6] += h as u64
                }
                if r0 == 1 {
                    t[7] += 1
                }
                if r0 == -1 {
                    t[8] += 1
                }
                if r0 == 1 - GAMMA2 {
                    t[9] += 1
                }
                if r == Q - 1 {
                    t[10] += 1;
                    t[11] += h as u64
                }
                if r == 0 {
                    t[12] += 1
                }
                if r > Q - 1 - GAMMA2 {
                    t[13] += 1
                }
                if h == 1 && r1 == 43 && r0 > 0 {
                    t[14] += 1
                }
                if h == 1 && r1 == 0 && r0 <= 0 {
                    t[15] += 1
                }
            }
        }
        for (k, v) in [
            "hints set",
            "r0 = 0",
            "r0 = 0 with hint",
            "r0 = g2",
            "r0 = g2 with hint",
            "r0 = -g2 (r = q-g2)",
            "r0 = -g2 with hint",
            "r0 = 1",
            "r0 = -1",
            "r0 = 1-g2",
            "r = q-1",
            "r = q-1 with hint",
            "r = 0",
            "r in the top half step (Alg 36 line 3)",
            "hint wraps 43 -> 0",
            "hint wraps 0 -> 43",
        ]
        .into_iter()
        .zip(t)
        {
            self.add(k, v)
        }
    }
    fn save(&self, p: &str) {
        let mut t = String::new();
        for (k, v) in &self.n {
            t += &format!("{v}\t{k}\n")
        }
        fs::write(format!("{p}.txt"), t).unwrap();
        for h in 0..2 {
            fs::write(
                format!("{p}.cov{h}"),
                self.cov[h].iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>(),
            )
            .unwrap()
        }
    }
}
/// The proved program reads one request a line: `verify 44 KEY MESSAGE CONTEXT SIGNATURE`, in hex.
fn judge_input(cs: &[Case]) -> Vec<u8> {
    let mut o = Vec::new();
    for c in cs {
        o.extend(b"verify 44");
        for f in [&c.pk, &c.msg, &c.ctx, &c.sig] {
            o.push(b' ');
            for x in f.iter() {
                o.push(b"0123456789abcdef"[(x >> 4) as usize]);
                o.push(b"0123456789abcdef"[(x & 15) as usize])
            }
        }
        o.push(b'\n')
    }
    o
}
fn judge_answers(t: &[u8]) -> Vec<u8> {
    String::from_utf8_lossy(t)
        .lines()
        .map(|l| match l {
            "valid" => 1,
            "invalid" => 0,
            _ => 8,
        })
        .collect()
}

/// A line of paths.txt or mutants.txt: name|VARIABLE=VALUE,...|program|remark. A program
/// `judge:...` reads the proved program's text protocol, all others are runners.
struct PathDef {
    name: String,
    env: Vec<(String, String)>,
    bin: String,
    judge: bool,
    remark: String,
}
fn paths(f: &str) -> Vec<PathDef> {
    fs::read_to_string(f)
        .unwrap()
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let p: Vec<&str> = l.split('|').collect();
            PathDef {
                name: p[0].into(),
                env: p[1]
                    .split(',')
                    .filter(|s| !s.is_empty())
                    .map(|s| {
                        let (a, b) = s.split_once('=').unwrap();
                        (a.into(), b.into())
                    })
                    .collect(),
                bin: p[2].trim_start_matches("judge:").into(),
                judge: p[2].starts_with("judge:"),
                remark: p.get(3).unwrap_or(&"").to_string(),
            }
        })
        .collect()
}
/// The answers of one path. If its process dies, the cases are cut in halves until the one that
/// killed it is found; its answer is 7.
fn ask(p: &PathDef, cs: &[Case], dir: &str) -> Vec<u8> {
    let (inp, out) = (format!("{dir}/in"), format!("{dir}/out"));
    let _ = fs::remove_file(&out);
    let mut c = Command::new(&p.bin);
    c.envs(p.env.iter().cloned());
    let r = if p.judge {
        fs::write(&inp, judge_input(cs)).unwrap();
        let o = c.stdin(fs::File::open(&inp).unwrap()).output().unwrap();
        if o.status.success() {
            Some(judge_answers(&o.stdout))
        } else {
            None
        }
    } else {
        let mut b = Vec::new();
        for c in cs {
            c.write(&mut b)
        }
        fs::write(&inp, b).unwrap();
        let s = c.arg(&inp).arg(&out).status().unwrap();
        if s.success() {
            fs::read(&out).ok()
        } else {
            None
        }
    };
    match r {
        Some(v) if v.len() == cs.len() => v,
        _ if cs.len() == 1 => vec![7],
        _ => {
            let m = cs.len() / 2;
            let mut a = ask(p, &cs[..m], dir);
            a.extend(ask(p, &cs[m..], dir));
            a
        }
    }
}
/// Accepted or refused. Why a path refuses is not compared; other answers stay as they are.
fn yes(a: u8) -> u8 {
    if a == 1 {
        1
    } else if a == 0 || a == 2 {
        0
    } else {
        a
    }
}

/// At least `n` random cases, families 70 to 77.
fn batch(o: &mut Out, r: &mut Rng, n: usize) {
    let ks: Vec<Key> = (0..6).map(|_| Key::new(&r.bytes(32))).collect();
    let zs: Vec<PublicKey> = (0..6).map(|_| key0(&r.bytes(32))).collect();
    let ans: Vec<_> = zs.iter().map(normal_a).collect();
    while o.v.len() < n {
        // Agave's pull request 131 checks a transaction with the signer's 32-byte address as context.
        let cl = if r.us(4) > 0 { 32 } else { r.us(256) };
        let ctx = r.bytes(cl);
        let ml = [40, r.us(300), r.us(1400)][r.us(3)];
        let msg = r.bytes(ml);
        let pre = [0, cl as u8];
        let m: [&[u8]; 3] = [&pre, &ctx, &msg];
        let k = &ks[r.us(6)];
        let zi = r.us(6);
        let p = &zs[zi];
        match r.us(20) {
            0..=3 => {
                let s = sign(k, &m, r, ZRule::Rule, true).unwrap();
                o.push(70, Some(true), &k.p, &ctx, &msg, s.clone());
                for _ in 0..2 {
                    let mut t = s.clone();
                    let (mut c, mut g, mut b) = (ctx.clone(), msg.clone(), k.p.bytes.clone());
                    let x = 1 + r.us(255) as u8;
                    match r.us(8) {
                        0 if !c.is_empty() => {
                            let i = r.us(c.len());
                            c[i] ^= x
                        }
                        1 if !g.is_empty() => {
                            let i = r.us(g.len());
                            g[i] ^= x
                        }
                        2 => b[32 + r.us(PK - 32)] ^= x,
                        3 => t[r.us(32)] ^= x,
                        4 | 5 => t[2336 + r.us(84)] ^= x,
                        _ => t[32 + r.us(2304)] ^= x,
                    }
                    let q = if b == k.p.bytes { k.p.clone() } else { PublicKey::with_a(&b, k.p.a) };
                    o.push(74, None, &q, &c, &g, t)
                }
            }
            4..=6 => {
                let r0 = r.us(3) == 0;
                let s = sign(k, &m, r, ZRule::Off, r0).unwrap();
                o.push(71, None, &k.p, &ctx, &msg, s)
            }
            7..=11 => {
                for _ in 0..3 {
                    let z = rand_z(r);
                    let c = if r.us(3) == 0 { r.us(81) } else { 80 };
                    let hh = rand_hint(r, c);
                    o.push(72, Some(true), p, &ctx, &msg, forge0(p, &m, &z, &hh, &hint_pack(&hh).unwrap()))
                }
            }
            12..=15 => {
                let step = r.range(0, 44);
                let t = if r.us(6) == 0 { Q - 1 - r.range(0, 3) } else { step * 2 * GAMMA2 + OFF[r.us(10)] };
                if t >= 0 && t < Q {
                    aimed(o, p, &ans[zi], r, t, &ctx, &msg, [73, 73, 77])
                }
            }
            16 | 17 => {
                let c = 2 + r.us(79);
                let hh = rand_hint(r, c);
                let mut y = hint_pack(&hh).unwrap();
                for _ in 0..1 + r.us(2) {
                    match r.us(4) {
                        0 => {
                            let i = r.us(c);
                            let j = r.us(c);
                            y.swap(i, j)
                        }
                        1 => {
                            let i = r.us(c - 1);
                            y[i + 1] = y[i]
                        }
                        2 => y[80 + r.us(4)] = r.us(90) as u8,
                        _ => y[r.us(80)] = r.next() as u8,
                    }
                }
                // read without any of the rules of Algorithm 21
                let mut l = NO_HINT;
                let mut ix = 0;
                for i in 0..4 {
                    while ix < (y[80 + i] as usize).min(80) {
                        l[i][y[ix] as usize] = 1;
                        ix += 1
                    }
                }
                let z = rand_z(r);
                o.push(75, None, p, &ctx, &msg, forge0(p, &m, &z, &l, &y))
            }
            _ => {
                let mut t1 = ZERO_VEC;
                for c in t1.iter_mut().flatten() {
                    if r.us(2) == 0 {
                        *c = 1023
                    }
                }
                for _ in 0..r.us(3) {
                    t1[r.us(4)][r.us(256)] = [1, 1022][r.us(2)]
                }
                let q = PublicKey::with_a(&PublicKey::encode(&p.bytes[..32], &t1), p.a);
                if let Some(s) = forge_small(&q, &m, &rand_z(r)) {
                    o.push(76, Some(true), &q, &ctx, &msg, s)
                }
            }
        }
    }
}
/// One line for each family: `=` where a path gave every expected answer. Returns how many answers
/// differ.
fn table(cs: &[Case], res: &[(String, Vec<u8>)]) -> usize {
    print!("family\tcases\taccept");
    for (n, _) in res {
        print!("\t{n}")
    }
    println!();
    for (id, name) in FAMS {
        let ix: Vec<usize> = (0..cs.len()).filter(|&i| cs[i].fam == *id).collect();
        if ix.is_empty() {
            continue;
        }
        print!("{id}\t{}\t{}", ix.len(), ix.iter().filter(|&&i| cs[i].exp == 1).count());
        for (_, a) in res {
            let bad = ix.iter().filter(|&&i| yes(a[i]) != cs[i].exp).count();
            print!("\t{}", if bad == 0 { "=".to_string() } else { format!("{bad} DIFFER") })
        }
        println!("\t{name}")
    }
    println!("answers of each path: 1 accepted, 0 refused, 2 refused when the key or signature was read");
    for (n, a) in res {
        let mut c = BTreeMap::new();
        for x in a {
            *c.entry(*x).or_insert(0) += 1
        }
        println!("  {n}: {c:?}")
    }
    let bad: usize = res.iter().map(|(_, a)| (0..cs.len()).filter(|&i| yes(a[i]) != cs[i].exp).count()).sum();
    println!("{} cases, {} paths: {bad} differences", cs.len(), res.len());
    bad
}
/// For each planted mistake: how many cases find it, and in which families.
fn planted(cs: &[Case], defs: &[PathDef], dir: &str) {
    let mut found = 0;
    for p in defs {
        let a = ask(p, cs, dir);
        let mut fam: BTreeMap<u16, usize> = BTreeMap::new();
        for (i, c) in cs.iter().enumerate() {
            if yes(a[i]) != c.exp {
                *fam.entry(c.fam).or_default() += 1
            }
        }
        let n: usize = fam.values().sum();
        found += (n > 0) as usize;
        let list: Vec<String> = fam.iter().map(|(f, n)| format!("{f}: {n}")).collect();
        println!("{}\t{n}\t{}\t{}", p.name, p.remark, list.join(", "))
    }
    println!("{found} of {} programs give a wrong answer", defs.len());
}
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map_or("", |x| x) {
        "border" => {
            let mut st = Stats::new();
            let mut f = |c: &Case, s: &Option<Seen>| st.see(c, s);
            let mut o = Out { v: vec![], f: Some(&mut f) };
            border(&mut o, a[2].parse().unwrap());
            let mut b = Vec::new();
            for c in &o.v {
                c.write(&mut b)
            }
            println!("{} cases, {} bytes", o.v.len(), b.len());
            fs::write(&a[1], b).unwrap();
            st.save(&format!("{}.stats", a[1]))
        }
        "check" => {
            let cs = read_all(&fs::read(&a[1]).unwrap());
            let bad: Vec<usize> = (0..cs.len())
                .filter(|&i| {
                    cs[i].exp != 255
                        && verify_bytes(&cs[i].pk, &cs[i].ctx, &cs[i].msg, &cs[i].sig) as u8 != cs[i].exp
                })
                .collect();
            println!("reference: {} cases, {} differ {bad:?}", cs.len(), bad.len());
            std::process::exit(!bad.is_empty() as i32)
        }
        "compare" => {
            let cs = read_all(&fs::read(&a[1]).unwrap());
            fs::create_dir_all(&a[3]).unwrap();
            let res: Vec<_> = paths(&a[2]).iter().map(|p| (p.name.clone(), ask(p, &cs, &a[3]))).collect();
            let bad = table(&cs, &res);
            for (n, r) in &res {
                for (i, c) in cs.iter().enumerate() {
                    if yes(r[i]) != c.exp {
                        println!("DIFF {n} case {i} family {} standard {} answer {}", c.fam, c.exp, r[i])
                    }
                }
            }
            std::process::exit((bad > 0) as i32)
        }
        "planted" => {
            let cs = read_all(&fs::read(&a[1]).unwrap());
            fs::create_dir_all(&a[3]).unwrap();
            planted(&cs, &paths(&a[2]), &a[3])
        }
        "one" => {
            let cs = read_all(&fs::read(&a[1]).unwrap());
            let mut b = Vec::new();
            cs[a[2].parse::<usize>().unwrap()].write(&mut b);
            fs::write(&a[3], b).unwrap()
        }
        "drive" => {
            let ps = paths(&a[1]);
            let dir = &a[2];
            fs::create_dir_all(dir).unwrap();
            let secs: u64 = a[3].parse().unwrap();
            let seed: u64 = a[4].parse().unwrap();
            let n: usize = a[5].parse().unwrap();
            let out = &a[6];
            let first: u64 = a.get(7).map_or(0, |x| x.parse().unwrap());
            let count: u64 = a.get(8).map_or(u64::MAX, |x| x.parse().unwrap());
            let t = Instant::now();
            let mut st = Stats::new();
            let mut fam: BTreeMap<(u16, u8), u64> = BTreeMap::new();
            let mut round = 0u64;
            let stop = format!("{}/STOP", Path::new(out).parent().unwrap().display());
            while round < count && t.elapsed().as_secs() < secs && !Path::new(&stop).exists() {
                let bs = seed * 1_000_000 + first + round;
                let mut r = Rng(bs);
                let mut f = |c: &Case, s: &Option<Seen>| st.see(c, s);
                let mut o = Out { v: vec![], f: Some(&mut f) };
                batch(&mut o, &mut r, n);
                let cs = o.v;
                for c in &cs {
                    *fam.entry((c.fam, c.exp)).or_default() += 1
                }
                for p in &ps {
                    let ans = ask(p, &cs, dir);
                    for (i, c) in cs.iter().enumerate() {
                        if yes(ans[i]) != c.exp {
                            let mut b = Vec::new();
                            c.write(&mut b);
                            fs::write(format!("{out}.diff.{}.{bs}.{i}", p.name), b).unwrap();
                            let mut g = fs::OpenOptions::new().create(true).append(true).open(&stop).unwrap();
                            writeln!(
                                g,
                                "{} batch {bs} case {i} family {} standard {} answer {}",
                                p.name, c.fam, c.exp, ans[i]
                            )
                            .unwrap()
                        }
                    }
                }
                round += 1;
                if round % 10 == 1 {
                    st.save(out);
                }
            }
            st.save(out);
            let mut s = format!(
                "seed {seed} first batch {first} batches {round} of {n} paths {} seconds {}\n",
                ps.len(),
                t.elapsed().as_secs()
            );
            for ((f, e), c) in fam {
                s += &format!("family {f} standard {e}: {c}\n")
            }
            fs::write(format!("{out}.run"), s).unwrap()
        }
        "merge" => {
            let mut n: BTreeMap<String, u64> = BTreeMap::new();
            let mut fam: BTreeMap<(u16, u8), u64> = BTreeMap::new();
            let mut cov = [vec![0u8; 0], vec![0u8; 0]];
            for f in &a[1..] {
                // family F standard E: N
                for l in fs::read_to_string(format!("{f}.run")).unwrap().lines().skip(1) {
                    let w: Vec<&str> = l.split([' ', ':']).collect();
                    *fam.entry((w[1].parse().unwrap(), w[3].parse().unwrap())).or_default() +=
                        w[5].parse::<u64>().unwrap()
                }
                for l in fs::read_to_string(format!("{f}.txt")).unwrap().lines() {
                    let (v, k) = l.split_once('\t').unwrap();
                    *n.entry(k.into()).or_default() += v.parse::<u64>().unwrap()
                }
                for h in 0..2 {
                    let b = fs::read(format!("{f}.cov{h}")).unwrap();
                    if cov[h].is_empty() {
                        cov[h] = b
                    } else {
                        for (x, y) in cov[h].iter_mut().zip(b) {
                            *x |= y
                        }
                    }
                }
            }
            println!("family\tcases\tthe standard says");
            for ((id, e), c) in fam {
                let name = FAMS.iter().find(|f| f.0 == id).unwrap().1;
                println!("{id}\t{c}\t{}\t{name}", if e == 1 { "accept" } else { "refuse" })
            }
            for (k, v) in n {
                println!("{v}\t{k}")
            }
            for h in 0..2 {
                println!(
                    "values of r (of 8380417) seen in an accepted signature, hint {h}: {}",
                    cov[h].iter().map(|b| b.count_ones()).sum::<u32>()
                )
            }
        }
        x => panic!("no command {x}, see the top of gen/src/main.rs"),
    }
}
