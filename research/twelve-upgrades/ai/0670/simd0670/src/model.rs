//! Transactions made by chance, for a comparison with the older calls.
//!
//! The text says that the logic of a CPI stays the same, apart from the way in which the accounts are named. So the old call is a complete description of
//! the new one: whenever a program names each account by its index in the new call and hands over the matching `SolAccountMeta` and `SolAccountInfo` in the
//! old one, everything that the transaction leaves behind has to be the same, down to the last unit.

use {
    crate::{Loader, Program, address, lab::Lab, script::*, wallet},
    solana_account::AccountSharedData,
    solana_instruction::AccountMeta,
    solana_pubkey::Pubkey,
    solana_sdk_ids::{bpf_loader, bpf_loader_deprecated, bpf_loader_upgradeable, ed25519_program, native_loader, system_program, sysvar},
};

/// splitmix64
pub struct Chance(u64);
impl Chance {
    pub fn new(seed: u64) -> Self {
        Chance(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x0670)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn percent(&mut self, p: u64) -> bool {
        self.below(100) < p
    }
    pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.below(from.len() as u64) as usize]
    }
}

/// What a program knows about an account of its instruction. This follows all changes, for the case that every step succeeds (if one fails, the
/// transaction ends there).
#[derive(Clone, Copy, Debug)]
struct View {
    key: Pubkey,
    owner: Pubkey,
    len: u64,
    /// the length at the start of the current program
    before: u64,
    writable: bool,
    signer: bool,
}

const SEED: &[u8] = b"pda";
/// an address that only `program` can sign for
fn pda(program: &Program) -> (Pubkey, u8) {
    Pubkey::find_program_address(&[SEED], &program.id())
}

/// The accounts that exist for these two programs.
pub fn accounts(a: &Program, b: &Program) -> Vec<(Pubkey, AccountSharedData)> {
    let mut all = vec![];
    for name in ["s1", "s2", "u1"] {
        all.push((address(name), wallet(5_000_000_000)));
    }
    for (program, name) in [(a, "a"), (b, "b")] {
        for (i, len) in [0usize, 9, 1000, 10_300].into_iter().enumerate() {
            let data = (0..len).map(|x| (x as u8).wrapping_mul(7).wrapping_add(i as u8)).collect();
            all.push((address(&format!("{name}{i}")), crate::account(1_000_000_000, data, program.id())));
        }
    }
    all.push((pda(a).0, wallet(3_000_000_000)));
    all
}

fn pool(a: &Program, b: &Program, all: &[(Pubkey, AccountSharedData)]) -> Vec<View> {
    use solana_account::ReadableAccount;
    let mut views: Vec<View> = all
        .iter()
        .map(|(key, x)| View { key: *key, owner: *x.owner(), len: x.data().len() as u64, before: x.data().len() as u64, writable: true, signer: *key == address("s1") || *key == address("s2") })
        .collect();
    for (key, owner) in [
        (a.id(), bpf_loader_upgradeable::id()),
        (b.id(), bpf_loader_upgradeable::id()),
        (system_program::id(), native_loader::id()),
        (sysvar::clock::id(), sysvar::id()),
    ] {
        views.push(View { key, owner, len: 40, before: 40, writable: false, signer: false });
    }
    views
}

/// Something happened to an account; the instruction can have it more than once.
fn update(views: &mut [View], key: Pubkey, f: impl Fn(&mut View)) {
    views.iter_mut().filter(|v| v.key == key).for_each(f);
}

struct Maker<'a> {
    chance: &'a mut Chance,
    a: Program,
    b: Program,
}

impl Maker<'_> {
    /// What a program does with its accounts: mostly allowed, sometimes not.
    fn changes(&mut self, s: &mut Script, me: Program, views: &mut [View]) {
        // No step writes behind the room of an account: there lie the other accounts of the input, and the older calls read keys from there, so that they
        // notice something which the new one does not look at (there is a test of its own for that).
        let room = if me.loader == Loader::V1 { 0 } else { 10_240 };
        let grows = me.loader != Loader::V1 || self.chance.percent(10);
        let me = me.id();
        if views.is_empty() {
            return;
        }
        for _ in 0..self.chance.below(4) {
            let i = self.chance.below(views.len() as u64);
            let v = views[i as usize];
            let most = v.before.saturating_add(room);
            let mine = v.writable && v.owner == me;
            if !mine && !self.chance.percent(4) {
                continue;
            }
            match self.chance.below(5) {
                0 => {
                    let n = 1 + self.chance.below(20);
                    if v.len >= n && v.len <= most {
                        let at = self.chance.below(v.len - n + 1);
                        let byte = self.chance.next() as u8;
                        s.fill(data(i).plus(at), n, byte);
                    }
                }
                1 | 2 => {
                    let more = |x| v.len.saturating_add(x);
                    let new = self.chance.pick(&[0, v.len / 2, more(1), more(77), more(5000), v.len.saturating_sub(1)]);
                    let new = if new > v.len && !grows { 0 } else { new };
                    let new = if self.chance.percent(5) { self.chance.pick(&[most, most.saturating_add(1), u64::MAX, 1 << 40]) } else { new };
                    s.word(len(i), new);
                    if new > v.len && new <= most && self.chance.percent(60) {
                        s.fill(data(i).plus(new - 1), 1, 0xEE);
                    }
                    update(views, v.key, |v| v.len = new);
                }
                3 => {
                    let to = self.chance.below(views.len() as u64);
                    let x = 1 + self.chance.below(1000) as i64;
                    s.add(lamports(i), -x);
                    if !self.chance.percent(3) {
                        s.add(lamports(to), if views[to as usize].writable { x } else { 0 });
                    }
                }
                _ => {
                    if self.chance.percent(30) {
                        s.fill(data(i), v.len.min(most), 0);
                        let to = self.chance.pick(&[self.a.id(), self.b.id(), system_program::id()]);
                        s.bytes(owner(i), to.as_ref());
                        update(views, v.key, |v| v.owner = to);
                    }
                }
            }
        }
    }
    fn look(&mut self, s: &mut Script, views: &[View]) {
        for (i, v) in views.iter().enumerate() {
            let i = i as u64;
            if self.chance.percent(25) {
                let at = self.chance.pick(&[(len(i), 8), (lamports(i), 8), (owner(i), 32), (marker(i), 4)]);
                s.log(at.0, at.1);
                if v.len > 0 && v.len < 20_000 {
                    s.log(data(i).plus(v.len.saturating_sub(8)), v.len.min(8));
                }
            }
        }
        if self.chance.percent(30) {
            let n = self.chance.below(40);
            s.call(Call::SetReturnData, [STATIC, number(n), number(0), number(0), number(0)]);
        }
    }
    fn metas(&mut self, views: &[View], most: u64) -> Vec<Meta> {
        let n = if views.is_empty() { 0 } else { self.chance.below(most + 1) };
        let escalate = self.chance.percent(4);
        let mut metas: Vec<Meta> = (0..n)
            .map(|_| {
                let i = self.chance.below(views.len() as u64);
                let v = views[i as usize];
                let bad = escalate && self.chance.percent(30);
                meta(i as u16, (v.writable && self.chance.percent(75)) || bad, (v.signer && self.chance.percent(60)) || bad)
            })
            .collect();
        // the programs that the called program could want to call
        if self.chance.percent(70) {
            for key in [self.b.id(), self.a.id(), system_program::id()] {
                if let Some(i) = views.iter().rposition(|v| v.key == key) {
                    metas.push(meta(i as u16, false, false));
                }
            }
        }
        metas
    }
    /// What the called program will know.
    fn passed(&self, views: &[View], metas: &[Meta]) -> Vec<View> {
        metas
            .iter()
            .map(|m| {
                let v = views[m.index as usize];
                let same = || metas.iter().filter(|x| views[x.index as usize].key == v.key);
                View { writable: same().any(|x| x.writable == 1), signer: same().any(|x| x.signer == 1), before: v.len, ..v }
            })
            .collect()
    }
    fn cpi(&mut self, me: Program, views: &mut [View], depth: u32) -> Cpi {
        let find = |views: &[View], key: Pubkey| views.iter().position(|v| v.key == key).map(|i| i as u16);
        let seeds: &[&[&[u8]]] = &[&[SEED, &[pda(&me).1]]];
        match self.chance.below(20) {
            0..=3 => {
                // the system program: a transfer, or an account for the address that `a` can sign for
                let from = [find(views, address("s1")), find(views, address("s2")), find(views, pda(&me).0)].into_iter().flatten().collect::<Vec<_>>();
                let writable: Vec<u16> = (0..views.len() as u16).filter(|i| views[*i as usize].writable).collect();
                if let (false, false) = (from.is_empty(), writable.is_empty()) {
                    let from = self.chance.pick(&from);
                    let to = self.chance.pick(&writable);
                    if self.chance.percent(50) {
                        let mut data = vec![2, 0, 0, 0];
                        data.extend(self.chance.below(2_000_000_000).to_le_bytes());
                        return Cpi::new(system_program::id().to_bytes(), vec![meta(from, true, true), meta(to, true, false)], data).signed(seeds);
                    }
                    let mut data = vec![0, 0, 0, 0];
                    data.extend(1_500_000_000u64.to_le_bytes());
                    let space = self.chance.pick(&[0u64, 100, 10_240, 10_241, 100_000]);
                    data.extend(space.to_le_bytes());
                    data.extend(me.id().to_bytes());
                    let new = find(views, pda(&me).0).unwrap_or(to);
                    update(views, views[new as usize].key, |v| (v.len, v.owner) = (space, me.id()));
                    return Cpi::new(system_program::id().to_bytes(), vec![meta(from, true, true), meta(new, true, true)], data).signed(seeds);
                }
                Cpi::new(system_program::id().to_bytes(), vec![], vec![])
            }
            4 if self.chance.percent(40) => {
                // programs that nobody may call, or that are not there
                let to = self.chance.pick(&[
                    native_loader::id(),
                    bpf_loader::id(),
                    bpf_loader_deprecated::id(),
                    bpf_loader_upgradeable::id(),
                    ed25519_program::id(),
                    address("nobody"),
                    address("s1"),
                ]);
                let metas = self.metas(views, 3);
                Cpi::new(to.to_bytes(), metas, vec![self.chance.below(8) as u8, 0, 0, 0])
            }
            what => {
                let to = if what < 7 { self.a } else { self.b };
                let metas = self.metas(views, 9);
                let mut theirs = self.passed(views, &metas);
                let data = self.steps(to, &mut theirs, None, depth + 1);
                for t in theirs {
                    update(views, t.key, |v| (v.len, v.owner) = (t.len, t.owner));
                }
                let cpi = Cpi::new(to.id().to_bytes(), metas, data);
                if self.chance.percent(20) { cpi.signed(seeds) } else { cpi }
            }
        }
    }
    /// `which`: the call of the outermost program; those of the others are left to chance.
    fn steps(&mut self, me: Program, views: &mut [View], which: Option<Call>, depth: u32) -> Vec<u8> {
        let mut s = Script::new();
        let rounds = match depth {
            0 => 1 + self.chance.below(3),
            1 => self.chance.below(5) / 3,
            2 => self.chance.below(10) / 9,
            _ => 0,
        };
        for _ in 0..rounds {
            self.changes(&mut s, me, views);
            let cpi = self.cpi(me, views, depth);
            // always drawn, so that the rest of the transaction does not depend on `which`
            let other = self.chance.pick(&[Call::C, Call::Rust, Call::V2, Call::V2]);
            s.cpi(which.unwrap_or(other), &cpi).check(RESULT, 0, 77);
            self.look(&mut s, views);
        }
        self.changes(&mut s, me, views);
        if depth > 0 {
            self.look(&mut s, views);
        }
        let end = if self.chance.percent(3) { self.chance.next() >> 32 } else { 0 };
        s.end(end)
    }
}

/// The accounts and the instruction data of transaction number `seed`. With another `which` it does the same with another call.
pub fn transaction(a: Program, b: Program, seed: u64, which: Call) -> (Vec<AccountMeta>, Vec<u8>) {
    let chance = &mut Chance::new(seed);
    let all = pool(&a, &b, &accounts(&a, &b));
    let n = 2 + chance.below(12);
    let mut views: Vec<View> = (0..n)
        .map(|_| {
            let mut v = chance.pick(&all);
            v.writable = v.writable && chance.percent(85);
            v.signer = v.signer && chance.percent(80);
            v
        })
        .collect();
    let metas: Vec<AccountMeta> = views.iter().map(|v| AccountMeta { pubkey: v.key, is_signer: v.signer, is_writable: v.writable }).collect();
    // the transaction gives an account the same rights wherever it is named
    for i in 0..views.len() {
        let key = views[i].key;
        views[i].writable = metas.iter().any(|m| m.pubkey == key && m.is_writable);
        views[i].signer = metas.iter().any(|m| m.pubkey == key && m.is_signer);
    }
    let mut metas = metas;
    for (key, owner) in [
        (b.id(), bpf_loader_upgradeable::id()),
        (a.id(), bpf_loader_upgradeable::id()),
        (system_program::id(), native_loader::id()),
        (bpf_loader_upgradeable::id(), native_loader::id()),
    ] {
        metas.push(AccountMeta::new_readonly(key, false));
        views.push(View { key, owner, len: 20, before: 20, writable: false, signer: false });
    }
    let data = Maker { chance, a, b }.steps(a, &mut views, Some(which), 0);
    (metas, data)
}

/// Runs the transactions of these seeds, each with an older call and with the new one, and compares.
pub fn compare(lab: &mut Lab, seeds: std::ops::Range<u64>) {
    lab.accounts(accounts(&lab.a, &lab.b));
    for seed in seeds {
        let old = if seed % 3 == 0 { Call::Rust } else { Call::C };
        let [old, new] = [old, Call::V2].map(|which| {
            let (metas, data) = transaction(lab.a, lab.b, seed, which);
            let ix = lab.a(&metas, data);
            lab.run(&format!("seed {seed} {which:?}"), &[ix])
        });
        crate::lab::must_be_same(&format!("seed {seed}: the new call and the older one"), &new, &old);
    }
}
