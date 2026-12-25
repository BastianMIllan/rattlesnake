//! aws-lc through aws-lc-rs. It chooses its code itself; OPENSSL_ia32cap can hide AVX from it.
use aws_lc_rs::signature::{ParsedPublicKey, PqdsaVerifier, ML_DSA_44};
fn main() {
    common::case::runner("aws-lc-rs", |pk, ctx, msg, sig| {
        let Ok(p) = ParsedPublicKey::new(&ML_DSA_44, pk) else { return 2 };
        let Ok(v) = PqdsaVerifier::new(&p) else { return 2 };
        v.verify_with_context(msg, ctx, sig).is_ok() as u8
    })
}
