//! SIMD-0706 in its parts: the environment that new programs are checked against, and the one that programs run in.

use {
    simd0706::*,
    solana_program_runtime::{
        deploy::morph_into_deployment_environment,
        execution_budget::SVMTransactionExecutionBudget,
        invoke_context::InvokeContext,
        loaded_programs::ProgramRuntimeEnvironment,
        solana_sbpf::{
            elf::Executable,
            error::EbpfError,
            program::{BuiltinProgram, FunctionRegistry, SBPFVersion},
            verifier::{RequisiteVerifier, VerifierError},
            vm::Config,
        },
    },
    solana_syscalls::create_program_runtime_environment,
    std::sync::Arc,
};

fn features(on: bool) -> agave_feature_set::FeatureSet {
    let mut set = agave_feature_set::FeatureSet::all_enabled();
    if !on {
        set.deactivate(&FEATURE);
    }
    set
}
fn environment(on: bool, for_deployments: bool) -> ProgramRuntimeEnvironment {
    create_program_runtime_environment(&features(on).runtime_features(), &SVMTransactionExecutionBudget::default(), for_deployments, false).unwrap()
}

/// The verifier's word about this code as a program of that version, with the syscalls of a deployment.
fn verdict(version: SBPFVersion, text: &[u8], reject: bool) -> Result<(), EbpfError> {
    let deployment = morph_into_deployment_environment(environment(true, false), false, reject).unwrap();
    // version 4 isn't open on the chain yet, so the range of versions is wider here than there
    let config = Config { enabled_sbpf_versions: SBPFVersion::V0..=SBPFVersion::V4, ..deployment.get_config().clone() };
    let mut loader = BuiltinProgram::new_loader(config);
    for (key, (name, function)) in deployment.get_function_registry().iter() {
        assert_eq!(hash(std::str::from_utf8(name).unwrap()), key);
        loader.register_function(std::str::from_utf8(name).unwrap(), function).unwrap();
    }
    Executable::<InvokeContext>::from_text_bytes(text, Arc::new(loader), version, FunctionRegistry::default()).unwrap().verify::<RequisiteVerifier>()
}

/// Programs that are on the chain already are loaded with this environment. It stays the same one, so nothing has to be loaded again and nothing that
/// runs today stops running.
#[test]
fn running_programs_keep_their_environment() {
    assert!(*environment(true, false) == *environment(false, false));
    assert!(!environment(true, false).get_config().reject_unregistered_static_syscalls);
    assert!(environment(true, false).get_function_registry().lookup_by_name(b"sol_alloc_free_").is_some());
}

#[test]
fn environment_of_deployments() {
    for on in [false, true] {
        let direct = environment(on, true);
        assert_eq!(direct.get_config().reject_unregistered_static_syscalls, on);
        let derived = morph_into_deployment_environment(environment(on, false), false, on).unwrap();
        assert_eq!(derived.get_config().reject_unregistered_static_syscalls, on);
        for e in [&*direct, &derived] {
            assert!(e.get_config().reject_broken_elfs);
            assert!(e.get_function_registry().lookup_by_name(b"sol_alloc_free_").is_none());
            assert!(e.get_function_registry().lookup_by_name(b"sol_log_").is_some());
        }
    }
}

/// "sBPFv3 (or later) programs containing a call instruction to `sol_alloc_free_` (i.e. `CALL_IMM 0x83F00E8F`) or an unknown syscall"
#[test]
fn version_3_and_later() {
    let call = |src, imm| [insn(0x85, 0, src, 0, imm), insn(0x95, 0, 0, 0, 0)].concat();
    for version in [SBPFVersion::V3, SBPFVersion::V4] {
        for number in [ALLOC_FREE, UNKNOWN, 0, 1, u32::MAX] {
            let v = verdict(version, &call(0, number), true);
            assert!(matches!(v, Err(EbpfError::VerifierError(VerifierError::InvalidSyscall(n))) if n == number), "{version:?} {number:#x} {v:?}");
            verdict(version, &call(0, number), false).unwrap();
        }
        // a syscall that exists, and a call of a function of the program itself (its number is a distance)
        verdict(version, &call(0, hash("sol_log_")), true).unwrap();
        verdict(version, &call(1, u32::MAX), true).unwrap();
    }
}

/// Every syscall that a program may call today can still be deployed.
#[test]
fn all_other_syscalls_stay() {
    let execution = environment(true, false);
    let (mut fine, mut refused) = (0, vec![]);
    for (number, (name, _)) in execution.get_function_registry().iter() {
        let text = [insn(0x85, 0, 0, 0, number), insn(0x95, 0, 0, 0, 0)].concat();
        match verdict(SBPFVersion::V3, &text, true) {
            Ok(()) => fine += 1,
            Err(_) => refused.push(String::from_utf8_lossy(name).into_owned()),
        }
    }
    assert_eq!(refused, ["sol_alloc_free_"]);
    assert!(fine > 30, "{fine}");
}
