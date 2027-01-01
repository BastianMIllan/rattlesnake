//! SIMD-0690: whoever replaces a program together with a feature gate says which program it has to be, by its hash.

use {
    agave_feature_set::replace_ata_with_p_ata,
    last_tests::*,
    solana_account::{Account, AccountSharedData, ReadableAccount},
    solana_builtins::{
        core_bpf_migration::{CoreBpfMigrationConfig, CoreBpfMigrationTargetType},
        test_only::zk_elgamal_proof_program,
    },
    solana_hash::Hash,
    solana_loader_v3_interface::{get_program_data_address, state::UpgradeableLoaderState},
    solana_pubkey::Pubkey,
    solana_sdk_ids::{bpf_loader, bpf_loader_upgradeable, native_loader},
    solana_signer::Signer,
};

const OLD: &[u8] = programs::PLAIN1_V3;
const NEW: &[u8] = programs::PLAIN2_V3;

/// The rule of the text, written down a second time
fn hash_of(elf: &[u8]) -> Hash {
    let mut elf = elf.to_vec();
    while elf.last() == Some(&0) {
        elf.pop();
    }
    solana_sha256_hasher::hash(&elf)
}

// ------------------------------------------------ the three procedures

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    /// SIMD-0088: a builtin that has an account, and one that has none
    Builtin,
    Stateless,
    /// SIMD-0418: a program of the second loader
    LoaderV2,
    /// SIMD-0495: a program that has been migrated before
    CoreBpf,
}
const KINDS: [Kind; 4] = [Kind::Builtin, Kind::Stateless, Kind::LoaderV2, Kind::CoreBpf];

struct Case {
    w: World,
    kind: Kind,
    target: Pubkey,
    buffer: Pubkey,
    authority: Option<Pubkey>,
}
impl Case {
    /// The program is there, and the buffer with the bytes `elf` behind its state.
    fn new(kind: Kind, active: bool, elf: &[u8], authority: bool) -> Self {
        let missing: &[Pubkey] = if active { &[] } else { &[simd_0690()] };
        let mut w = World::without(missing);
        let authority = authority.then(|| w.payer.pubkey());
        let target = match kind {
            Kind::CoreBpf => {
                let id = w.key().pubkey();
                for (key, account) in program_accounts(&id, OLD, authority) {
                    w.store(&key, &account);
                }
                id
            }
            _ => w.key().pubkey(),
        };
        let data = match kind {
            Kind::Builtin => Some((native_loader::id(), b"some_program".to_vec())),
            Kind::LoaderV2 => Some((bpf_loader::id(), OLD.to_vec())),
            _ => None,
        };
        if let Some((owner, data)) = data {
            let account = Account { lamports: 1_000_000_000, data, owner, executable: true, rent_epoch: u64::MAX };
            w.store(&target, &account.into());
        }
        let buffer = w.key().pubkey();
        w.store(&buffer, &loader_account(&UpgradeableLoaderState::Buffer { authority_address: authority }, elf));
        w.go_to(2);
        Self { w, kind, target, buffer, authority }
    }
    fn go(&self, hash: &Hash) -> Result<(), String> {
        let bank = &self.w.bank;
        let builtin = |migration_target| {
            let config = CoreBpfMigrationConfig {
                source_buffer_address: self.buffer,
                upgrade_authority_address: self.authority,
                feature_id: Pubkey::default(),
                migration_target,
                verified_build_hash: *hash,
                datapoint_name: "last_tests",
            };
            bank.migrate_builtin_to_core_bpf_for_tests(&self.target, &config, false)
        };
        match self.kind {
            Kind::Builtin => builtin(CoreBpfMigrationTargetType::Builtin),
            Kind::Stateless => builtin(CoreBpfMigrationTargetType::Stateless),
            Kind::LoaderV2 => bank.upgrade_loader_v2_program_with_loader_v3_program_for_tests(&self.target, &self.buffer, hash, false),
            Kind::CoreBpf => bank.upgrade_core_bpf_program_for_tests(&self.target, &self.buffer, hash),
        }
    }
    /// everything that a procedure can touch
    fn state(&self) -> (Vec<Option<AccountSharedData>>, u64) {
        let keys = [self.target, get_program_data_address(&self.target), self.buffer];
        (keys.map(|key| self.w.bank.get_account(&key)).to_vec(), self.w.bank.capitalization())
    }
    /// The new program is there, with all bytes of the buffer, and it runs.
    #[track_caller]
    fn is_new(&mut self, elf: &[u8]) {
        let [program, data, buffer] = self.state().0.try_into().unwrap();
        let (program, data) = (program.unwrap(), data.unwrap());
        assert_eq!(program.owner(), &bpf_loader_upgradeable::id());
        assert_eq!(&data.data()[UpgradeableLoaderState::size_of_programdata_metadata()..], elf);
        assert_eq!(buffer, None);
        self.w.go_to(3);
        let out = self.w.start(&self.target);
        assert_eq!((&out.status, out.returned()), (&Ok(()), Some(2)), "{}", out.text());
    }
}
/// It fails with this text, and the bank is as if nobody had tried: the accounts, the lamports of all, and the hash of the state.
#[track_caller]
fn fails(make: impl Fn() -> Case, hash: &Hash, why: impl Fn(&Case) -> String) {
    let (mut tried, mut other) = (make(), make());
    let before = tried.state();
    assert_eq!(tried.go(hash), Err(why(&tried)), "{:?}", tried.kind);
    assert_eq!(tried.state(), before);
    // the old program does what it did
    for case in [&mut tried, &mut other] {
        case.w.go_to(3);
    }
    let (a, b) = (tried.w.start(&tried.target), other.w.start(&other.target));
    assert_eq!(a, b);
    if matches!(tried.kind, Kind::LoaderV2 | Kind::CoreBpf) {
        assert_eq!((&a.status, a.returned()), (&Ok(()), Some(1)), "{}", a.text());
    }
    assert_eq!(tried.w.hash(), other.w.hash());
}
fn mismatch(case: &Case, expected: &Hash, actual: &Hash) -> String {
    format!("Build hash mismatch for buffer {}. Expected: {expected}, Got: {actual}", case.buffer)
}

#[test]
fn the_right_program() {
    for kind in KINDS {
        for authority in [true, false] {
            for active in [true, false] {
                for zeros in [0, 1, 7, 5_000] {
                    let elf = [NEW, &vec![0; zeros]].concat();
                    let mut case = Case::new(kind, active, &elf, authority);
                    assert_eq!(case.go(&hash_of(NEW)), Ok(()), "{kind:?}");
                    case.is_new(&elf);
                }
            }
        }
    }
}

/// With the feature a wrong hash stops everything. Without it nobody looks at it.
#[test]
fn the_wrong_hash() {
    let with_zeros = [NEW, &[0; 100]].concat();
    // the zeros of the buffer, the state in front of the program, another program, no hash at all
    let state = loader_account(&UpgradeableLoaderState::Buffer { authority_address: None }, &with_zeros);
    let wrong = [
        solana_sha256_hasher::hash(&with_zeros),
        solana_sha256_hasher::hash(state.data()),
        hash_of(state.data()),
        hash_of(OLD),
        hash_of(&[]),
        Hash::default(),
        Hash::new_from_array([0xff; 32]),
    ];
    for kind in KINDS {
        for hash in &wrong {
            fails(|| Case::new(kind, true, &with_zeros, true), hash, |case| mismatch(case, hash, &hash_of(NEW)));
            let mut case = Case::new(kind, false, &with_zeros, true);
            assert_eq!(case.go(hash), Ok(()));
            case.is_new(&with_zeros);
        }
    }
}

/// Somebody has changed the buffer after the hash was written down.
#[test]
fn another_program_in_the_buffer() {
    let good = hash_of(NEW);
    for kind in KINDS {
        let mut others = vec![OLD.to_vec(), vec![], vec![0; 300], NEW[1..].to_vec(), [&[0], NEW].concat()];
        // one more byte behind the zeros, and one bit in each part of the program
        others.push([NEW, &[0; 50], &[1]].concat());
        for at in (0..NEW.len()).step_by(NEW.len() / 12) {
            let mut elf = NEW.to_vec();
            elf[at] ^= 1;
            others.push(elf);
        }
        for elf in others {
            fails(|| Case::new(kind, true, &elf, true), &good, |case| mismatch(case, &good, &hash_of(&elf)));
        }
        // without the feature the program of the attacker is the new one
        let mut elf = [NEW, &[0; 50], &[1]].concat();
        let mut case = Case::new(kind, false, &elf, true);
        assert_eq!(case.go(&good), Ok(()));
        case.is_new(&elf);
        // the hash says which program it is, not whether it is one
        for zeros in [0, 300] {
            elf = vec![0; zeros];
            for active in [true, false] {
                fails(|| Case::new(kind, active, &elf, true), &hash_of(&[]), |case| {
                    // what the loader says to that is as before
                    Case::new(case.kind, false, &elf, true).go(&good).unwrap_err()
                });
            }
        }
    }
}

/// The checks that were there before come first if they belong to the buffer itself, and last if they compare it with something else.
#[test]
fn other_mistakes() {
    let wrong = Hash::default();
    for kind in KINDS {
        for active in [true, false] {
            let broken = |change: &dyn Fn(&Case)| {
                let mut case = Case::new(kind, active, NEW, true);
                change(&case);
                case.w.go_to(4);
                let before = case.state();
                let error = case.go(&wrong).unwrap_err();
                assert_eq!(case.state(), before);
                (case.buffer, error)
            };
            // there is none
            let (buffer, error) = broken(&|case| case.w.store(&case.buffer, &AccountSharedData::default()));
            assert_eq!(error, format!("Account not found: {buffer}"));
            // of somebody else
            let (buffer, error) = broken(&|case| {
                let mut account: Account = case.w.account(&case.buffer).into();
                account.owner = bpf_loader::id();
                case.w.store(&case.buffer, &account.into());
            });
            assert_eq!(error, format!("Incorrect account owner for {buffer}"));
            // not a buffer, or too short for one
            for data in [bincode::serialize(&UpgradeableLoaderState::Uninitialized).unwrap(), vec![0; 100], vec![1, 0, 0, 0], vec![]] {
                let (buffer, error) = broken(&|case| {
                    let mut account: Account = case.w.account(&case.buffer).into();
                    account.data = data.clone();
                    case.w.store(&case.buffer, &account.into());
                });
                assert!(!error.contains("hash") && (error.contains(&buffer.to_string()) || data.len() < 37), "{error}");
            }
            // the target is no target: that was asked before the buffer, and still is
            let (_, error) = broken(&|case| {
                let odd = AccountSharedData::new(5_000_000, 0, &Pubkey::new_from_array([9; 32]));
                case.w.store(&case.target, &odd);
            });
            assert!(!error.contains("hash"), "{error}");
        }
        // another authority than the one that is expected: a check that comes after the hash
        let with_authority = |active| {
            let mut case = Case::new(kind, active, NEW, true);
            let other = UpgradeableLoaderState::Buffer { authority_address: Some(Pubkey::new_from_array([7; 32])) };
            case.w.store(&case.buffer, &loader_account(&other, NEW));
            case.w.go_to(4);
            case
        };
        if kind != Kind::LoaderV2 {
            let old = with_authority(false).go(&wrong).unwrap_err();
            assert!(old.starts_with("Upgrade authority mismatch"), "{old}");
            assert_eq!(with_authority(true).go(&hash_of(NEW)).unwrap_err(), old);
            let case = with_authority(true);
            assert_eq!(case.go(&wrong).unwrap_err(), mismatch(&case, &wrong, &hash_of(NEW)));
        }
    }
}

// ------------------------------------------------ the chain does it

/// When does the chain turn SIMD-0690 on?
#[derive(Clone, Copy, PartialEq, Debug)]
enum Since {
    Ever,
    /// with the same epoch as the migration
    Now,
    /// one epoch after the migration
    Later,
    Never,
}

/// Two migrations that this engine knows, started by their features. What is in the buffers here is not what the engine expects.
#[test]
fn activations() {
    let elgamal = solana_sdk_ids::zk_elgamal_proof_program::id();
    let ata = replace_ata_with_p_ata::SPL_ASSOCIATED_TOKEN_ACCOUNT_PROGRAM_ID;
    let migrations = [
        (elgamal, zk_elgamal_proof_program::CONFIG.feature_id, zk_elgamal_proof_program::CONFIG.source_buffer_address),
        (ata, replace_ata_with_p_ata::id(), replace_ata_with_p_ata::PROGRAM_BUFFER),
    ];
    let authority = zk_elgamal_proof_program::CONFIG.upgrade_authority_address;
    for (target, feature, buffer) in migrations {
        for since in [Since::Ever, Since::Now, Since::Later, Since::Never] {
            let missing = if since == Since::Ever { vec![feature] } else { vec![feature, simd_0690()] };
            let program = Account { lamports: 1_000_000_000, data: OLD.to_vec(), owner: bpf_loader::id(), executable: true, rent_epoch: u64::MAX };
            let accounts = vec![
                (ata, program.into()),
                (buffer, loader_account(&UpgradeableLoaderState::Buffer { authority_address: authority }, NEW)),
            ];
            let mut w = World::new(&missing, accounts);
            let keys = [target, get_program_data_address(&target), buffer];
            let state = |w: &World| keys.map(|key| w.bank.get_account(&key));
            let (before, old) = (state(&w), w.start(&target));
            assert!(before[0].is_some() && before[1].is_none() && before[2].is_some());
            assert_ne!(old.returned(), Some(2));
            w.order(&feature);
            if since == Since::Now {
                w.order(&simd_0690());
            }
            w.walk_to(EPOCH - 1);
            assert!(!w.is_active(&feature));
            let all = w.bank.capitalization();
            w.walk_to(EPOCH);
            // marked as activated, whatever has become of the program
            assert!(w.is_active(&feature));
            let mark = w.account(&feature);
            assert_eq!(solana_feature_gate_interface::from_account(&mark).unwrap().activated_at, Some(EPOCH));
            let checked = matches!(since, Since::Ever | Since::Now);
            assert_eq!(w.is_active(&simd_0690()), checked);
            if since == Since::Later {
                w.order(&simd_0690());
            }
            for slot in [EPOCH, EPOCH + 1, 2 * EPOCH + 1] {
                w.walk_to(slot);
                if checked {
                    assert_eq!(state(&w), before, "{since:?}");
                    let out = w.start(&target);
                    assert_eq!((&out.status, out.returned(), &out.logs), (&old.status, old.returned(), &old.logs));
                } else {
                    let now = state(&w);
                    assert_eq!(now[0].as_ref().unwrap().owner(), &bpf_loader_upgradeable::id());
                    assert!(now[1].is_some() && now[2].is_none());
                    let out = w.start(&target);
                    if slot > EPOCH {
                        assert_eq!((&out.status, out.returned()), (&Ok(()), Some(2)), "{}", out.text());
                    }
                }
            }
            note(&format!("{since:?} {all}"));
        }
    }
}

/// All of this again, whoever runs the programs.
#[test]
fn every_way() {
    in_every_way();
}
