//! The new arithmetic against other people's: num-bigint for `sol_big_mod_exp` and OpenSSL for secp256r1.
//! Numbers by chance, and those at which such code breaks.

use {
    last_tests::{Chance, hex},
    num_bigint::BigUint,
    openssl::{
        bn::{BigNum, BigNumContext},
        ec::{EcGroup, EcPoint, PointConversionForm},
        nid::Nid,
    },
    solana_syscalls::{
        big_mod_exp::{big_mod_exp, operation_cost},
        secp256r1::{self, Endianness, Point, Scalar},
    },
};

// ---------------------------------------------------------------- sol_big_mod_exp

fn ours(base: &[u8], exponent: &[u8], modulus: &[u8]) -> Option<Vec<u8>> {
    let mut result = vec![0xee; modulus.len()];
    let done = big_mod_exp(base, exponent, modulus, &mut result);
    if !done {
        assert!(result.iter().all(|b| *b == 0xee), "wrote something although it failed");
    }
    done.then_some(result)
}
fn theirs(base: &[u8], exponent: &[u8], modulus: &[u8]) -> Option<Vec<u8>> {
    let m = BigUint::from_bytes_le(modulus);
    if m <= BigUint::from(1u8) || !m.bit(0) {
        return None;
    }
    let value = BigUint::from_bytes_le(base).modpow(&BigUint::from_bytes_le(exponent), &m);
    let mut bytes = value.to_bytes_le();
    bytes.resize(modulus.len(), 0);
    Some(bytes)
}
fn same(base: &[u8], exponent: &[u8], modulus: &[u8]) {
    let (a, b) = (ours(base, exponent, modulus), theirs(base, exponent, modulus));
    assert_eq!(a, b, "base {} exponent {} modulus {}", hex(base), hex(exponent), hex(modulus));
}

/// Bytes of which whole runs are 0 or 255: carries, borrows and estimates of quotients that are too large come from these.
fn uneven(chance: &mut Chance, len: usize) -> Vec<u8> {
    let mut bytes = chance.bytes(len);
    for _ in 0..chance.below(4) {
        let (a, b) = (chance.below(len as u64 + 1) as usize, chance.below(len as u64 + 1) as usize);
        let with = [0, 0xff, 0x80, 1][chance.below(4) as usize];
        bytes[a.min(b)..a.max(b)].fill(with);
    }
    bytes
}

#[test]
fn modexp_vectors_of_the_text() {
    let bytes = |x: &str| (0..x.len() / 2).map(|i| u8::from_str_radix(&x[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<u8>>();
    let base = bytes("0300000000000000000000000000000000000000000000000000000000000000");
    let exponent = bytes("2efcfffffeffffffffffffffffffffffffffffffffffffffffffffffffffffff");
    let modulus = bytes("2ffcfffffeffffffffffffffffffffffffffffffffffffffffffffffffffffff");
    let mut one = vec![0; 32];
    one[0] = 1;
    assert_eq!(ours(&base, &exponent, &modulus), Some(one));
    assert_eq!(ours(&[], &[], &[3]), Some(vec![1]));
    assert_eq!(ours(&[], &[], &[1]), None);
    assert_eq!(ours(&bytes("00e1f505"), &[1], &bytes("b315")), Some(bytes("5d11")));
    for modulus in [&[][..], &[0], &[1], &[2], &[254], &[0; 512], &[1, 0, 0, 0, 0, 0, 0, 0, 0], &[0, 1], &[0, 0, 0, 0, 0, 0, 0, 0, 1]] {
        assert_eq!(ours(&[5], &[7], modulus), None, "{modulus:?}");
    }
    // padding of the output, and zeros at the end of the inputs
    assert_eq!(ours(&[2, 0, 0], &[10, 0], &[255, 255, 0, 0, 0, 0, 0, 0, 0, 0]), Some(vec![0, 4, 0, 0, 0, 0, 0, 0, 0, 0]));
}

#[test]
fn modexp_small_numbers_all() {
    for m in 0u32..=40 {
        for b in 0u32..=45 {
            for e in 0u32..=20 {
                same(&b.to_le_bytes(), &e.to_le_bytes(), &m.to_le_bytes());
            }
        }
    }
}

#[test]
fn modexp_every_length_of_the_modulus() {
    let chance = &mut Chance::new(1);
    for len in 1..=512 {
        for _ in 0..3 {
            let mut modulus = uneven(chance, len);
            modulus[0] |= 1;
            let base = { let n = chance.below(513) as usize; uneven(chance, n) };
            same(&base, &[1], &modulus);
            same(&base, &chance.bytes(3), &modulus);
            same(&base, &chance.bytes(5), &modulus);
        }
    }
}

#[test]
fn modexp_every_length_of_the_exponent() {
    let chance = &mut Chance::new(2);
    for len in 0..=512 {
        let n = 1 + chance.below(24) as usize;
        let mut modulus = uneven(chance, n);
        modulus[0] |= 1;
        let base = { let n = chance.below(40) as usize; uneven(chance, n) };
        let exponent = uneven(chance, len);
        same(&base, &exponent, &modulus);
    }
}

#[test]
fn modexp_reductions_with_hard_quotients() {
    // exponent 1: nothing but the division, with highest words that make the estimate of a quotient too large
    let chance = &mut Chance::new(3);
    let edge = [0u64, 1, 2, u64::MAX, u64::MAX - 1, 1 << 63, (1 << 63) - 1, (1 << 63) + 1, 1 << 32, u64::MAX << 32];
    for _ in 0..200_000 {
        let word = |chance: &mut Chance| if chance.below(4) == 0 { chance.next() } else { edge[chance.below(edge.len() as u64) as usize] };
        let (n, d) = (1 + chance.below(5) as usize, chance.below(10) as usize);
        let mut modulus: Vec<u64> = (0..n).map(|_| word(chance)).collect();
        modulus[0] |= 1;
        let base: Vec<u64> = (0..d).map(|_| word(chance)).collect();
        let bytes = |x: &[u64]| x.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        same(&bytes(&base), &[1], &bytes(&modulus));
    }
}

#[test]
fn modexp_by_chance() {
    let chance = &mut Chance::new(4);
    for _ in 0..20_000 {
        let n = 1 + chance.below(70) as usize;
        let mut modulus = uneven(chance, n);
        if chance.below(20) != 0 {
            modulus[0] |= 1;
        }
        let base = { let n = chance.below(100) as usize; uneven(chance, n) };
        let exponent = { let n = chance.below(20) as usize; uneven(chance, n) };
        same(&base, &exponent, &modulus);
    }
}

#[test]
fn modexp_largest() {
    let chance = &mut Chance::new(5);
    let full = vec![0xff; 512];
    same(&full, &full, &full);
    let mut modulus = vec![0; 512];
    modulus[0] = 1;
    modulus[511] = 0x80;
    same(&full, &full, &modulus);
    for _ in 0..3 {
        let mut modulus = chance.bytes(512);
        modulus[0] |= 1;
        same(&chance.bytes(512), &chance.bytes(512), &modulus);
    }
}

/// The price, word for word as in the text, with numbers that cannot overflow.
fn price(base_len: u64, modulus_len: u64, exponent: &[u8]) -> u64 {
    let ceil = |a: BigUint, b: u32| (a + (b - 1)) / b;
    let words = ceil(BigUint::from(base_len.max(modulus_len)), 8);
    let complexity = &words * &words + 22u32;
    let value = BigUint::from_bytes_le(exponent);
    let cost = if value == BigUint::from(1u8) {
        ceil(complexity, 15)
    } else {
        let adjusted = if exponent.len() <= 32 {
            value.bits().saturating_sub(1)
        } else {
            // the 32 most significant bytes of the fixed-width number
            let high = value >> (8 * (exponent.len() - 32));
            8 * (exponent.len() as u64 - 32) + high.bits().saturating_sub(1)
        };
        let multiplications = 12u64 + 80 * (adjusted / 64 + 1);
        ceil(complexity * multiplications, 4)
    };
    cost.try_into().unwrap()
}

#[test]
fn modexp_price() {
    // the example of the text, without the 50 that are always paid
    assert_eq!(operation_cost(256, 256, &[1, 0, 1]), Some(24_108 - 50));
    let chance = &mut Chance::new(6);
    for len in 0..=512usize {
        for kind in 0..8 {
            let mut exponent = vec![0; len];
            match kind {
                0 => {}
                1 => exponent.iter_mut().take(1).for_each(|b| *b = 1),
                2 => exponent.iter_mut().take(1).for_each(|b| *b = 2),
                3 => exponent.iter_mut().last().into_iter().for_each(|b| *b = 1),
                4 => exponent.iter_mut().last().into_iter().for_each(|b| *b = 0x80),
                5 => exponent = uneven(chance, len),
                6 if len > 32 => exponent[len - 32] = 1,
                7 if len > 32 => exponent[len - 33] = 0xff,
                _ => exponent = chance.bytes(len),
            }
            let (a, b) = (chance.below(513), chance.below(513));
            assert_eq!(operation_cost(a, b, &exponent), Some(price(a, b, &exponent)), "{a} {b} {}", hex(&exponent));
        }
    }
    for at in 0..256 {
        let mut exponent = [0; 32];
        exponent[at / 8] = 1 << (at % 8);
        assert_eq!(operation_cost(8, 0, &exponent), Some(price(8, 0, &exponent)), "bit {at}");
    }
    // not reachable through the syscall, whose lengths are limited
    assert_eq!(operation_cost(u64::MAX, 0, &[1, 0, 1]), None);
    assert_eq!(operation_cost(1 << 34, 0, &[0xff; 512]), None);
}

// ---------------------------------------------------------------- secp256r1

struct OpenSsl {
    group: EcGroup,
    ctx: BigNumContext,
}
impl OpenSsl {
    fn new() -> Self {
        Self { group: EcGroup::from_curve_name(Nid::X9_62_PRIME256V1).unwrap(), ctx: BigNumContext::new().unwrap() }
    }
    fn p(&mut self) -> BigUint {
        let (mut p, mut a, mut b) = (BigNum::new().unwrap(), BigNum::new().unwrap(), BigNum::new().unwrap());
        self.group.components_gfp(&mut p, &mut a, &mut b, &mut self.ctx).unwrap();
        BigUint::from_bytes_be(&p.to_vec())
    }
    fn n(&mut self) -> BigUint {
        let mut n = BigNum::new().unwrap();
        self.group.order(&mut n, &mut self.ctx).unwrap();
        BigUint::from_bytes_be(&n.to_vec())
    }
    /// None: not on the curve
    fn point(&mut self, bytes: &Point) -> Option<EcPoint> {
        if *bytes == [0; 64] {
            return Some(EcPoint::new(&self.group).unwrap());
        }
        EcPoint::from_bytes(&self.group, &[&[4], &bytes[..]].concat(), &mut self.ctx).ok()
    }
    fn bytes(&mut self, point: &EcPoint) -> Point {
        if point.is_infinity(&self.group) {
            return [0; 64];
        }
        point.to_bytes(&self.group, PointConversionForm::UNCOMPRESSED, &mut self.ctx).unwrap()[1..].try_into().unwrap()
    }
    fn add(&mut self, a: &EcPoint, b: &EcPoint) -> EcPoint {
        let mut sum = EcPoint::new(&self.group).unwrap();
        sum.add(&self.group, a, b, &mut self.ctx).unwrap();
        sum
    }
    fn mul(&mut self, point: &EcPoint, scalar: &Scalar) -> EcPoint {
        let mut product = EcPoint::new(&self.group).unwrap();
        product.mul2(&self.group, point, &BigNum::from_slice(scalar).unwrap(), &mut self.ctx).unwrap();
        product
    }
    fn generator(&mut self, scalar: &Scalar) -> EcPoint {
        let mut product = EcPoint::new(&self.group).unwrap();
        product.mul_generator2(&self.group, &BigNum::from_slice(scalar).unwrap(), &mut self.ctx).unwrap();
        product
    }
}
/// 32 bytes, most significant first
fn wide(x: &BigUint) -> [u8; 32] {
    let bytes = x.to_bytes_be();
    let mut out = [0; 32];
    out[32 - bytes.len()..].copy_from_slice(&bytes);
    out
}
/// the same numbers in the other order of bytes
fn flip<const N: usize>(mut x: [u8; N]) -> [u8; N] {
    let at = N % 32;
    x[at..].chunks_mut(32).for_each(|c| c.reverse());
    x
}
fn both<T: std::fmt::Debug + PartialEq, const N: usize>(big: Option<[u8; N]>, little: Option<[u8; N]>, what: T) -> Option<[u8; N]> {
    assert_eq!(big.map(flip), little, "the two orders of bytes differ: {what:?}");
    big
}
fn add(a: &Point, b: &Point) -> Option<Point> {
    both(secp256r1::add(a, b, Endianness::Big), secp256r1::add(&flip(*a), &flip(*b), Endianness::Little), (a, b))
}
fn subtract(a: &Point, b: &Point) -> Option<Point> {
    both(secp256r1::subtract(a, b, Endianness::Big), secp256r1::subtract(&flip(*a), &flip(*b), Endianness::Little), (a, b))
}
fn multiply(s: &Scalar, a: &Point) -> Option<Point> {
    both(secp256r1::multiply(s, a, Endianness::Big), secp256r1::multiply(&flip(*s), &flip(*a), Endianness::Little), (s, a))
}
fn msm(s: &[Scalar], p: &[Point]) -> Option<Point> {
    let (fs, fp): (Vec<_>, Vec<_>) = (s.iter().map(|s| flip(*s)).collect(), p.iter().map(|p| flip(*p)).collect());
    both(secp256r1::multiscalar_multiply(s, p, Endianness::Big), secp256r1::multiscalar_multiply(&fs, &fp, Endianness::Little), s.len())
}
fn decompress(x: &[u8; 33]) -> Option<Point> {
    both(secp256r1::decompress(x, Endianness::Big), secp256r1::decompress(&flip(*x), Endianness::Little), x)
}
fn validate(x: &Point) -> bool {
    let valid = secp256r1::validate(x, Endianness::Big);
    assert_eq!(valid, secp256r1::validate(&flip(*x), Endianness::Little));
    valid
}

/// Scalars at which digits, carries and the group order matter
fn scalars(n: &BigUint, chance: &mut Chance) -> Vec<Scalar> {
    let mut all: Vec<BigUint> = (0u32..40).map(BigUint::from).collect();
    all.extend((1u32..40).map(|i| n - i));
    for i in 0..256u32 {
        let power = BigUint::from(1u8) << i;
        all.extend([&power - 1u32, power.clone(), &power + 1u32]);
    }
    all.push(BigUint::from_bytes_be(&[0x55; 32]));
    all.push(BigUint::from_bytes_be(&[0x77; 32]));
    all.push(BigUint::from_bytes_be(&[0xee; 32]));
    all.push(BigUint::from_bytes_be(&[0xf0; 32]));
    all.extend([n / 2u32, n / 2u32 + 1u32]);
    all.extend((0..300).map(|_| BigUint::from_bytes_be(&chance.bytes(32)) % n));
    all.into_iter().filter(|x| x < n).map(|x| wide(&x)).collect()
}

#[test]
fn p256_known_points() {
    let g: Point = [
        "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296", // x and y of the generator, SP 800-186
        "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
    ]
    .concat()
    .as_bytes()
    .chunks(2)
    .map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap())
    .collect::<Vec<u8>>()
    .try_into()
    .unwrap();
    assert!(validate(&g));
    let ssl = &mut OpenSsl::new();
    let one = wide(&BigUint::from(1u8));
    let point = ssl.generator(&one);
    assert_eq!(ssl.bytes(&point), g);
    assert_eq!(multiply(&one, &g), Some(g));
    let n = ssl.n();
    // (n - 1) G = -G, n G does not exist as a scalar, 0 G is the identity
    let minus = multiply(&wide(&(&n - 1u32)), &g).unwrap();
    assert_eq!(minus[..32], g[..32]);
    assert_eq!(add(&g, &minus), Some([0; 64]));
    assert_eq!(multiply(&wide(&n), &g), None);
    assert_eq!(multiply(&[0; 32], &g), Some([0; 64]));
}

#[test]
fn p256_multiply() {
    let ssl = &mut OpenSsl::new();
    let chance = &mut Chance::new(10);
    let n = ssl.n();
    let list = scalars(&n, chance);
    let mut point = ssl.generator(&wide(&BigUint::from(1u8)));
    for s in &list {
        let bytes = ssl.bytes(&point);
        let want = ssl.mul(&point, s);
        assert_eq!(multiply(s, &bytes), Some(ssl.bytes(&want)), "{} times {}", hex(s), hex(&bytes));
        // the next point
        point = ssl.generator(&wide(&(BigUint::from_bytes_be(&chance.bytes(32)) % &n)));
    }
    for s in &list {
        assert_eq!(multiply(s, &[0; 64]), Some([0; 64]), "the identity stays the identity");
    }
    // out of range
    for i in 0u32..50 {
        assert_eq!(multiply(&wide(&(&n + i)), &[0; 64]), None, "checked with the identity, too");
    }
    assert_eq!(multiply(&[0xff; 32], &[0; 64]), None);
}

#[test]
fn p256_add_and_subtract() {
    let ssl = &mut OpenSsl::new();
    let chance = &mut Chance::new(11);
    let n = ssl.n();
    // small multiples of the generator, their negatives and the identity, in all pairs: every special case of an addition is there
    let small: Vec<Point> = (0u32..14)
        .chain([0])
        .map(BigUint::from)
        .chain((1u32..14).map(|i| &n - i))
        .map(|s| {
            let point = ssl.generator(&wide(&s));
            ssl.bytes(&point)
        })
        .collect();
    let mut pairs: Vec<(Point, Point)> = small.iter().flat_map(|a| small.iter().map(|b| (*a, *b))).collect();
    for _ in 0..300 {
        let mut one = || {
            let point = ssl.generator(&wide(&(BigUint::from_bytes_be(&chance.bytes(32)) % &n)));
            ssl.bytes(&point)
        };
        pairs.push((one(), one()));
    }
    for (a, b) in pairs {
        let (p, q) = (ssl.point(&a).unwrap(), ssl.point(&b).unwrap());
        let sum = ssl.add(&p, &q);
        assert_eq!(add(&a, &b), Some(ssl.bytes(&sum)), "{} + {}", hex(&a), hex(&b));
        let mut minus = q.to_owned(&ssl.group).unwrap();
        minus.invert2(&ssl.group, &mut ssl.ctx).unwrap();
        let difference = ssl.add(&p, &minus);
        assert_eq!(subtract(&a, &b), Some(ssl.bytes(&difference)), "{} - {}", hex(&a), hex(&b));
    }
}

#[test]
fn p256_validate_and_decompress() {
    let ssl = &mut OpenSsl::new();
    let chance = &mut Chance::new(12);
    let (p, n) = (ssl.p(), ssl.n());
    let (mut with_root, mut without) = (0, 0);
    let mut xs: Vec<BigUint> = (0u32..200).map(BigUint::from).collect();
    xs.extend((1u32..200).map(|i| &p - i));
    xs.extend((0..600).map(|_| BigUint::from_bytes_be(&chance.bytes(32)) % &p));
    for x in &xs {
        let x = wide(x);
        for prefix in [2, 3] {
            let compressed: [u8; 33] = [&[prefix], &x[..]].concat().try_into().unwrap();
            let want = EcPoint::from_bytes(&ssl.group, &compressed, &mut ssl.ctx).ok().map(|point| ssl.bytes(&point));
            let got = decompress(&compressed);
            assert_eq!(got, want, "{}", hex(&compressed));
            let Some(mut point) = got else {
                without += 1;
                continue;
            };
            with_root += 1;
            assert_eq!(point[63] & 1, prefix & 1);
            assert!(validate(&point));
            // one bit off, and y + p where that fits into 32 bytes
            let y = BigUint::from_bytes_be(&point[32..]);
            if (&y + &p).bits() <= 256 {
                let mut large = point;
                large[32..].copy_from_slice(&wide(&(&y + &p)));
                assert!(!validate(&large));
            }
            point[chance.below(64) as usize] ^= 1 << chance.below(8);
            assert_eq!(validate(&point), ssl.point(&point).is_some(), "{}", hex(&point));
        }
    }
    assert!(with_root > 800 && without > 800, "{with_root} {without}");
    // x from p on, also where x - p would have a point
    for x in (0u32..400).map(|i| &p + i).filter(|x| x.bits() <= 256) {
        for prefix in [2, 3] {
            assert_eq!(decompress(&[&[prefix], &wide(&x)[..]].concat().try_into().unwrap()), None);
        }
        let small = wide(&(&x - &p));
        if let Some(point) = decompress(&[&[2], &small[..]].concat().try_into().unwrap()) {
            let mut large = point;
            large[..32].copy_from_slice(&wide(&x));
            assert!(validate(&point) && !validate(&large));
        }
    }
    // y from p on: points with a y of almost nothing, roots of x^3 - 3 x + b - y^2
    for (x, y) in [
        ("d7325d7646cd60d80a92738ceb345f844cffaf35841022cab176f692de8de1d7", 5u32),
        ("9b21c2de1da31d68731dbdaf97d7ab3f979131e28e3dc5b2077d5a7187914a78", 6),
        ("b2ed6eacbc9f7da8564d94b7e4df51fccffa296dc6693e4fd7acceaed56ac453", 7),
        ("6655861894c5d2f49bf3dbc1b3b175009530f4300e73f9d1a16c4effb44956f6", 11),
    ] {
        let x = wide(&BigUint::parse_bytes(x.as_bytes(), 16).unwrap());
        let point = |y: BigUint| -> Point { [x, wide(&y)].concat().try_into().unwrap() };
        assert!(validate(&point(y.into())) && validate(&point(&p - y)));
        assert!(!validate(&point(&p + y)));
    }
    // every other first byte
    let point = ssl.generator(&wide(&(&n - 5u32)));
    let x: [u8; 32] = ssl.bytes(&point)[..32].try_into().unwrap();
    for prefix in 0..=255u8 {
        let compressed = [&[prefix], &x[..]].concat().try_into().unwrap();
        assert_eq!(decompress(&compressed).is_some(), matches!(prefix, 2 | 3), "{prefix}");
    }
    assert!(validate(&[0; 64]));
    let mut almost = [0; 64];
    almost[63] = 1;
    assert!(!validate(&almost));
    assert!(!validate(&[0xff; 64]));
}

#[test]
fn p256_multiscalar() {
    let ssl = &mut OpenSsl::new();
    let chance = &mut Chance::new(13);
    let n = ssl.n();
    assert_eq!(msm(&[], &[]), Some([0; 64]));
    for (round, len) in [1, 2, 3, 4, 5, 8, 16, 31, 64, 200, 367, 512, 2, 2, 2, 3, 3, 3, 4, 4].into_iter().enumerate() {
        let (mut ss, mut ps, mut want) = (vec![], vec![], EcPoint::new(&ssl.group).unwrap());
        for i in 0..len {
            // from the twelfth round on few different points and scalars: equal and opposite terms meet
            let few = round >= 12;
            let s = if few { BigUint::from(chance.below(3)) } else { BigUint::from_bytes_be(&chance.bytes(32)) % &n };
            let s = if few && chance.below(2) == 0 { &n - 1u32 - s } else { s };
            let k = if few || i % 7 == 3 { BigUint::from(chance.below(3)) } else { BigUint::from_bytes_be(&chance.bytes(32)) % &n };
            let (s, point) = (wide(&s), ssl.generator(&wide(&k)));
            let term = ssl.mul(&point, &s);
            want = ssl.add(&want, &term);
            ss.push(s);
            ps.push(ssl.bytes(&point));
        }
        assert_eq!(msm(&ss, &ps), Some(ssl.bytes(&want)), "{len} points");
        // one bad term anywhere
        let at = chance.below(len) as usize;
        let mut bad = ss.clone();
        bad[at] = wide(&n);
        assert_eq!(msm(&bad, &ps), None);
        let mut bad = ps.clone();
        bad[at] = [0; 64];
        bad[at][chance.below(64) as usize] = 1;
        assert_eq!(msm(&ss, &bad), None);
    }
    // P - P as a sum, and the same point many times
    let point = ssl.generator(&wide(&BigUint::from(77u32)));
    let p = ssl.bytes(&point);
    assert_eq!(msm(&[wide(&BigUint::from(5u32)), wide(&(&n - 5u32))], &[p, p]), Some([0; 64]));
    assert_eq!(msm(&vec![wide(&BigUint::from(1u32)); 300], &vec![p; 300]), multiply(&wide(&BigUint::from(300u32)), &p));
}
