// replay trades   runs the 30 trades of ../trades.json with ../swap.so and prints what each one takes
// replay life     opens a pool with ../swap.so and plays it to the end, until everybody has left (life.rs)
// The machine is LiteSVM, a local Solana that uses the validator's own runtime (Agave 4.3.2) with the features that are on today.
// The two token programs are the files from the chain (node ../chain.mjs programs).
use litesvm::LiteSVM;
use serde_json::Value;
use sha2::{Digest, Sha256};
use solana_account::{Account, AccountSharedData};
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_message::{Message, VersionedMessage};
use solana_transaction::versioned::VersionedTransaction;
use std::{collections::BTreeMap, fs, path::Path, process::exit};
mod life;

const PROGRAM: Address = Address::from_str_const("HqNpftoR7UBzCEm4tt6uiXfE8FjkzqgbZAZdPpmkDTKd"); // the address that swap.so is built for; nobody has a key to it
const TOKEN_2022: Address = Address::from_str_const("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb");
const TOKENS: [(&str, &str); 2] = [("TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb", "15a2e615a42e20f31714bbaaee43002ae6f1cda2e8d7118243117ab3c1342e2d"), ("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA", "8190d3f7ceb6cb7a7a8d8924bff89f9f611e15ce1f806f2b6237f3311a98f697")];
const DEPOSIT: u64 = 2_672_640; // lamports that a pool's own account needs
const SYSTEM: Address = Address::new_from_array([0; 32]);

struct Trade { number: u64, signature: String, coin: Address, call: String, buy: bool, sol: u64, tokens: u64, paid: u64, fees: [u64; 3], sol_is_base: bool, their_out: u64, their_units: u64, their_own: u64 }

// ---- the formula: what has to come out, and what the pool has to hold afterwards
struct Result_ { out: u64, sol: u64, tokens: u64, project: u64, creator: u64 }
fn formula(buy: bool, sol: u64, tokens: u64, paid: u64, fees: [u64; 3]) -> Result_ {
    let (sol, tokens, paid, fees) = (sol as u128, tokens as u128, paid as u128, fees.map(|f| f as u128));
    let fee = |amount: u128| fees.map(|f| (amount * f).div_ceil(10_000)); // liquidity, project, creator, in 1/10,000, rounded up
    if buy {
        let mut net = paid * 10_000 / (10_000 + fees.iter().sum::<u128>());
        let f = fee(net);
        net = net.min(paid - f.iter().sum::<u128>());
        let out = tokens * net / (sol + net);
        Result_ { out: out as u64, sol: (sol + net + f[0]) as u64, tokens: (tokens - out) as u64, project: f[1] as u64, creator: f[2] as u64 }
    } else {
        let all = sol * paid / (tokens + paid);
        let f = fee(all);
        Result_ { out: (all - f[0] - f[1] - f[2]) as u64, sol: (sol - all + f[0]) as u64, tokens: (tokens + paid) as u64, project: f[1] as u64, creator: f[2] as u64 }
    }
}

// ---- one trade, on a fresh pool with these reserves and PumpSwap's rates of this trade. (A pool that is really opened with the program has its own rates, see life.rs)
fn number(data: &[u8], at: usize) -> u64 { u64::from_le_bytes(data[at..at + 8].try_into().unwrap()) }
fn put(svm: &mut LiteSVM, key: Address, lamports: u64, owner: Address, data: Vec<u8>) {
    svm.set_account_no_checks(key, AccountSharedData::from(Account { lamports, data, owner, executable: false, rent_epoch: u64::MAX }));
}
fn token_account(mint: Address, owner: Address, amount: u64) -> Vec<u8> {
    let mut d = vec![0; 170]; // 165 bytes, and the extension that every associated token account has: its owner can't be changed
    d[..32].copy_from_slice(mint.as_ref()); d[32..64].copy_from_slice(owner.as_ref()); d[64..72].copy_from_slice(&amount.to_le_bytes());
    d[108] = 1; d[165] = 2; d[166] = 7;
    d
}
// the units from the log, like on every explorer. "[1]": our program with its calls, "[2]": the calls alone
fn consumed(logs: &[String], depth: &str) -> u64 {
    let (mut open, mut sum) = (Vec::new(), 0);
    for l in logs {
        let mut words = l.split(' ').skip(1);
        match (words.next(), words.next()) {
            (Some(id), Some("invoke")) => open.push((id.to_string(), l.ends_with(depth))),
            (Some(_), Some("consumed")) => if open.last().unwrap().1 && open[0].0 == PROGRAM.to_string() { sum += words.next().unwrap().parse::<u64>().unwrap() },
            (Some(_), Some("success")) => { open.pop(); }
            _ => {}
        }
    }
    sum
}
struct Run { own: u64, all: u64, out: u64, wrong: Vec<String> }
fn run(svm: &mut LiteSVM, t: &Trade, mint: &[u8], least: u64) -> std::result::Result<Run, String> {
    let [trader, pool, vault, purse, creator] = [7u8, 21, 22, 23, 24].map(|b| Address::new_from_array([b; 32]));
    let (authority, bump) = Address::find_program_address(&[b"authority"], &PROGRAM);
    let decimals = mint[44];
    let (deposit, rent) = (DEPOSIT, svm.minimum_balance_for_rent_exemption(170));
    let (project0, creator0, purse0, wallet0) = (1_000_003, 2_000_003, if t.buy { 777 } else { t.paid + 777 }, 1u64 << 60);

    let mut d = vec![0; 256];
    d[..8].copy_from_slice(b"rattswap");
    for (at, v) in [(8, t.sol), (16, t.tokens), (24, project0), (32, creator0), (40, 1_000_000_000), (48, deposit), (56, 1), (160, t.fees[0]), (168, t.fees[1]), (176, t.fees[2]), (184, decimals as u64)] { d[at..at + 8].copy_from_slice(&v.to_le_bytes()) }
    d[64..96].copy_from_slice(vault.as_ref()); d[96..128].copy_from_slice(t.coin.as_ref()); d[128..160].copy_from_slice(creator.as_ref());
    d[192..201].copy_from_slice(b"authority"); d[201] = bump; d[208..240].copy_from_slice(&[25; 32]); // what `open` writes too: the seed of the authority, and the mint of the shares
    put(svm, pool, deposit + t.sol + project0 + creator0, PROGRAM, d);
    put(svm, t.coin, svm.minimum_balance_for_rent_exemption(mint.len()), TOKEN_2022, mint.to_vec());
    let mut there = token_account(t.coin, authority, t.tokens); there[129] = 1; there[133..165].copy_from_slice(authority.as_ref()); // `open` makes the authority the one that may close the vault
    put(svm, vault, rent, TOKEN_2022, there);
    put(svm, purse, rent, TOKEN_2022, token_account(t.coin, trader, purse0));
    put(svm, trader, wallet0, SYSTEM, vec![]);

    // the payment comes in front, then the trade
    let (w, r) = (|k| AccountMeta::new(k, false), |k| AccountMeta::new_readonly(k, false));
    let (pay, accounts) = if t.buy {
        let data = [&[2, 0, 0, 0][..], &t.paid.to_le_bytes()].concat(); // System: transfer
        (Instruction { program_id: SYSTEM, accounts: vec![AccountMeta::new(trader, true), w(pool)], data }, vec![w(pool), w(vault), w(purse), r(authority), r(TOKEN_2022), r(t.coin)])
    } else {
        let data = [&[12][..], &t.paid.to_le_bytes(), &[decimals]].concat(); // Token-2022: TransferChecked
        (Instruction { program_id: TOKEN_2022, accounts: vec![w(purse), r(t.coin), w(vault), AccountMeta::new_readonly(trader, true)], data }, vec![w(pool), r(vault), w(trader)])
    };
    let trade = Instruction { program_id: PROGRAM, accounts, data: [&[if t.buy { 1 } else { 2 }][..], &least.to_le_bytes()].concat() };
    let message = Message::new_with_blockhash(&[pay, trade], Some(&trader), &solana_hash::Hash::default());
    let sent = svm.send_transaction(VersionedTransaction { signatures: vec![Default::default()], message: VersionedMessage::Legacy(message) });
    let meta = sent.map_err(|f| format!("{:?}", f.err))?;

    let units = consumed(&meta.logs, "[1]");
    let (p, v, b, wallet) = (svm.get_account(&pool).unwrap(), svm.get_account(&vault).unwrap(), svm.get_account(&purse).unwrap(), svm.get_account(&trader).unwrap());
    let want = formula(t.buy, t.sol, t.tokens, t.paid, t.fees);
    let got_sol = (wallet.lamports + meta.fee) as i128 - wallet0 as i128;
    let got_tokens = number(&b.data, 64) as i128 - purse0 as i128;
    let (out, other) = if t.buy { (got_tokens, got_sol) } else { (got_sol, got_tokens) };
    let mut wrong = vec![];
    for (what, is, must) in [
        ("paid out", out, want.out as i128), ("taken from the trader", -other, t.paid as i128),
        ("SOL in the books", number(&p.data, 8) as i128, want.sol as i128), ("tokens in the books", number(&p.data, 16) as i128, want.tokens as i128),
        ("project's fee", number(&p.data, 24) as i128, (project0 + want.project) as i128), ("creator's fee", number(&p.data, 32) as i128, (creator0 + want.creator) as i128),
        ("lamports of the pool", p.lamports as i128, (deposit + want.sol + project0 + want.project + creator0 + want.creator) as i128), ("tokens in the vault", number(&v.data, 64) as i128, want.tokens as i128),
    ] { if is != must { wrong.push(format!("{what}: {is}, not {must}")) } }
    Ok(Run { own: units - consumed(&meta.logs, "[2]"), all: meta.compute_units_consumed, out: out as u64, wrong })
}

fn thousands(n: u64) -> String { let s = n.to_string(); s.bytes().enumerate().fold(String::new(), |mut o, (i, c)| { if i > 0 && (s.len() - i) % 3 == 0 { o.push(',') } o.push(c as char); o }) }
fn times(theirs: u64, ours: u64) -> String { let t = theirs * 10 / ours; format!("{}.{}x", t / 10, t % 10) } // cut off, never rounded up

fn main() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |f: &str| fs::read(here.join(f)).unwrap_or_else(|e| { eprintln!("{f}: {e}"); exit(1) });
    let sha256 = |b: &[u8]| Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect::<String>();
    let what = std::env::args().nth(1).unwrap_or("trades".into()); let swap = read(&std::env::args().nth(2).unwrap_or("../swap.so".into()));
    let mut svm = LiteSVM::new().with_mainnet_features().with_sigverify(false).with_blockhash_check(false).with_transaction_history(0);
    for (id, hash) in TOKENS {
        let token = read(&format!("programs/{id}.so")); if sha256(&token) != hash { eprintln!("replay/programs/{id}.so isn't the file that we measured with"); exit(1) }
        svm.add_program(id.parse::<Address>().unwrap(), &token).unwrap();
    }
    svm.add_program(PROGRAM, &swap).unwrap();
    println!("swap.so: {} bytes, SHA-256 {}\n", swap.len(), sha256(&swap));

    let file: Value = serde_json::from_slice(&read("../trades.json")).unwrap();
    let n = |v: &Value| v.as_u64().unwrap(); let s = |v: &Value| v.as_str().unwrap().to_string();
    let trades: Vec<Trade> = file["trades"].as_array().unwrap().iter().map(|t| Trade {
        number: n(&t["trade"]), signature: s(&t["signature"]), coin: s(&t["coin"]).parse().unwrap(), call: s(&t["call"]), buy: t["side"] == "buy", sol: n(&t["sol"]), tokens: n(&t["tokens"]), paid: n(&t["paid"]),
        fees: [n(&t["fees"][0]), n(&t["fees"][1]), n(&t["fees"][2])], sol_is_base: t["solIsBase"] == true, their_out: n(&t["pumpswap"]["paidOut"]), their_units: n(&t["pumpswap"]["units"]), their_own: n(&t["pumpswap"]["ownUnits"]),
    }).collect();
    if what == "life" {
        let mut coins: Vec<(Address, Vec<u8>)> = vec![]; for t in &trades { if coins.iter().all(|c| c.0 != t.coin) { coins.push((t.coin, base64(&s(&file["mints"][t.coin.to_string()]["data"])))) } }
        exit(!life::life(&mut svm, &coins) as i32)
    }
    println!("                                             |     own code      |        |  with all calls   |        | paid out: lamports for a sale, the coin's");
    println!(" # trade    coin     PumpSwap's call    side | PumpSwap     ours |  times | PumpSwap     ours |  times | smallest units for a purchase; the formula");
    let (mut bad, mut exact, mut near, mut far) = (0, 0, 0, 0f64); let mut groups: BTreeMap<(bool, bool), Vec<[u64; 4]>> = BTreeMap::new();
    for t in &trades {
        let mint = base64(&s(&file["mints"][t.coin.to_string()]["data"]));
        let want = formula(t.buy, t.sol, t.tokens, t.paid, t.fees).out;
        let name = format!("{:2} {} {} {:18} {:4}", t.number, &t.signature[..8], &t.coin.to_string()[..8], t.call, if t.buy { "buy" } else { "sell" });
        let r = match run(&mut svm, t, &mint, want) { Ok(r) => r, Err(e) => { bad += 1; println!("{name} | REFUSED: {e}"); continue } };
        let mut wrong = r.wrong;
        if run(&mut svm, t, &mint, want + 1).is_ok() { wrong.push("it went through although the trader asked for more than the formula gives".into()) }
        if !wrong.is_empty() { bad += 1 }
        println!("{name} | {:>8} {:>8} | {:>6} | {:>8} {:>8} | {:>6} | {:>17} {}", thousands(t.their_own), thousands(r.own), times(t.their_own, r.own), thousands(t.their_units), thousands(r.all), times(t.their_units, r.all), thousands(r.out), if wrong.is_empty() { "exact".into() } else { format!("WRONG: {}", wrong.join("; ")) });
        groups.entry((!t.call.ends_with("V2"), t.buy)).or_default().push([t.their_own, r.own, t.their_units, r.all]);
        // the comparison with what PumpSwap really paid out needs its fees on the same side: where SOL is the pool's base coin, both sides change places here
        far = far.max((r.out as f64 / t.their_out as f64 - 1.0).abs());
        let (a, b, buy) = if t.sol_is_base { (t.tokens, t.sol, !t.buy) } else { (t.sol, t.tokens, t.buy) };
        let same = Trade { number: t.number, signature: String::new(), coin: t.coin, call: String::new(), buy, sol: a, tokens: b, ..*t };
        match run(&mut svm, &same, &mint, 0) {
            Ok(r) if r.wrong.is_empty() && r.out == t.their_out => exact += 1,
            Ok(r) if r.wrong.is_empty() && formula(buy, a, b, t.paid - 2, t.fees).out <= t.their_out && t.their_out < r.out => near += 1,
            _ => {}
        }
    }
    println!();
    for ((old, buy), v) in &groups {
        let span = |i: usize| { let (a, b) = (v.iter().map(|x| x[i]).min().unwrap(), v.iter().map(|x| x[i]).max().unwrap()); if a == b { thousands(a) } else { format!("{} to {}", thousands(a), thousands(b)) } };
        let least = |i: usize| v.iter().min_by(|x, y| (x[i] * y[i + 1]).cmp(&(y[i] * x[i + 1]))).map(|x| times(x[i], x[i + 1])).unwrap(); let most = |i: usize| v.iter().max_by(|x, y| (x[i] * y[i + 1]).cmp(&(y[i] * x[i + 1]))).map(|x| times(x[i], x[i + 1])).unwrap();
        println!("{} {}, PumpSwap's {} calls\n    own code        {} units, ours {}: {} to {} lighter\n    with all calls  {} units, ours {}: {} to {} lighter", v.len(), if *buy { "purchases" } else { "sales" }, if *old { "older" } else { "new V2" }, span(0), span(1), least(0), most(0), span(2), span(3), least(2), most(2));
    }
    println!("\nWith the same numbers on the same sides, {exact} of {} trades pay out what PumpSwap paid on the chain, to the last unit; {near} pay a tiny bit more, because PumpSwap counts one lamport less there.", trades.len());
    println!("With our fees, which are always in SOL, every trade pays out the same as on the chain to within {:.3}%.", (far * 100_000.0).ceil() / 1000.0);
    println!("{}", if bad == 0 && exact + near == trades.len() { format!("ALL {} RIGHT", trades.len()) } else { format!("{bad} of {} WRONG, {} don't match the chain", trades.len(), trades.len() - exact - near) });
    exit((bad > 0 || exact + near != trades.len()) as i32)
}

fn base64(s: &str) -> Vec<u8> {
    let (mut out, mut hold, mut bits) = (vec![], 0u32, 0);
    for c in s.bytes().filter(|c| *c != b'=') {
        let v = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|x| *x == c).expect("base64") as u32;
        hold = hold << 6 | v; bits += 6;
        if bits >= 8 { bits -= 8; out.push((hold >> bits) as u8); hold &= (1 << bits) - 1 }
    }
    out
}
