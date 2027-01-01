// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0

//! The ways in which this engine runs a program. The switches are read from the environment, once for a process, so every way but the first ones
//! needs a process of its own: the program `ways` of this crate.

use {
    solana_program_runtime::{
        helpers::{self, Helpers},
        solana_sbpf::{cross, prof, program::BuiltinProgram, setup, sysc},
        store,
    },
    solana_pubkey::Pubkey,
    solana_runtime::bank::Bank,
    solana_sdk_ids::bpf_loader_upgradeable,
    std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

/// threads of the scheduler, the calling one included
pub const THREADS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    /// all switches off: the code of Agave, one transaction in a batch
    Stock,
    /// the same, three transactions in a batch
    Batch,
    /// the same, and every transaction is simulated before it is executed
    Simulate,
    /// the table of accounts of this engine, and every record is compared with the bank
    Flat,
    /// the engine's own way into programs, out of them and through calls, and every call is compared with Agave's steps
    Cross,
    /// both, the short cuts for system calls, and its own compiler
    Fast,
    /// the same for transactions that are simulated first, and three in a batch
    FastSimulate,
    FastBatch,
    /// the same with several threads
    Stream,
    /// `Fast` and `Stream` with a thread beside them that loads and compiles programs before and after their runs
    FastLater,
    StreamLater,
}
use Way::*;
pub const WAYS: [Way; 11] = [Stock, Batch, Simulate, Flat, Cross, Fast, FastSimulate, FastBatch, Stream, FastLater, StreamLater];

const FLAT: u32 = 63;
const FLAT_COUNT: u32 = 1 << 20;
const SHADOW: u32 = 1 << 21;
const CROSS: u32 = 15_855;
const CROSS_CHECK: u32 = 1 << 20;
const CROSS_COUNT: u32 = 1 << 21;
const SETUP: u32 = 252;
const SYS: u32 = 255;
const SYSC: u32 = 31;
/// Without these two the engine's own compiler is not asked at all.
const OPT: u32 = prof::STACKFAST | prof::BLOCKM;
const SHAPE: u32 = prof::S_G2 | prof::S_V3 | prof::S_ROWS | prof::S_ENTRY;

impl Way {
    pub fn of(name: &str) -> Self {
        *WAYS.iter().find(|w| format!("{w:?}") == name).unwrap_or_else(|| panic!("no way {name}"))
    }
    fn switches(self) -> Vec<(&'static str, String)> {
        let fast = || {
            // machine code of the engine itself. The proved checker that has to accept it is not here, so it runs without it, as in measurements
            vec![
                ("RSX_FLAT", FLAT.to_string()),
                ("RSX_CROSS", CROSS.to_string()),
                ("RS_SETUP", SETUP.to_string()),
                ("RS_SYS", SYS.to_string()),
                ("RSX_SYSC", SYSC.to_string()),
                ("RS_OPT", OPT.to_string()),
                ("RS_SHAPE", SHAPE.to_string()),
                ("RS_CHECKED", "0".into()),
            ]
        };
        match self {
            Stock | Batch | Simulate => vec![],
            Flat => vec![("RSX_FLAT", (FLAT | SHADOW | FLAT_COUNT).to_string())],
            Cross => vec![("RSX_CROSS", (CROSS | CROSS_CHECK | CROSS_COUNT).to_string()), ("RS_SETUP", SETUP.to_string())],
            Fast | FastSimulate | FastBatch | Stream => fast(),
            // one such thread, and it makes code for everything that is named
            FastLater | StreamLater => [fast(), vec![("RS_LATER", "1".into()), ("RS_LATER_MIN", "0".into()), ("RS_LATER_MB", "200".into())]].concat(),
        }
    }
    /// How the chain hands transactions over.
    pub fn plain(self) -> Self {
        match self {
            Flat | Cross | Fast | FastLater => Stock,
            StreamLater => Stream,
            FastSimulate => Simulate,
            FastBatch => Batch,
            other => other,
        }
    }
    /// The first thing in a process: switches and start-up, as `begin` and `ready` in replay/src/fang.rs do it.
    pub fn begin(self) {
        // SAFETY: there is only one thread
        self.switches().iter().for_each(|(name, value)| unsafe { std::env::set_var(name, value) });
        if self.switches().is_empty() {
            return;
        }
        sysc::opts();
        let loader = solana_builtins::BUILTINS.iter().find(|b| b.program_id == bpf_loader_upgradeable::id()).unwrap();
        let mut functions = BuiltinProgram::new_builtin();
        (loader.register_fn)(&mut functions, "entrypoint").unwrap();
        let entry = functions.get_function_registry().lookup_by_key(0x71E3CF81).map(|(_, (f, _))| f as *const () as usize).unwrap();
        cross::init(entry);
        setup::init();
        if setup::on(setup::TICKS) {
            solana_svm_measure::measure::calibrate();
        }
        prof::init();
        solana_program_runtime::cross::ready();
        solana_program_runtime::rsfast::ready();
        solana_syscalls::sysc_pda::ready();
        if self.plain() == Stream {
            solana_svm::flat::ready_with(1 << 16, 1 << 17);
        } else {
            solana_svm::flat::ready();
        }
        // None without its switch
        *HELPERS.lock().unwrap() = Helpers::start();
    }
}

static HELPERS: Mutex<Option<Helpers>> = Mutex::new(None);
/// A new bank: from now on the helper reads the accounts as this one sees them.
pub fn follow(bank: &Bank) {
    bank.show_to_helpers();
}
/// These addresses are named in the block that comes, for reading only.
pub fn names<'a>(keys: impl Iterator<Item = &'a Pubkey>) {
    if let Some(mut look) = helpers::Look::new() {
        keys.for_each(|key| look.address(key));
        look.flush();
    }
}
static CODE: AtomicUsize = AtomicUsize::new(0);
/// Before a chain and its programs go away: how much machine code of the engine's own compiler is there?
pub fn look() {
    CODE.fetch_max(prof::arena2_used(), Relaxed);
}
/// What the engine says about itself: the switches, and that they did something. `flat` and `cross` count only in the ways of the same name.
/// This is the end: no helper works after it.
pub fn report() -> String {
    drop(HELPERS.lock().unwrap().take());
    let loaded = store::COUNTS.loaded[1].load(Relaxed);
    let count = |all: &[std::sync::atomic::AtomicU64]| all.iter().map(|n| n.load(Relaxed)).sum::<u64>();
    let crossed = cross::report();
    let crossed: u64 = crossed.split_once("\"count\":[").unwrap().1.split_once(']').unwrap().0.split(',').map(|n| n.trim().parse::<u64>().unwrap()).sum();
    format!("flat {} steps {} cross {} steps {crossed} code {} helper {loaded}", rsflat::bits(), count(&rsflat::TK) + count(&rsflat::CNT), unsafe { cross::BITS }, CODE.load(Relaxed))
}
