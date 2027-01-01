//! One bank for many tests: before each transaction its accounts are put back.

use {
    crate::{Chain, Program, Receipt, World, instruction, script::Call, wallet},
    solana_account::AccountSharedData,
    solana_instruction::{AccountMeta, Instruction},
    solana_pubkey::Pubkey,
};

/// A row of the report: what was run, and what it left behind.
pub struct Row {
    pub name: String,
    pub receipt: Receipt,
}

/// Down to the last field; says where the first difference is if not.
#[track_caller]
pub fn must_be_same(what: &str, x: &Receipt, y: &Receipt) {
    if x != y {
        let (a, b) = (x.text(), y.text());
        let cut = |l: Option<&str>| l.unwrap_or("nothing").chars().take(400).collect::<String>();
        for i in 0.. {
            let (l, m) = (a.lines().nth(i), b.lines().nth(i));
            assert!(l == m && l.is_some(), "{what} differ, line {i}:\n{}\n{}", cut(l), cut(m));
        }
    }
}

pub struct Lab {
    pub world: World,
    pub chain: Chain,
    /// the program that calls, and the one that is called
    pub a: Program,
    pub b: Program,
    accounts: Vec<(Pubkey, AccountSharedData)>,
    tag: u64,
    pub units: u32,
    pub rows: Vec<Row>,
}

impl Lab {
    pub fn new(chain: Chain, a: Program, b: Program) -> Self {
        Lab { world: World::new(chain, vec![]), chain, a, b, accounts: vec![], tag: 0, units: 1_400_000, rows: vec![] }
    }
    /// The accounts of the next transactions. Those of the test before are gone.
    pub fn accounts(&mut self, accounts: Vec<(Pubkey, AccountSharedData)>) {
        for (key, _) in &self.accounts {
            self.world.store(key, &AccountSharedData::default());
        }
        self.accounts = accounts;
    }
    pub fn tag(&mut self) -> u64 {
        self.tag += 1;
        self.tag
    }
    /// One transaction, from the same state each time.
    pub fn run(&mut self, name: &str, instructions: &[Instruction]) -> Receipt {
        self.world.store(&self.world.payer, &wallet(1_000_000_000_000));
        for (key, account) in &self.accounts {
            self.world.store(key, account);
        }
        let receipt = self.world.run_with(instructions, self.units);
        self.rows.push(Row { name: format!("{:?} {:?} {:?} {name}", self.chain, self.a, self.b), receipt: receipt.clone() });
        receipt
    }
    /// The instruction for `a`, whose data is the given steps.
    pub fn a(&mut self, accounts: &[AccountMeta], mut data: Vec<u8>) -> Instruction {
        let tag = self.tag();
        data[..8].copy_from_slice(&tag.to_le_bytes());
        instruction(self.a, accounts.to_vec(), data)
    }
    /// The same transaction three times: `a` calls with each of the older calls, and with the new one. All that they leave behind has to be the same.
    #[track_caller]
    pub fn same(&mut self, name: &str, accounts: &[AccountMeta], steps: impl Fn(Call) -> Vec<u8>) -> Receipt {
        self.same_but(name, accounts, steps, |_| {})
    }
    /// The same, for calls whose data has to say which call is meant: `leave_out` takes away what differs.
    #[track_caller]
    pub fn same_but(&mut self, name: &str, accounts: &[AccountMeta], steps: impl Fn(Call) -> Vec<u8>, leave_out: impl Fn(&mut Receipt)) -> Receipt {
        let [c, rust, v2] = [Call::C, Call::Rust, Call::V2].map(|which| {
            let ix = self.a(accounts, steps(which));
            let mut receipt = self.run(&format!("{name} {which:?}"), &[ix]);
            leave_out(&mut receipt);
            receipt
        });
        must_be_same(&format!("{name}: the new call and the C call"), &v2, &c);
        must_be_same(&format!("{name}: the new call and the Rust call"), &v2, &rust);
        v2
    }
}
