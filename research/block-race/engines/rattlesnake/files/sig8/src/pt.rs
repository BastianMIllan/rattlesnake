//! Edwards point arithmetic (a = -1) on vectors of independent points.
//! Coordinates of every stored point are class C (see `fe`); every formula below states the bound of
//! each linear combination before its `carry` (all < 2^63) and every multiplier input is class C or M.
//! Ub = 267*2^52 < 2^60.06 is the class U limb bound; 1024p has limbs >= 2^61 - 19456 > Ub and
//! 2048p has limbs >= 2^62 - 38912 > 2 Ub, so the subtractions below never wrap.
#![allow(clippy::missing_safety_doc)]
use crate::fe::{self, Fe, M51};
use crate::simd::Simd;

const K1024: [u64; 5] = [1024 * (M51 - 18), 1024 * M51, 1024 * M51, 1024 * M51, 1024 * M51];
const K2048: [u64; 5] = [2048 * (M51 - 18), 2048 * M51, 2048 * M51, 2048 * M51, 2048 * M51];

/// extended coordinates (X:Y:Z:T), x = X/Z, y = Y/Z, xy = T/Z; all class C
#[derive(Clone, Copy)]
pub struct Ext<S: Simd> {
    pub x: Fe<S>,
    pub y: Fe<S>,
    pub z: Fe<S>,
    pub t: Fe<S>,
}
/// completed coordinates: X = E F, Y = G H, Z = F G, T = E H; all class C
#[derive(Clone, Copy)]
pub struct Comp<S: Simd> {
    pub e: Fe<S>,
    pub f: Fe<S>,
    pub g: Fe<S>,
    pub h: Fe<S>,
}
/// cached form (Y+X, Y-X, Z, 2dT); yp, ym, z class C, t2d class C or M (negated)
#[derive(Clone, Copy)]
pub struct Cached<S: Simd> {
    pub yp: Fe<S>,
    pub ym: Fe<S>,
    pub z: Fe<S>,
    pub t2d: Fe<S>,
}
/// affine Niels form (y+x, y-x, 2dxy) of a point with Z = 1
#[derive(Clone, Copy)]
pub struct Niels<S: Simd> {
    pub yp: Fe<S>,
    pub ym: Fe<S>,
    pub t2d: Fe<S>,
}

impl<S: Simd> Ext<S> {
    #[inline(always)]
    pub unsafe fn identity() -> Self {
        Ext { x: Fe::zero(), y: Fe::one(), z: Fe::one(), t: Fe::zero() }
    }
}

/// 2P (dbl-2008-hwcd, a = -1). Reads X, Y, Z (class C).
/// xx, yy, zz, s = (X+Y)^2 are class U (X+Y < 2^53 is carried to class C first).
/// G = yy - xx      as 1024p + yy - xx          < 2^61 + Ub        < 2^62
/// H = -xx - yy     as 2048p - xx - yy          <= 2048p           < 2^62
/// E = s - xx - yy  as s + H                    < Ub + 2^62        < 2^63
/// F = G - 2 zz     as G + 2048p - 2 zz         < 2^62 + 2^62      = 2^63
#[inline(always)]
pub unsafe fn dbl<S: Simd>(p: &Ext<S>) -> Comp<S> {
    let xx = fe::sq_u(&p.x);
    let yy = fe::sq_u(&p.y);
    let zz = fe::sq_u(&p.z);
    let s = fe::sq_u(&fe::carry(fe::add(&p.x, &p.y)));
    let k1 = Fe::<S>::c(K1024);
    let k2 = Fe::<S>::c(K2048);
    let g = fe::sub_raw(&fe::add(&k1, &yy), &xx);
    let h = fe::sub_raw(&fe::sub_raw(&k2, &xx), &yy);
    let e = fe::add(&s, &h);
    let f = fe::sub_raw(&fe::add(&g, &k2), &fe::dbl(&zz));
    Comp { e: fe::carry(e), f: fe::carry(f), g: fe::carry(g), h: fe::carry(h) }
}

/// completed -> extended (4M) or projective (3M, T left as garbage = E) when `need_t` is false
#[inline(always)]
pub unsafe fn ext<S: Simd>(c: &Comp<S>, need_t: bool) -> Ext<S> {
    Ext {
        x: fe::mul(&c.e, &c.f),
        y: fe::mul(&c.g, &c.h),
        z: fe::mul(&c.f, &c.g),
        t: if need_t { fe::mul(&c.e, &c.h) } else { c.e },
    }
}

/// P + Q, Q cached (add-2008-hwcd-3, a = -1, k = 2d). P class C with valid T.
/// Y1+X1 < 2^53 and Y1-X1 as Y1 + 2p - X1 < 2^53 are carried to class C.
/// a, b, c, d are class U; d2 = 2d < 2 Ub.
/// E = b - a   as b + 1024p - a   < Ub + 2^61     < 2^62
/// H = b + a                      < 2 Ub          < 2^62
/// F = d2 - c  as d2 + 1024p - c  < 2 Ub + 2^61   < 2^63
/// G = d2 + c                     < 3 Ub          < 2^63
#[inline(always)]
pub unsafe fn add_cached<S: Simd>(p: &Ext<S>, q: &Cached<S>) -> Comp<S> {
    let yp1 = fe::carry(fe::add(&p.y, &p.x));
    let ym1 = fe::carry(fe::sub2(&p.y, &p.x));
    let a = fe::mul_u(&ym1, &q.ym);
    let b = fe::mul_u(&yp1, &q.yp);
    let c = fe::mul_u(&p.t, &q.t2d);
    let d2 = fe::dbl(&fe::mul_u(&p.z, &q.z));
    finish_add(&a, &b, &c, &d2)
}

/// P + Q, Q affine Niels (Z2 = 1): as add_cached with d2 = 2 Z1 < 2^53 (class C doubled).
#[inline(always)]
pub unsafe fn add_niels<S: Simd>(p: &Ext<S>, q: &Niels<S>) -> Comp<S> {
    let yp1 = fe::carry(fe::add(&p.y, &p.x));
    let ym1 = fe::carry(fe::sub2(&p.y, &p.x));
    let a = fe::mul_u(&ym1, &q.ym);
    let b = fe::mul_u(&yp1, &q.yp);
    let c = fe::mul_u(&p.t, &q.t2d);
    let d2 = fe::dbl(&p.z);
    finish_add(&a, &b, &c, &d2)
}

#[inline(always)]
unsafe fn finish_add<S: Simd>(a: &Fe<S>, b: &Fe<S>, c: &Fe<S>, d2: &Fe<S>) -> Comp<S> {
    let k1 = Fe::<S>::c(K1024);
    let e = fe::sub_raw(&fe::add(b, &k1), a);
    let h = fe::add(b, a);
    let f = fe::sub_raw(&fe::add(d2, &k1), c);
    let g = fe::add(d2, c);
    Comp { e: fe::carry(e), f: fe::carry(f), g: fe::carry(g), h: fe::carry(h) }
}

/// extended -> cached: Y+X and Y + 2p - X (< 2^53) carried to class C; 2dT = mul(T, 2d) class C.
#[inline(always)]
pub unsafe fn cached<S: Simd>(p: &Ext<S>) -> Cached<S> {
    Cached {
        yp: fe::carry(fe::add(&p.y, &p.x)),
        ym: fe::carry(fe::sub2(&p.y, &p.x)),
        z: p.z,
        t2d: fe::mul(&p.t, &Fe::c(fe::EDWARDS_D2)),
    }
}

/// Exactly CompressedEdwardsY::decompress of curve25519-dalek 4.1.3 / solana-ed25519 0.2.4, lane by lane.
/// w: the 32 bytes as four little-endian words. Returns (lanes that decompress, point); the point of a
/// failing lane is garbage but finite. Y keeps the unreduced value of the low 255 bits (as from_bytes).
#[inline(always)]
pub unsafe fn decompress<S: Simd>(w: &[S::V; 4]) -> (u8, Ext<S>) {
    let y = fe::from_words::<S>(w); // limbs < 2^51
    let one = Fe::<S>::one();
    let yy = fe::sq(&y);
    let u = fe::carry(fe::sub2(&yy, &one)); // yy + 2p - 1 < 2^53
    let v = fe::carry(fe::add(&fe::mul(&yy, &Fe::c(fe::EDWARDS_D)), &one)); // < 2^53
    let (ok, x) = fe::sqrt_ratio_i(&u, &v);
    let sign = S::neg_mask(w[3]); // bit 255
    let x = Fe::blend(sign, &x, &fe::carry(fe::neg(&x)));
    let t = fe::mul(&x, &y);
    (ok, Ext { x, y, z: one, t })
}

/// canonical encodings (y words, sign bit clear) of the y-coordinates of the 8 points of order
/// dividing 8: y in {0, 1, p-1, y8, p-y8}; a point on the curve has small order iff its y is one of these.
pub const SMALL_Y: [[u64; 4]; 5] = [
    [0, 0, 0, 0],
    [1, 0, 0, 0],
    [0xffff_ffff_ffff_ffec, u64::MAX, u64::MAX, 0x7fff_ffff_ffff_ffff],
    // y8 = bytes 26e8958f c2b227b0 45c3f489 f2ef98f0 d5dfac05 d3c63339 b1380288 6d53fc05 (little endian)
    [0xb027b2c28f95e826, 0xf098eff289f4c345, 0x3933c6d305acdfd5, 0x05fc536d880238b1],
    // p - y8
    [0x4fd84d3d706a17c7, 0x0f67100d760b3cba, 0xc6cc392cfa53202a, 0x7a03ac9277fdc74e],
];

/// lanes whose canonical y words (sign bit clear) are one of SMALL_Y
#[inline(always)]
pub unsafe fn small_y<S: Simd>(y: &[S::V; 4]) -> u8 {
    let mut m = 0u8;
    for c in SMALL_Y.iter() {
        m |= S::eq(y[0], S::splat(c[0])) & S::eq(y[1], S::splat(c[1])) & S::eq(y[2], S::splat(c[2])) & S::eq(y[3], S::splat(c[3]));
    }
    m
}

/// compressed encoding of an extended point: (canonical y words with bit 255 = parity of x)
/// and the canonical y words alone. One inversion per vector (all lanes at once).
#[inline(always)]
pub unsafe fn compress<S: Simd>(p: &Ext<S>) -> ([S::V; 4], [S::V; 4]) {
    let zi = fe::invert(&p.z);
    let x = fe::canon(&fe::mul(&p.x, &zi));
    let y = fe::canon(&fe::mul(&p.y, &zi));
    let yw = fe::to_words(&y);
    let mut enc = yw;
    enc[3] = S::or(yw[3], S::shl::<63>(S::and(x.0[0], S::splat(1))));
    (enc, yw)
}
