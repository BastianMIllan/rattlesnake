//! The vector check: one signature per lane, R' = [S]B + [k](-A) by a joint fixed-window walk
//! (A: signed 5-bit digits, per-lane table of 0..16 A in cached form, entries picked by gathers;
//! B: signed 8-bit digits, shared table of 0..128 B in affine Niels form, also gathered),
//! then compress (one inversion for all lanes) and compare with the 32 bytes of R.
#![allow(clippy::missing_safety_doc)]
use crate::fe::{self, Fe};
use crate::pt::{self, Cached, Ext, Niels};
use crate::scalar::Prep;
use crate::simd::Simd;
use std::sync::OnceLock;

/// B table: entry e (0..=128) is e*B as (y+x, y-x, 2dxy), canonical limbs, 15 words per entry.
pub const BW: usize = 15;
pub const BN: usize = 129;
static BTAB: OnceLock<Box<[u64]>> = OnceLock::new();

/// the standard base point encoding: y = 4/5, sign bit 0
pub const B_BYTES: [u8; 32] = [
    0x58, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
];

#[target_feature(enable = "avx512f,avx512vl,avx512dq,avx512bw,avx512ifma")]
unsafe fn build_btab() -> Box<[u64]> {
    use crate::simd::Y;
    let w: [<Y as Simd>::V; 4] = core::array::from_fn(|i| Y::splat(crate::scalar::words(&B_BYTES)[i]));
    let (_, b) = pt::decompress::<Y>(&w);
    let bc = pt::cached(&b);
    let mut out = vec![0u64; BN * BW].into_boxed_slice();
    // entry 0: identity (1, 1, 0)
    out[0] = 1;
    out[5] = 1;
    let mut cur = b;
    for e in 1..BN {
        if e > 1 {
            cur = pt::ext(&pt::add_cached(&cur, &bc), true);
        }
        let zi = fe::invert(&cur.z);
        let x = fe::mul(&cur.x, &zi);
        let y = fe::mul(&cur.y, &zi);
        let yp = fe::canon(&fe::carry(fe::add(&y, &x)));
        let ym = fe::canon(&fe::carry(fe::sub2(&y, &x)));
        let t2d = fe::canon(&fe::mul(&fe::mul(&x, &y), &Fe::c(fe::EDWARDS_D2)));
        for (c, v) in [yp, ym, t2d].iter().enumerate() {
            for k in 0..5 {
                let mut tmp = [0u64; 4];
                Y::store(tmp.as_mut_ptr(), v.0[k]);
                out[e * BW + c * 5 + k] = tmp[0];
            }
        }
    }
    out
}

pub fn btab() -> &'static [u64] {
    BTAB.get_or_init(|| unsafe { build_btab() })
}

const LANE_IDS: [u64; 8] = [0, 1, 2, 3, 4, 5, 6, 7];

/// Gather entry |d| of a per-lane cached table (layout [entry][20 components][lane]) and negate the
/// point in lanes with d < 0: (Y+X, Y-X, Z, 2dT) -> (Y-X, Y+X, Z, -2dT). -2dT = 2p - 2dT is class M.
#[inline(always)]
unsafe fn pick_cached<S: Simd>(tab: *const u64, d: S::V) -> Cached<S> {
    let neg = S::neg_mask(d);
    let off = S::lo(S::load(LANE_IDS.as_ptr()), S::abs(d), S::splat((20 * S::LANES) as u64));
    let g = |j: usize| -> Fe<S> { Fe(core::array::from_fn(|k| S::gather(tab.add((j * 5 + k) * S::LANES), off))) };
    let (yp, ym, z, t) = (g(0), g(1), g(2), g(3));
    Cached { yp: Fe::blend(neg, &yp, &ym), ym: Fe::blend(neg, &ym, &yp), z, t2d: Fe::blend(neg, &t, &fe::neg(&t)) }
}

/// Gather entry |d| of the shared B table and negate where d < 0.
#[inline(always)]
unsafe fn pick_niels<S: Simd>(tab: *const u64, d: S::V) -> Niels<S> {
    let neg = S::neg_mask(d);
    let off = S::lo(S::zero(), S::abs(d), S::splat(BW as u64));
    let g = |j: usize| -> Fe<S> { Fe(core::array::from_fn(|k| S::gather(tab.add(j * 5 + k), off))) };
    let (yp, ym, t) = (g(0), g(1), g(2));
    Niels { yp: Fe::blend(neg, &yp, &ym), ym: Fe::blend(neg, &ym, &yp), t2d: Fe::blend(neg, &t, &fe::neg(&t)) }
}

#[inline(always)]
unsafe fn store_cached<S: Simd>(tab: *mut u64, e: usize, c: &Cached<S>) {
    for (j, v) in [&c.yp, &c.ym, &c.z, &c.t2d].iter().enumerate() {
        for k in 0..5 {
            S::store(tab.add(((e * 20) + j * 5 + k) * S::LANES), v.0[k]);
        }
    }
}

/// per-lane table of 0..16 times the lane's point, cached form, layout [entry][20 components][lane]
#[inline(always)]
unsafe fn build_table<S: Simd>(tp: *mut u64, a: &Ext<S>) {
    let one = Fe::<S>::one();
    store_cached::<S>(tp, 0, &Cached { yp: one, ym: one, z: one, t2d: Fe::zero() });
    let ac = pt::cached(a);
    store_cached::<S>(tp, 1, &ac);
    let mut cur = pt::ext(&pt::dbl(a), true);
    store_cached::<S>(tp, 2, &pt::cached(&cur));
    for e in 3..17 {
        cur = pt::ext(&pt::add_cached(&cur, &ac), true);
        store_cached::<S>(tp, e, &pt::cached(&cur));
    }
}

static B128: OnceLock<[u64; 4]> = OnceLock::new();

#[target_feature(enable = "avx512f,avx512vl,avx512dq,avx512bw,avx512ifma")]
unsafe fn build_b128() -> [u64; 4] {
    use crate::simd::Y;
    let w: [<Y as Simd>::V; 4] = core::array::from_fn(|i| Y::splat(crate::scalar::words(&B_BYTES)[i]));
    let (_, mut q) = pt::decompress::<Y>(&w);
    for _ in 0..128 {
        q = pt::ext(&pt::dbl(&q), false);
    }
    let (enc, _) = pt::compress(&q);
    core::array::from_fn(|j| {
        let mut t = [0u64; 4];
        Y::store(t.as_mut_ptr(), enc[j]);
        t[0]
    })
}

/// encoding of 2^128 B as words
pub fn b128() -> &'static [u64; 4] {
    B128.get_or_init(|| unsafe { build_b128() })
}

#[inline(always)]
unsafe fn swap_ext<S: Simd, const K: u32>(p: &Ext<S>) -> Ext<S> {
    let f = |v: &Fe<S>| -> Fe<S> { Fe(core::array::from_fn(|k| if K == 1 { S::swap1(v.0[k]) } else { S::swap2(v.0[k]) })) };
    Ext { x: f(&p.x), y: f(&p.y), z: f(&p.z), t: f(&p.t) }
}

/// Split path: S::LANES / 4 signatures, each over four lanes (R, A, B, 2^128 B) with half-size
/// scalars: [tau]R + [rho]A + [u0]B + [u1](2^128 B) == O, checked as X == 0 and Y == Z after summing
/// the four lanes (two permute-and-add rounds inside each group of four). Bit j = verdict of p[j].
/// R and A must decompress and not be of small order (lanes 4j, 4j+1), Prep4::ok covers S < L and
/// the canonical y of R; see note.md for why this equals the stock predicate.
#[target_feature(enable = "avx512f,avx512vl,avx512dq,avx512bw,avx512ifma")]
pub unsafe fn verify_h4<S: Simd>(p: &[crate::scalar::Prep4]) -> u8 {
    let nsig = S::LANES / 4;
    debug_assert_eq!(p.len(), nsig);
    let bw = crate::scalar::words(&B_BYTES);
    let b2 = b128();
    let mut ew = [[0u64; 8]; 4];
    let mut dg = [[0i64; 8]; 27];
    let mut flags = 0u8;
    for (j, q) in p.iter().enumerate() {
        for w in 0..4 {
            ew[w][4 * j] = q.r[w];
            ew[w][4 * j + 1] = q.a[w];
            ew[w][4 * j + 2] = bw[w];
            ew[w][4 * j + 3] = b2[w];
        }
        for i in 0..27 {
            for k in 0..4 {
                dg[i][4 * j + k] = q.d[k][i] as i64;
            }
        }
        flags |= (q.ok as u8) << j;
    }
    let e_w: [S::V; 4] = core::array::from_fn(|j| S::load(ew[j].as_ptr()));
    let (ok, pnt) = pt::decompress::<S>(&e_w);
    let small = pt::small_y::<S>(&fe::to_words(&fe::canon(&pnt.y)));
    let good = ok & !small;
    let mut tab = [0u64; 17 * 20 * 8];
    let tp = tab.as_mut_ptr();
    build_table::<S>(tp, &pnt);
    let mut q = Ext::<S>::identity();
    for i in (0..27).rev() {
        if i != 26 {
            for k in 0..5 {
                q = pt::ext(&pt::dbl(&q), k == 4);
            }
        }
        let d = S::load(dg[i].as_ptr() as *const u64);
        q = pt::ext(&pt::add_cached(&q, &pick_cached::<S>(tp, d)), i == 0);
    }
    let q2 = pt::ext(&pt::add_cached(&q, &pt::cached(&swap_ext::<S, 1>(&q))), true);
    let q3 = pt::ext(&pt::add_cached(&q2, &pt::cached(&swap_ext::<S, 2>(&q2))), false);
    let id = fe::is_zero(&q3.x) & fe::eq(&q3.y, &q3.z);
    let mut m = 0u8;
    for j in 0..nsig {
        let b = 4 * j;
        m |= (((id & good) >> b) & (good >> (b + 1)) & 1) << j;
    }
    m & flags
}

/// Verdict mask for S::LANES prepared lanes (exactly S::LANES entries).
#[target_feature(enable = "avx512f,avx512vl,avx512dq,avx512bw,avx512ifma")]
pub unsafe fn verify_vec<S: Simd>(p: &[Prep]) -> u8 {
    debug_assert_eq!(p.len(), S::LANES);
    let n = S::LANES;
    // transpose the inputs: words of A and R, digit rows, S < L mask
    let mut aw = [[0u64; 8]; 4];
    let mut rw = [[0u64; 8]; 4];
    let mut da = [[0i64; 8]; 51];
    let mut db = [[0i64; 8]; 32];
    let mut s_ok = 0u8;
    for (l, q) in p.iter().enumerate() {
        for j in 0..4 {
            aw[j][l] = q.a[j];
            rw[j][l] = q.r[j];
        }
        for i in 0..51 {
            da[i][l] = q.da[i] as i64;
        }
        for i in 0..32 {
            db[i][l] = q.db[i] as i64;
        }
        s_ok |= (q.s_ok as u8) << l;
    }
    let a_w: [S::V; 4] = core::array::from_fn(|j| S::load(aw[j].as_ptr()));
    let r_w: [S::V; 4] = core::array::from_fn(|j| S::load(rw[j].as_ptr()));

    // A: decompress (stock rule), small-order test on its canonical y
    let (a_ok, a) = pt::decompress::<S>(&a_w);
    let a_small = pt::small_y::<S>(&fe::to_words(&fe::canon(&a.y)));

    // per-lane table 0..16 A, cached form
    let mut tab = [0u64; 17 * 20 * 8];
    let tp = tab.as_mut_ptr();
    let _ = n;
    build_table::<S>(tp, &a);

    // joint walk from bit 250 down: digits of -k at multiples of 5, digits of S at multiples of 8
    let bt = btab().as_ptr();
    let mut q = Ext::<S>::identity();
    for pos in (0..=250usize).rev() {
        let add_a = pos % 5 == 0;
        let add_b = pos % 8 == 0;
        if pos != 250 {
            q = pt::ext(&pt::dbl(&q), add_a || add_b);
        }
        if add_a {
            let d = S::load(da[pos / 5].as_ptr() as *const u64);
            q = pt::ext(&pt::add_cached(&q, &pick_cached::<S>(tp, d)), add_b);
        }
        if add_b {
            let d = S::load(db[pos / 8].as_ptr() as *const u64);
            q = pt::ext(&pt::add_niels(&q, &pick_niels::<S>(bt, d)), false);
        }
    }

    let (enc, yw) = pt::compress(&q);
    let eq = S::eq(enc[0], r_w[0]) & S::eq(enc[1], r_w[1]) & S::eq(enc[2], r_w[2]) & S::eq(enc[3], r_w[3]);
    let r_small = pt::small_y::<S>(&yw);
    a_ok & !a_small & s_ok & eq & !r_small & S::FULL
}
