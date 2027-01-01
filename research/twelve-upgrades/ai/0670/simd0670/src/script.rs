//! Instruction data for the program of the tests (programs/driver.c): a list of steps.

/// An operand: the address in a slot of the program plus a number. Slot 0 holds 0, so there the number is the address.
#[derive(Clone, Copy, Debug)]
pub struct At(pub u64, pub u64);

impl At {
    pub fn plus(self, n: u64) -> Self {
        At(self.0, self.1.wrapping_add(n))
    }
}

pub const HEAP: u64 = 0x3_0000_0000;
const FIRST_FREE: u64 = 1 + 255 * 6;
/// Behind the slots. The heap has 256 KB in all tests.
const SCRATCH: u64 = HEAP + 0x4000;
/// What the older calls need; each prepared call overwrites the one before.
const TABLES: u64 = HEAP + 0x30000;
/// There the program keeps its copy of the steps.
const STEPS: u64 = HEAP + 0x24000;

/// A number instead of an address.
pub const fn number(x: u64) -> At {
    At(0, x)
}
pub const fn key(account: u64) -> At {
    At(1 + 6 * account, 0)
}
pub const fn owner(account: u64) -> At {
    At(2 + 6 * account, 0)
}
pub const fn lamports(account: u64) -> At {
    At(3 + 6 * account, 0)
}
/// The length of the account data, as it stands in front of the data.
pub const fn len(account: u64) -> At {
    At(4 + 6 * account, 0)
}
pub const fn data(account: u64) -> At {
    At(5 + 6 * account, 0)
}
/// The first four bytes of the account: duplicate or 255, signer, writable, executable (one byte less in front of the key for programs of the first
/// loader, which knows no executable there).
pub const fn marker(account: u64) -> At {
    At(6 + 6 * account, 0)
}
/// Sixteen accounts that were fixed when the program was compiled: `CpiAccount`s for 0..16, in turns writable, signer, both, neither.
pub const STATIC: At = At(FIRST_FREE, 0);
/// Here stands the result of the last call.
pub const RESULT: At = At(0, HEAP + 8 * (FIRST_FREE + 1));

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u64)]
pub enum Call {
    C = 0,
    Rust = 1,
    V2 = 2,
    Log = 3,
    LogData = 4,
    SetReturnData = 5,
    GetReturnData = 6,
    Remaining = 7,
    StackHeight = 8,
}

/// `CpiAccount` of the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Meta {
    pub index: u16,
    pub writable: u8,
    pub signer: u8,
}
pub const fn meta(index: u16, writable: bool, signer: bool) -> Meta {
    Meta { index, writable: writable as u8, signer: signer as u8 }
}
impl Meta {
    pub fn bytes(&self) -> [u8; 4] {
        let i = self.index.to_le_bytes();
        [i[0], i[1], self.writable, self.signer]
    }
}

#[derive(Clone, Debug, Default)]
pub struct Cpi {
    pub program: [u8; 32],
    pub accounts: Vec<Meta>,
    pub data: Vec<u8>,
    pub seeds: Vec<Vec<Vec<u8>>>,
}
impl Cpi {
    pub fn new(program: impl Into<[u8; 32]>, accounts: Vec<Meta>, data: Vec<u8>) -> Self {
        Cpi { program: program.into(), accounts, data, seeds: vec![] }
    }
    pub fn signed(mut self, seeds: &[&[&[u8]]]) -> Self {
        self.seeds = seeds.iter().map(|s| s.iter().map(|x| x.to_vec()).collect()).collect();
        self
    }
}

/// Where the parts of a prepared call lie, so that a test can spoil them.
#[derive(Clone, Copy, Debug)]
pub struct Prepared {
    pub program: u64,
    /// `CpiInstruction`: program_id, accounts, accounts_len, data, data_len
    pub instruction: u64,
    /// the `CpiAccount`s
    pub accounts: u64,
    pub data: u64,
    pub seeds: u64,
    pub c: u64,
    rust: u64,
    tables: u64,
    n: u64,
    pub n_seeds: u64,
}

#[derive(Clone, Debug)]
pub struct Script {
    words: Vec<u64>,
    free: u64,
}
impl Default for Script {
    fn default() -> Self {
        Self::new()
    }
}

impl Script {
    pub fn new() -> Self {
        Script { words: vec![0], free: SCRATCH }
    }
    /// The first number of the instruction data is not looked at: it tells transactions apart that do the same.
    pub fn tag(mut self, x: u64) -> Self {
        self.words[0] = x;
        self
    }
    fn step(&mut self, what: u64, words: &[u64]) {
        self.words.push(what);
        self.words.extend(words);
    }
    pub fn room(&mut self, len: u64) -> u64 {
        let at = self.free;
        self.free += len.next_multiple_of(8);
        assert!(self.free <= STEPS, "the heap is full");
        at
    }

    pub fn bytes(&mut self, to: At, bytes: &[u8]) -> &mut Self {
        self.step(1, &[to.0, to.1, bytes.len() as u64]);
        for part in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            self.words.push(u64::from_le_bytes(word));
        }
        self
    }
    pub fn word(&mut self, to: At, x: u64) -> &mut Self {
        self.bytes(to, &x.to_le_bytes())
    }
    pub fn copy(&mut self, to: At, from: At, len: u64) -> &mut Self {
        self.step(2, &[to.0, to.1, from.0, from.1, len]);
        self
    }
    pub fn add(&mut self, to: At, x: i64) -> &mut Self {
        self.step(3, &[to.0, to.1, x as u64]);
        self
    }
    /// Writes the address that `what` means.
    pub fn pointer(&mut self, to: At, what: At) -> &mut Self {
        self.step(4, &[to.0, to.1, what.0, what.1]);
        self
    }
    pub fn call(&mut self, which: Call, args: [At; 5]) -> &mut Self {
        let mut words = vec![which as u64];
        args.iter().for_each(|a| words.extend([a.0, a.1]));
        self.step(5, &words);
        self
    }
    /// The program ends with the error `or` if another number stands there.
    pub fn check(&mut self, from: At, is: u64, or: u64) -> &mut Self {
        self.step(6, &[from.0, from.1, is, or]);
        self
    }
    pub fn fill(&mut self, to: At, len: u64, byte: u8) -> &mut Self {
        self.step(7, &[to.0, to.1, len, byte as u64]);
        self
    }
    pub fn burn(&mut self, turns: u64) -> &mut Self {
        self.step(8, &[turns]);
        self
    }
    /// The instruction data. `result` is what the program returns.
    pub fn end(&self, result: u64) -> Vec<u8> {
        let mut words = self.words.clone();
        words.extend([0, result]);
        assert!(8 * words.len() as u64 <= TABLES - STEPS, "too many steps");
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
    pub fn ok(&self) -> Vec<u8> {
        self.end(0)
    }

    /// `sol_log_data` with one field.
    pub fn log(&mut self, from: At, len: u64) -> &mut Self {
        let field = self.room(16);
        self.pointer(number(field), from).word(number(field + 8), len);
        self.call(Call::LogData, [number(field), number(1), number(0), number(0), number(0)])
    }
    pub fn log_word(&mut self, from: At) -> &mut Self {
        self.log(from, 8)
    }

    /// Everything that a call into another program needs, in the three layouts. The steps are the same whichever of them is used then.
    pub fn prepare(&mut self, cpi: &Cpi) -> Prepared {
        let n = cpi.accounts.len() as u64;
        let program = self.room(32);
        self.bytes(number(program), &cpi.program);
        let data = self.room(cpi.data.len() as u64);
        self.bytes(number(data), &cpi.data);
        let accounts = self.room(4 * n);
        self.bytes(number(accounts), &cpi.accounts.iter().flat_map(Meta::bytes).collect::<Vec<_>>());
        let tables = TABLES;
        let mut words = vec![tables, n];
        words.extend(cpi.accounts.iter().map(|a| u32::from_le_bytes(a.bytes()) as u64));
        self.step(9, &words);

        let mut lists = vec![];
        for seeds in &cpi.seeds {
            let mut list = vec![];
            for seed in seeds {
                let at = self.room(seed.len() as u64);
                self.bytes(number(at), seed);
                list.extend([at, seed.len() as u64]);
            }
            let at = self.room(8 * list.len() as u64);
            self.words(at, &list);
            lists.extend([at, seeds.len() as u64]);
        }
        let seeds = self.room(8 * lists.len() as u64);
        self.words(seeds, &lists);

        let instruction = self.room(40);
        self.words(instruction, &[program, accounts, n, data, cpi.data.len() as u64]);
        let c = self.room(40);
        self.words(c, &[program, tables, n, data, cpi.data.len() as u64]);
        let rust = self.room(80);
        self.words(rust, &[tables + 0x5000, n, n, data, cpi.data.len() as u64, cpi.data.len() as u64]);
        self.bytes(number(rust + 48), &cpi.program);
        Prepared { program, instruction, accounts, data, seeds, c, rust, tables, n, n_seeds: cpi.seeds.len() as u64 }
    }
    pub fn words(&mut self, to: u64, words: &[u64]) -> &mut Self {
        self.bytes(number(to), &words.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>())
    }
    pub fn invoke(&mut self, which: Call, p: &Prepared) -> &mut Self {
        let (seeds, n_seeds) = (number(p.seeds), number(p.n_seeds));
        let args = match which {
            Call::C => [number(p.c), number(p.tables + 0x1000), number(p.n), seeds, n_seeds],
            Call::Rust => [number(p.rust), number(p.tables + 0x8000), number(p.n), seeds, n_seeds],
            // the last two registers mean nothing
            Call::V2 => [number(p.instruction), seeds, n_seeds, number(u64::MAX), number(0xdead)],
            _ => panic!("not a call into another program"),
        };
        self.call(which, args)
    }
    pub fn cpi(&mut self, which: Call, cpi: &Cpi) -> &mut Self {
        let p = self.prepare(cpi);
        self.invoke(which, &p)
    }
}
