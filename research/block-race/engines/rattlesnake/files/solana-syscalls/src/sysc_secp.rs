//! THROWAWAY prototype (unproved), RSX_SYSC bit 16: secp256k1 public key recovery with k256's variable-time arithmetic
//! (GLV and wNAF double-scalar multiplication) in place of libsecp256k1 0.7. For inputs that the syscall has already accepted
//! (r, s < n, recovery id 0..3, message = hash mod n) it is the same function as libsecp256k1::recover: Q = u1 G + u2 R with
//! u1 = -z/r, u2 = s/r, and an error exactly when r = 0, s = 0, (id & 2 and r >= p - n), x not on the curve, or Q = infinity.
use k256::{
    elliptic_curve::{
        ff::{Field, PrimeField},
        group::{Curve, Group},
        ops::{LinearCombination, Reduce},
        point::{AffineCoordinates, DecompressPoint},
        subtle::Choice,
    },
    AffinePoint, FieldBytes, ProjectivePoint, Scalar,
};

/// p - n, big-endian
const P_MINUS_N: [u8; 32] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0x45, 0x51, 0x23, 0x19, 0x50, 0xb7, 0x5f, 0xc4, 0x40, 0x2d, 0xa1, 0x72, 0x2f,
    0xc9, 0xba, 0xee,
];
/// n, big-endian
const N: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe, 0xba, 0xae, 0xdc, 0xe6, 0xaf,
    0x48, 0xa0, 0x3b, 0xbf, 0xd2, 0x5e, 0x8c, 0xd0, 0x36, 0x41, 0x41,
];

/// x and y of the recovered key (big-endian), or None where libsecp256k1::recover fails
pub fn recover(hash: &[u8; 32], rec_id: u8, sig: &[u8; 64]) -> Option<[u8; 64]> {
    let rb: [u8; 32] = sig[..32].try_into().unwrap();
    let sb: [u8; 32] = sig[32..].try_into().unwrap();
    let r = Option::<Scalar>::from(Scalar::from_repr(FieldBytes::from(rb)))?;
    let s = Option::<Scalar>::from(Scalar::from_repr(FieldBytes::from(sb)))?;
    if bool::from(r.is_zero()) || bool::from(s.is_zero()) || rec_id > 3 {
        return None;
    }
    let mut x = rb;
    if rec_id & 2 != 0 {
        if rb >= P_MINUS_N {
            return None;
        }
        let mut c = 0u16;
        for i in (0..32).rev() {
            let t = x[i] as u16 + N[i] as u16 + c;
            x[i] = t as u8;
            c = t >> 8;
        }
    }
    let big_r = Option::<AffinePoint>::from(AffinePoint::decompress(&FieldBytes::from(x), Choice::from(rec_id & 1)))?;
    let z = <Scalar as Reduce<FieldBytes>>::reduce(&FieldBytes::from(*hash));
    let rn = Option::<Scalar>::from(r.invert_vartime())?;
    let u1 = -(rn * z);
    let u2 = rn * s;
    let q = ProjectivePoint::lincomb_vartime(&[(ProjectivePoint::GENERATOR, u1), (ProjectivePoint::from(big_r), u2)]);
    if bool::from(q.is_identity()) {
        return None;
    }
    let a = q.to_affine();
    let mut out = [0u8; 64];
    out[..32].copy_from_slice(a.x().as_slice());
    out[32..].copy_from_slice(a.y().as_slice());
    Some(out)
}

/// libsecp256k1's answer for the same input, as the syscall computes it (None: an error)
pub fn stock(hash: &[u8; 32], rec_id: u8, sig: &[u8; 64]) -> Option<Option<[u8; 64]>> {
    let message = libsecp256k1::Message::parse_slice(hash).ok()?;
    let recovery_id = libsecp256k1::RecoveryId::parse(rec_id).ok()?;
    let signature = libsecp256k1::Signature::parse_standard_slice(sig).ok()?;
    Some(libsecp256k1::recover(&message, &signature, &recovery_id).ok().map(|k| k.serialize()[1..65].try_into().unwrap()))
}

/// random and edge inputs against libsecp256k1; returns (compared, recovered)
pub fn selftest(n: u64) -> (u64, u64) {
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    let mut rnd = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut fill = |b: &mut [u8]| b.iter_mut().for_each(|v| *v = rnd() as u8);
    let (mut cmp, mut ok) = (0, 0);
    let mut n_minus = N;
    n_minus[31] -= 1;
    let mut pmn_minus = P_MINUS_N;
    pmn_minus[31] -= 1;
    for i in 0..n {
        let mut hash = [0u8; 32];
        let mut sig = [0u8; 64];
        fill(&mut hash);
        fill(&mut sig);
        // every edge case below with every recovery id
        let id = ((i / 16) % 4) as u8;
        match i % 16 {
            // small r, so that r + n is a field element for ids 2 and 3
            1 | 2 | 3 => sig[..16].fill(0),
            4 => sig[..32].copy_from_slice(&pmn_minus),
            5 => sig[..32].copy_from_slice(&P_MINUS_N),
            6 => sig[32..].copy_from_slice(&n_minus),
            7 => sig[..32].copy_from_slice(&n_minus),
            8 => hash = N,
            9 => hash = [0xff; 32],
            10 => hash = [0; 32],
            11 => sig[..32].fill(0),
            12 => sig[32..].fill(0),
            13 => { sig[..31].fill(0); sig[31] = 1 }
            _ => {}
        }
        if i % 32 == 0 {
            // a key of the form k G with a known valid signature is not needed: random r gives a point half of the time
            sig[0] &= 0x7f;
        }
        let Some(want) = stock(&hash, id, &sig) else { continue };
        let got = recover(&hash, id, &sig);
        assert_eq!(got, want, "RSX_SYSC secp256k1 selftest at {i}: hash {hash:02x?} id {id} sig {sig:02x?}");
        cmp += 1;
        ok += got.is_some() as u64;
    }
    (cmp, ok)
}
