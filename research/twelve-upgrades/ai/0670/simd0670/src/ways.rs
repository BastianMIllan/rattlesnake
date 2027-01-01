//! The ways in which this engine runs a program. They are chosen by switches in the environment, once per process.
//!
//! The start-up is that of replay/src/fang.rs, without the parts that belong to that program (its large pages, and the proved checker, which is a library
//! of its own: `RS_CHECKED=0` lets the machine code of this engine run without it).

use {
    solana_program_runtime::program_cache_entry::ProgramCacheEntryType,
    solana_program_runtime::solana_sbpf::{cross, later, prof, program::BuiltinProgram, setup, sysc},
    solana_runtime::bank::Bank,
    solana_sdk_ids::bpf_loader_upgradeable,
    std::sync::Once,
};

type Switch = (&'static str, &'static str);
const OWN: Switch = ("RS_CHECKED", "0");
/// Generator 2, for the programs that it can compile.
const G2: [Switch; 3] = [OWN, ("RS_OPT", "516"), ("RS_SHAPE", "32770")];
/// The shorter ways through the parts around a program: input, system calls, calls into other programs, results.
const LEAN: [Switch; 4] = [("RSX_CROSS", "16367"), ("RS_SYS", "255"), ("RSX_SYSC", "63"), ("RSX_FLAT", "63")];
/// The same, and each step is compared with the usual way.
const CHECK: [Switch; 4] = [("RSX_CROSS", "1064943"), ("RS_SYS", "1048831"), ("RSX_SYSC", "1048639"), ("RSX_FLAT", "2097215")];
/// A smaller part of stack and heap is there from the beginning. Generator 2 leaves such a run to the interpreter, so there is another list for it.
const SETUP: Switch = ("RS_SETUP", "1023");
const SETUP_G2: Switch = ("RS_SETUP", "764");

pub struct Way {
    pub name: &'static str,
    /// who has to have run the programs, see `ran`
    pub by: &'static [&'static str],
    pub switches: Vec<Switch>,
    /// with so many of `CHAINS`
    pub chains: usize,
}
/// The first one is the interpreter: it makes no code at all, so it is the measure for the others.
pub fn all() -> Vec<Way> {
    let way = |name, by, switches: &[&[Switch]]| Way { name, by, switches: switches.concat(), chains: 3 };
    // generator 1 crashes with programs of a chain without SIMD-0219, and did so before the upgrade
    let shape = |name, bits| Way { chains: 2, ..way(name, &["shape"], &[&[OWN, ("RS_OPT", "516"), ("RS_SHAPE", bits)]]) };
    let interpreter = [("RS_LATER", "0"), ("RS_LATER_ALONE", "0,0")];
    // code is made by the thread that needs it, after as many units as the program has instructions
    let on_the_spot = [("RS_LATER", "0"), ("RS_LATER_ALONE", "1,1")];
    let helpers = [("RS_LATER", "2")];
    vec![
        way("interpreter", &["interpreter"], &[&interpreter]),
        way("interpreter, lean", &["interpreter"], &[&interpreter, &LEAN, &[SETUP]]),
        way("agave", &["agave"], &[]),
        way("agave, lean", &["agave"], &[&LEAN, &[SETUP]]),
        way("agave, check", &["agave"], &[&CHECK, &[SETUP]]),
        way("old", &["old"], &[&[OWN]]),
        way("old, all options", &["old"], &[&[OWN, ("RS_OPT", "2047")]]),
        way("old, all options, lean", &["old"], &[&[OWN, ("RS_OPT", "2047"), SETUP], &LEAN]),
        shape("shape", "3"),
        shape("shape, all options", "2047"),
        way("g2", &["g2"], &[&G2]),
        way("g2, lean", &["g2"], &[&G2, &LEAN, &[SETUP_G2]]),
        way("g2, check", &["g2"], &[&G2, &CHECK, &[SETUP_G2]]),
        way("g2, only calls lean", &["g2"], &[&G2, &[("RSX_CROSS", "32"), ("RS_SYS", "16")]]),
        way("g2, first version", &["g2"], &[&G2, &[("RS_G2", "0")]]),
        way("g2, odd", &["g2"], &[&G2, &[("RS_ODD", "1")]]),
        way("g2, no slow steps", &["g2"], &[&G2, &[("RS_SLOWMAX", "0")]]),
        way("on the spot", &["g2", "agave", "interpreter"], &[&G2, &on_the_spot]),
        way("on the spot, lean", &["g2", "agave", "interpreter"], &[&G2, &on_the_spot, &LEAN, &[SETUP_G2]]),
        way("helpers", &["g2", "agave", "interpreter"], &[&G2, &helpers]),
        way("helpers, lean", &["g2", "agave", "interpreter"], &[&G2, &helpers, &LEAN, &[SETUP_G2]]),
        way("helpers, agave", &["agave", "interpreter"], &[&helpers]),
        way("helpers, by chance 1", &["g2", "agave", "interpreter"], &[&G2, &helpers, &LEAN, &[SETUP_G2, ("RS_LATER_MIX", "1")]]),
        way("helpers, by chance 2", &["g2", "agave", "interpreter"], &[&G2, &helpers, &[("RS_LATER_MIX", "2")]]),
    ]
}

pub fn begin() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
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
        if let Some(helpers) = solana_program_runtime::helpers::Helpers::start() {
            std::mem::forget(helpers); // to the end of the process
        }
        solana_program_runtime::cross::ready();
        solana_program_runtime::rsfast::ready();
        solana_syscalls::sysc_pda::ready();
        solana_svm::flat::ready();
    });
}

/// The helpers that make code behind the runs look at the accounts as this bank sees them.
pub fn follow(bank: &Bank) {
    if later::on() {
        bank.show_to_helpers();
    }
}

/// Who was at work: the units that each one has run if code is made later, otherwise how many of the programs have the code of each.
pub fn ran(bank: &Bank) -> Vec<(&'static str, u64)> {
    if later::on() {
        let t = later::totals();
        return vec![("interpreter", t[0]), ("agave", t[1]), ("g2", t[2])];
    }
    let mut n = [("g2", 0), ("shape", 0), ("agave", 0), ("old", 0)];
    for program in crate::Program::all() {
        let entry = bank.load_program(&program.id(), bank.epoch()).expect("a program of the tests");
        let ProgramCacheEntryType::Loaded(exe) = &entry.program else { panic!("{program:?} is {:?}", entry.program) };
        let code = exe.get_compiled_program().expect("no code");
        let k = if code.g2.is_some() { 0 } else if code.shape.is_some() { 1 } else if exe.has_quick() { 2 } else { 3 };
        n[k].1 += 1;
    }
    n.to_vec()
}
