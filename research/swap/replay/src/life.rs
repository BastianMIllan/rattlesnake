// The life of one pool, from its opening until everybody has left, with the whole program: every account is made by Solana's own programs in the transactions here. Only the people's SOL and coins are there before.
// After each step all accounts are compared with a second set of books, which is kept here with the formulas and knows nothing of the program.
use super::*;

const TOKEN: Address = Address::from_str_const("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const PROJECT: Address = Address::from_str_const("57RH4NSsX7XBsZqXk21GuvKdyg27bTD8gjdG3avuqeJF"); // gets the project's fee: a test address in program/config.json
const FEES: [u64; 3] = [20, 5, 5]; // liquidity, project, creator, in 1/10,000: every pool that is opened gets these
const LOCKED: u64 = 1000; // so many shares are never given to anybody
const SOL: u64 = 1_000_000_000;
const NAMES: [&str; 5] = ["Ann", "Ben", "Cem", "Dana", "Eve"];

#[derive(Clone, Copy, Default)]
struct Person { sol: u64, coins: u64, shares: u64 }
#[derive(Clone)]
struct Books { x: u64, y: u64, s: u64, project: u64, creator: u64, paid_project: u64, people: [Person; 5] }
struct World<'a> { svm: &'a mut LiteSVM, tag: u8, new: bool, coin: Address, decimals: u8, books: Books, steps: usize, wrong: usize, worth0: f64, deposits: u64, net: [(i128, i128); 5] }

fn w(k: Address) -> AccountMeta { AccountMeta::new(k, false) }
fn r(k: Address) -> AccountMeta { AccountMeta::new_readonly(k, false) }
fn s(k: Address) -> AccountMeta { AccountMeta::new(k, true) }
fn bytes(parts: &[&[u8]]) -> Vec<u8> { parts.concat() }
fn part(a: u64, b: u64, c: u64) -> u64 { (a as u128 * b as u128 / c as u128) as u64 } // a * b / c, rounded down
fn part_up(a: u64, b: u64, c: u64) -> u64 { (a as u128 * b as u128).div_ceil(c as u128) as u64 }
fn root(n: u128) -> u64 { let mut q = 0u128; for bit in (0..64).rev() { let t = q | 1 << bit; if t * t <= n { q = t } } q as u64 }
fn wide(a: u128, b: u128) -> (u128, u128) { // the whole product, in two halves
    let (m, a1, a0, b1, b0) = ((1u128 << 64) - 1, a >> 64, a & ((1 << 64) - 1), b >> 64, b & ((1 << 64) - 1));
    let t = a0 * b0; let u = a1 * b0 + (t >> 64); let v = a0 * b1 + (u & m);
    (a1 * b1 + (u >> 64) + (v >> 64), v << 64 | t & m)
}

impl World<'_> {
    fn name(&self, kind: u8, who: usize) -> Address { let mut k = [self.tag; 32]; k[0] = kind; k[1] = who as u8 + 1; Address::new_from_array(k) }
    fn wallet(&self, who: usize) -> Address { self.name(1, who) }
    fn purse(&self, who: usize) -> Address { self.name(2, who) }   // the account for the coins
    fn held(&self, who: usize) -> Address { self.name(3, who) }    // the account for the shares
    fn pool(&self) -> Address { self.name(4, 0) }
    fn vault(&self) -> Address { self.name(5, 0) }
    fn mint(&self) -> Address { self.name(6, 0) }                  // the mint of the shares
    fn authority(&self) -> Address { Address::find_program_address(&[b"authority"], &PROGRAM).0 }
    fn token(&self) -> Address { if self.new { TOKEN_2022 } else { TOKEN } }

    // ---- the instructions
    fn pay(&self, who: usize, sol: u64) -> Instruction { Instruction { program_id: SYSTEM, accounts: vec![s(self.wallet(who)), w(self.pool())], data: bytes(&[&[2, 0, 0, 0], &sol.to_le_bytes()]) } }
    fn give(&self, who: usize, coins: u64) -> Instruction {
        let owner = AccountMeta::new_readonly(self.wallet(who), true);
        if self.new { Instruction { program_id: TOKEN_2022, accounts: vec![w(self.purse(who)), r(self.coin), w(self.vault()), owner], data: bytes(&[&[12], &coins.to_le_bytes(), &[self.decimals]]) } }
        else { Instruction { program_id: TOKEN, accounts: vec![w(self.purse(who)), w(self.vault()), owner], data: bytes(&[&[3], &coins.to_le_bytes()]) } }
    }
    fn swap(&self, accounts: Vec<AccountMeta>, data: Vec<u8>) -> Instruction { Instruction { program_id: PROGRAM, accounts, data } }
    fn open(&self, who: usize) -> Instruction { self.swap(vec![s(self.pool()), w(self.vault()), r(self.coin), r(self.authority()), r(self.token()), s(self.wallet(who)), w(self.mint()), w(self.held(who)), r(TOKEN)], vec![0, Address::find_program_address(&[b"authority"], &PROGRAM).1]) }
    fn buy(&self, who: usize, least: u64) -> Instruction { let mut a = vec![w(self.pool()), w(self.vault()), w(self.purse(who)), r(self.authority()), r(self.token())]; if self.new { a.push(r(self.coin)) } self.swap(a, bytes(&[&[1], &least.to_le_bytes()])) }
    fn sell(&self, vault: Address, who: usize, least: u64) -> Instruction { self.swap(vec![w(self.pool()), r(vault), w(self.wallet(who))], bytes(&[&[2], &least.to_le_bytes()])) }
    fn add(&self, who: usize, least: u64) -> Instruction { self.swap(vec![w(self.pool()), w(self.vault()), w(self.purse(who)), r(self.authority()), r(self.token()), w(self.mint()), w(self.held(who)), w(self.wallet(who)), r(TOKEN), r(self.coin)], bytes(&[&[3], &least.to_le_bytes()])) }
    fn remove(&self, from: usize, who: usize, shares: u64, sol: u64, coins: u64) -> Instruction { self.swap(vec![w(self.pool()), w(self.vault()), w(self.purse(who)), r(self.authority()), r(self.token()), w(self.mint()), w(self.held(from)), w(self.wallet(who)), r(TOKEN), r(self.coin), AccountMeta::new_readonly(self.wallet(who), true)], bytes(&[&[4], &shares.to_le_bytes(), &sol.to_le_bytes(), &coins.to_le_bytes()])) }
    fn fee(&self, which: u8, to: Address) -> Instruction { self.swap(vec![w(self.pool()), w(to)], vec![which]) }
    fn create(&self, who: usize, key: Address, lamports: u64, size: u64, owner: Address) -> Instruction { Instruction { program_id: SYSTEM, accounts: vec![s(self.wallet(who)), s(key)], data: bytes(&[&[0; 4], &lamports.to_le_bytes(), &size.to_le_bytes(), owner.as_ref()]) } }
    fn account(&self, who: usize, key: Address, token: Address, mint: Address, owner: Address) -> Vec<Instruction> { // a new account for coins or shares; for a Token-2022 coin with the word that its owner never changes
        let size = if token == TOKEN_2022 { 170 } else { 165 }; let mut l = vec![self.create(who, key, self.svm.minimum_balance_for_rent_exemption(size), size as u64, token)];
        if token == TOKEN_2022 { l.push(Instruction { program_id: token, accounts: vec![w(key)], data: vec![22] }) }
        l.push(Instruction { program_id: token, accounts: vec![w(key), r(mint)], data: bytes(&[&[18], owner.as_ref()]) }); l
    }
    // the vault, the mint of the shares, the opener's account for shares, the pool, the first SOL and coins, and `open`: all of it in one transaction, because until `open` anybody could use the vault for a pool of their own
    fn opening(&self, who: usize, sol: u64, coins: u64) -> Vec<Instruction> {
        let rent = |n| self.svm.minimum_balance_for_rent_exemption(n);
        let mut l = self.account(who, self.vault(), self.token(), self.coin, self.authority());
        l.push(self.create(who, self.mint(), rent(82), 82, TOKEN));
        l.push(Instruction { program_id: TOKEN, accounts: vec![w(self.mint())], data: bytes(&[&[20, 9], self.wallet(who).as_ref(), &[0]]) });
        l.extend(self.account(who, self.held(who), TOKEN, self.mint(), self.wallet(who)));
        l.extend([self.create(who, self.pool(), DEPOSIT + sol, 256, PROGRAM), self.give(who, coins), self.open(who)]); l
    }

    // ---- sending
    fn transaction(&self, who: usize, l: &[Instruction]) -> (VersionedTransaction, usize) {
        let m = Message::new_with_blockhash(l, Some(&self.wallet(who)), &solana_hash::Hash::default()); let n = m.header.num_required_signatures as usize;
        let size = 1 + 64 * n + 3 + 1 + 32 * m.account_keys.len() + 32 + 1 + m.instructions.iter().map(|i| 3 + i.accounts.len() + i.data.len()).sum::<usize>();
        (VersionedTransaction { signatures: vec![Default::default(); n], message: VersionedMessage::Legacy(m) }, size)
    }
    fn refused(&self, who: usize, l: &[Instruction]) -> Option<String> { self.svm.simulate_transaction(self.transaction(who, l).0).err().map(|f| format!("{:?}", f.err)) }
    // sends it, and compares everything on the chain with the books. Gives the units (own code, everything) and the size of the transaction
    fn send(&mut self, who: usize, l: Vec<Instruction>, books: &Books) -> (u64, u64, usize, Vec<String>) {
        let (t, size) = self.transaction(who, &l);
        let meta = match self.svm.send_transaction(t) { Ok(m) => m, Err(f) => return (0, 0, size, vec![format!("REFUSED: {:?}", f.err)]) };
        self.books = books.clone();
        self.books.people[who].sol -= self.deposits + meta.fee; self.deposits = 0; let b = &self.books;
        let data = |k: Address| self.svm.get_account(&k).map(|a| a.data).unwrap_or_default(); let amount = |k: Address, at: usize| { let d = data(k); if d.len() < at + 8 { 0 } else { number(&d, at) } }; let lamports = |k: Address| self.svm.get_account(&k).map(|a| a.lamports).unwrap_or(0);
        let mut list = vec![("SOL in the books".to_string(), amount(self.pool(), 8), b.x), ("coins in the books".into(), amount(self.pool(), 16), b.y), ("shares in the books".into(), amount(self.pool(), 40), b.s), ("project's fee".into(), amount(self.pool(), 24), b.project), ("creator's fee".into(), amount(self.pool(), 32), b.creator),
            ("lamports of the pool".into(), lamports(self.pool()), DEPOSIT + b.x + b.project + b.creator), ("coins in the vault".into(), amount(self.vault(), 64), b.y), ("shares given out".into(), amount(self.mint(), 36), b.s - LOCKED)];
        for (i, p) in b.people.iter().enumerate() { for (what, is, must) in [("SOL", lamports(self.wallet(i)), p.sol), ("coins", amount(self.purse(i), 64), p.coins), ("shares", amount(self.held(i), 64), p.shares)] { list.push((format!("{} of {}", what, NAMES[i]), is, must)) } }
        let wrong = list.into_iter().filter(|(_, is, must)| is != must).map(|(what, is, must)| format!("{what}: {is}, not {must}")).collect();
        (consumed(&meta.logs, "[1]") - consumed(&meta.logs, "[2]"), meta.compute_units_consumed, size, wrong)
    }
    // one step: `more` is the same with one unit more asked for than the formula gives, and that has to be refused
    fn step(&mut self, what: &str, who: usize, l: Vec<Instruction>, more: Option<Vec<Instruction>>, new: Books, print: bool) {
        let mut wrong = vec![]; if let Some(m) = more { if self.refused(who, &m).is_none() { wrong.push("it went through although more was asked for than the formula gives".to_string()) } }
        let old = self.books.clone(); let before: Vec<Person> = (0..5).map(|i| self.chain(i)).collect(); let project = self.svm.get_account(&PROJECT).map(|a| a.lamports).unwrap_or(0);
        let (own, all, _, w) = self.send(who, l, &new); wrong.extend(w);
        // no share is ever worth less: X * Y / S^2 doesn't fall
        let sq = |s: u64| s as u128 * s as u128; let xy = |b: &Books| b.x as u128 * b.y as u128;
        if self.steps > 0 && wide(xy(&new), sq(old.s)) < wide(xy(&old), sq(new.s)) { wrong.push("a share is worth less than before".into()) }
        let worth = (xy(&new) as f64).sqrt() / new.s as f64; if self.steps == 0 { self.worth0 = worth }
        for i in 0..5 { let (n, o) = (new.people[i], old.people[i]); self.net[i].0 += n.sol as i128 - o.sol as i128; self.net[i].1 += n.coins as i128 - o.coins as i128 }
        self.steps += 1; if !wrong.is_empty() { self.wrong += 1 }
        if !print && wrong.is_empty() { return }
        // what came out: from the chain, and from the formula. (The sender's fee for the network and an opener's deposits for the new accounts are left out)
        let line = |sol: i128, coins: i128, shares: i128| { let t: Vec<String> = [(sol, 9, "SOL"), (coins, self.decimals, "coins"), (shares, 9, "shares")].iter().filter(|x| x.0 > 0).map(|x| format!("{} {}", exact(x.0 as u64, x.1), x.2)).collect(); t.join(" + ") };
        let a = self.chain(who); let extra = new.people[who].sol - self.books.people[who].sol; // fee and deposits
        let got = if new.paid_project > old.paid_project { line(self.svm.get_account(&PROJECT).unwrap().lamports as i128 - project as i128, 0, 0) } else { let who = if new.creator < old.creator { 0 } else { who }; let a = if who == 0 && new.creator < old.creator { self.chain(0) } else { a };
            let e = if new.creator < old.creator { 0 } else { extra }; line(a.sol as i128 + e as i128 - before[who].sol as i128, a.coins as i128 - before[who].coins as i128, a.shares as i128 - before[who].shares as i128) };
        let says = if new.paid_project > old.paid_project { line((new.paid_project - old.paid_project) as i128, 0, 0) } else { let who = if new.creator < old.creator { 0 } else { who }; let (n, o) = (new.people[who], old.people[who]); line(n.sol as i128 - o.sol as i128, n.coins as i128 - o.coins as i128, n.shares as i128 - o.shares as i128) };
        println!("{:2} {:51} | {:>6} {:>7} | {:47} | {:47} | {:.6} | {}", self.steps, what, thousands(own), thousands(all), got, says, (worth / self.worth0 * 1e6).floor() / 1e6, if wrong.is_empty() { "exact".into() } else { format!("WRONG: {}", wrong.join("; ")) });
    }
    fn chain(&self, i: usize) -> Person { let n = |k: Address| self.svm.get_account(&k).filter(|a| a.data.len() >= 72).map(|a| number(&a.data, 64)).unwrap_or(0); Person { sol: self.svm.get_account(&self.wallet(i)).map(|a| a.lamports).unwrap_or(0), coins: n(self.purse(i)), shares: n(self.held(i)) } }

    // ---- the steps in the books, and on the chain
    fn opens(&mut self, who: usize, sol: u64, coins: u64, print: bool) -> usize {
        let mut b = self.books.clone(); b.x = sol; b.y = coins; b.s = root(sol as u128 * coins as u128); b.people[who].sol -= sol; b.people[who].coins -= coins; b.people[who].shares = b.s - LOCKED;
        let rent = |n| self.svm.minimum_balance_for_rent_exemption(n); self.deposits = rent(if self.new { 170 } else { 165 }) + rent(82) + rent(165) + DEPOSIT; // the deposits that Solana wants for the four new accounts
        let l = self.opening(who, sol, coins); let size = self.transaction(who, &l).1; if size > 1232 { self.wrong += 1; println!("the opening doesn't fit into a transaction: {size} bytes") }
        self.step(&format!("{} opens it with {} SOL and {} coins", NAMES[who], sol / SOL, short(coins, self.decimals)), who, l, None, b, print); size
    }
    fn buys(&mut self, who: usize, sol: u64) {
        let mut b = self.books.clone(); let f = formula(true, b.x, b.y, sol, FEES); (b.x, b.y) = (f.sol, f.tokens); b.project += f.project; b.creator += f.creator; b.people[who].sol -= sol; b.people[who].coins += f.out;
        let l = |least| vec![self.pay(who, sol), self.buy(who, least)]; let (a, m) = (l(f.out), l(f.out + 1)); self.step(&format!("{} buys for {} SOL", NAMES[who], sol / SOL), who, a, Some(m), b, true)
    }
    fn sells(&mut self, who: usize, coins: u64, words: &str) {
        let mut b = self.books.clone(); let f = formula(false, b.x, b.y, coins, FEES); (b.x, b.y) = (f.sol, f.tokens); b.project += f.project; b.creator += f.creator; b.people[who].coins -= coins; b.people[who].sol += f.out;
        let l = |least| vec![self.give(who, coins), self.sell(self.vault(), who, least)]; let (a, m) = (l(f.out), l(f.out + 1)); self.step(&format!("{} sells {words}", NAMES[who]), who, a, Some(m), b, true)
    }
    fn adds(&mut self, who: usize, sol: u64, coins: u64) { // the smaller side counts, what is too much comes back
        let mut b = self.books.clone(); let n = part(b.s, sol, b.x).min(part(b.s, coins, b.y)); let (x, y) = (part_up(b.x, n, b.s), part_up(b.y, n, b.s));
        b.x += x; b.y += y; b.s += n; let p = &mut b.people[who]; p.sol -= x; p.coins -= y; p.shares += n;
        let l = |least| { let mut l = self.account(who, self.held(who), TOKEN, self.mint(), self.wallet(who)); l.extend([self.pay(who, sol), self.give(who, coins), self.add(who, least)]); l }; let (a, m) = (l(n), l(n + 1));
        self.deposits = self.svm.minimum_balance_for_rent_exemption(165); self.step(&format!("{} adds {} SOL and coins of the same worth", NAMES[who], sol / SOL), who, a, Some(m), b, true)
    }
    fn leaves(&mut self, who: usize, n: u64, words: &str) {
        let mut b = self.books.clone(); let (x, y) = (part(b.x, n, b.s), part(b.y, n, b.s)); b.x -= x; b.y -= y; b.s -= n; let p = &mut b.people[who]; p.sol += x; p.coins += y; p.shares -= n;
        let (a, m) = (vec![self.remove(who, who, n, x, y)], vec![self.remove(who, who, n, x, y + 1)]); let m2 = vec![self.remove(who, who, n, x + 1, y)]; if self.refused(who, &m2).is_none() { self.wrong += 1; println!("WRONG: more SOL than the share") }
        self.step(&format!("{} takes {words} out", NAMES[who]), who, a, Some(m), b, true)
    }
}
fn exact(n: u64, decimals: u8) -> String { let d = 10u64.pow(decimals as u32); format!("{}.{:0w$}", thousands(n / d), n % d, w = decimals as usize) }
fn short(n: u64, decimals: u8) -> String { thousands(n / 10u64.pow(decimals as u32)) }

fn world<'a>(svm: &'a mut LiteSVM, tag: u8, new: bool, coin: Address, mint: &[u8]) -> World<'a> {
    let mut v = World { svm, tag, new, coin, decimals: mint[44], books: Books { x: 0, y: 0, s: 0, project: 0, creator: 0, paid_project: 0, people: [Person::default(); 5] }, steps: 0, wrong: 0, worth0: 1.0, deposits: 0, net: [(0, 0); 5] };
    let token = v.token(); let rent = v.svm.minimum_balance_for_rent_exemption(170); put(v.svm, coin, 10_000_000, token, mint.to_vec());
    for i in 0..5 { // what the people have before: 100 SOL each, and Ann and Ben coins
        let coins = if i < 2 { 400_000_000_000_000 } else { 0 }; let (wallet, purse) = (v.wallet(i), v.purse(i)); let mut d = token_account(coin, wallet, coins); if !new { d.truncate(165) }
        put(v.svm, wallet, 100 * SOL, SYSTEM, vec![]); put(v.svm, purse, rent, token, d); v.books.people[i] = Person { sol: 100 * SOL, coins, shares: 0 };
    }
    put(v.svm, PROJECT, 0, SYSTEM, vec![]); v
}

pub fn life(svm: &mut LiteSVM, coins: &[(Address, Vec<u8>)]) -> bool {
    let mut wrong = 0; let (ann, ben, cem, dana, eve) = (0, 1, 2, 3, 4);
    let mut classic = vec![0u8; 82]; classic[36..44].copy_from_slice(&1_000_000_000_000_000u64.to_le_bytes()); classic[44] = 6; classic[45] = 1; // a plain coin of the classic token program: 6 decimals, a billion pieces, nobody can print or freeze
    for (new, coin, mint) in [(true, coins[0].0, coins[0].1.clone()), (false, Address::new_from_array([99; 32]), classic)] {
        println!("THE LIFE OF A POOL, with {}", if new { format!("a coin of Token-2022, {coin}") } else { "a coin of the classic token program".into() });
        println!("                                                       |   units: own  |                                                 |                                                 | worth of |");
        println!(" # what happens                                        |  code     all | what came out, on the chain                     | what the formula says                           | a share  |");
        let mut v = world(svm, if new { 1 } else { 2 }, new, coin, &mint);
        let size = v.opens(ann, 20 * SOL, 400_000_000_000_000, true);
        v.buys(cem, SOL);
        let need = part_up(v.books.y, 10 * SOL, v.books.x); v.adds(ben, 10 * SOL, need);
        v.buys(dana, 5 * SOL);
        let n = v.books.people[cem].coins; v.sells(cem, n, "all of that again");
        // in the middle of it, what has to be refused
        let n = v.books.people[ben].shares;
        let tries: Vec<(&str, usize, Vec<Instruction>)> = vec![
            ("Eve takes Ben's shares out", eve, vec![v.remove(ben, eve, n, 0, 0)]), ("Ben takes out one share more than he has", ben, vec![v.remove(ben, ben, n + 1, 0, 0)]),
            ("Eve sends the project's fee to herself", eve, vec![v.fee(5, v.wallet(eve))]), ("Eve sends the creator's fee to herself", eve, vec![v.fee(6, v.wallet(eve))]),
            ("Eve sells without giving any coins", eve, vec![v.sell(v.vault(), eve, 0)]), ("Eve sells and names Ben's coins as the vault", eve, vec![v.sell(v.purse(ben), eve, 0)]), ("Eve buys without paying", eve, vec![v.buy(eve, 0)]),
            ("Ann opens the pool a second time", ann, vec![v.open(ann)])];
        let tries: Vec<(&str, Option<String>)> = tries.into_iter().map(|(t, who, l)| (t, v.refused(who, &l))).collect();
        let sold = v.books.people[dana].coins; v.sells(dana, sold / 2, "half of hers");
        let mut b2 = v.books.clone(); b2.paid_project += b2.project; b2.project = 0; let l = vec![v.fee(5, PROJECT)]; v.step("Eve sends the project its fee (anybody can)", eve, l, None, b2, true);
        let mut b2 = v.books.clone(); b2.people[ann].sol += b2.creator; b2.creator = 0; let l = vec![v.fee(6, v.wallet(ann))]; v.step("Eve sends Ann the creator's fee (anybody can)", eve, l, None, b2, true);
        v.leaves(ben, n / 2, "half of his shares"); let left = v.books.people[dana].coins; v.sells(dana, left, "the rest");
        let n = v.books.people[ben].shares; v.leaves(ben, n, "the rest of his shares"); let n = v.books.people[ann].shares; v.leaves(ann, n, "all of her shares");
        println!("Everybody has left. What stays: {} lamports and {} of the coin's smallest units for the {} shares that nobody ever had (that's what is left of rounding, and why a share is worth so much more at the end), and {} lamports each for the project and the creator.", v.books.x, thousands(v.books.y), thousands(v.books.s), thousands(v.books.project));
        let signed = |n: i128, d: u8| format!("{}{}", if n < 0 { "-" } else { "+" }, exact(n.unsigned_abs() as u64, d));
        println!("Who has got what in the end, without deposits and network fees: {}.", (0..4).map(|i| format!("{} {} SOL and {} coins", NAMES[i], signed(v.net[i].0, 9), signed(v.net[i].1, v.decimals))).collect::<Vec<_>>().join(", "));
        let (sol, coins) = v.net.iter().fold((0, 0), |a, n| (a.0 + n.0, a.1 + n.1)); let b = &v.books; // nothing comes from nowhere and nothing gets lost
        if sol + (b.x + b.project + b.creator + b.paid_project) as i128 != 0 || coins + b.y as i128 != 0 { v.wrong += 1; println!("WRONG: the sum isn't 0") }
        println!("The opening, with all accounts that a new pool needs, is one transaction of {size} bytes (Solana allows 1,232).");
        for (t, x) in tries { match x { Some(e) => println!("  refused: {t}  ({e})"), None => { v.wrong += 1; println!("  WRONG, it went through: {t}") } } }
        wrong += v.wrong; println!();
    }
    let mut opened = 0; for (i, (coin, mint)) in coins.iter().enumerate() { let mut v = world(svm, 10 + i as u8, true, *coin, mint); v.opens(ann, 20 * SOL, 1_000_000_000_000, false); if v.wrong == 0 { opened += 1 } }
    println!("A pool can be opened for {opened} of the {} coins in trades.json.", coins.len()); if opened != coins.len() { wrong += 1 }
    println!("{}", if wrong == 0 { "ALL RIGHT: each step gave what the formula says, one unit more was refused, all accounts agree with the books, and no share got worth less" } else { "NOT RIGHT" });
    wrong == 0
}
