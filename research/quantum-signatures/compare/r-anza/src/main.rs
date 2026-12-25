//! Anza's draft solana-ml-dsa. Which code runs is decided at build time, see build.sh.
use solana_ml_dsa::{Error, MlDsa44, VerifyingKey};
fn main() {
    common::case::runner("anza", |pk, ctx, msg, sig| {
        let (Ok(pk), Ok(sig)) = (pk.try_into(), sig.try_into()) else { return 2 };
        match VerifyingKey::<MlDsa44>::from_bytes(pk).verify(msg, ctx, sig) {
            Ok(()) => 1,
            Err(Error::InvalidSignature) => 0,
            Err(_) => 3,
        }
    })
}
