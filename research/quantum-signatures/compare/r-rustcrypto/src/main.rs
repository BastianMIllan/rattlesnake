//! RustCrypto's ml-dsa, with the same calls as solana-typed-signature (blueshift-gg/solana-sdk at
//! 68650ae75301f169e060698457594c9339b1bb4f), which Agave's pull request 131 uses. The versions in
//! Cargo.toml are those of that pull request's lock file.
use ml_dsa::{EncodedVerifyingKey, MlDsa44, Signature, VerifyingKey};
fn main() {
    common::case::runner("rustcrypto", |pk, ctx, msg, sig| {
        let (Ok(pk), Ok(sig)) =
            (EncodedVerifyingKey::<MlDsa44>::try_from(pk), Signature::<MlDsa44>::try_from(sig))
        else {
            return 2;
        };
        VerifyingKey::<MlDsa44>::decode(&pk).verify_with_context(msg, ctx, &sig) as u8
    })
}
