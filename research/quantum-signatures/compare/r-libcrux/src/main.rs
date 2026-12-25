//! Cryspen's libcrux-ml-dsa. PATH_LIBCRUX chooses the code: portable, avx2, or auto for the
//! library's own choice.
use libcrux_ml_dsa::ml_dsa_44::{self as m, MLDSA44Signature, MLDSA44VerificationKey};
use libcrux_ml_dsa::VerificationError as E;
fn main() {
    common::case::runner("libcrux", |pk, ctx, msg, sig| {
        let (Ok(pk), Ok(sig)) = (pk.try_into(), sig.try_into()) else { return 2 };
        let (pk, sig) = (MLDSA44VerificationKey::new(pk), MLDSA44Signature::new(sig));
        let r = match std::env::var("PATH_LIBCRUX").as_deref() {
            Ok("portable") => m::portable::verify(&pk, msg, ctx, &sig),
            Ok("avx2") => m::avx2::verify(&pk, msg, ctx, &sig),
            Ok("auto") => m::verify(&pk, msg, ctx, &sig),
            _ => return 3,
        };
        match r {
            Ok(()) => 1,
            Err(E::MalformedHintError) => 2,
            Err(E::VerificationContextTooLongError) => 2,
            Err(_) => 0,
        }
    })
}
