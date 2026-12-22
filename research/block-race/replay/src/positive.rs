// Borrowing an unchanged amount mutably still marks the account as touched.
// Defer both zero-transfer forms to the original loader before guest selection.
fn positive_transfer(n: u16, data: &[u8]) -> Option<(u16, u16)> {
    let positions = match (n, data.len(), data.first()) {
        (3, 9, Some(3)) => (1, 2),
        (4, 10, Some(12)) => (2, 3),
        _ => return None,
    };
    let value = u64::from_le_bytes(data[1..9].try_into().unwrap());
    (value != 0).then_some(positions)
}

#[cfg(test)]
mod tests115 {
    use super::positive_transfer;

    fn check(n: u16, tag: u8, expected: (u16, u16)) {
        for amount in [0u64, 1, u64::MAX] {
            let mut data = vec![tag];
            data.extend_from_slice(&amount.to_le_bytes());
            if tag == 12 {
                // A nonzero mint-decimals byte cannot make amount zero positive.
                data.push(9);
            }
            assert_eq!(positive_transfer(n, &data), (amount > 0).then_some(expected));
            for i in 0..data.len() {
                assert_eq!(positive_transfer(n, &data[..i]), None);
            }
            for bad in [0, n - 1, n + 1, u16::MAX] {
                assert_eq!(positive_transfer(bad, &data), None);
            }
            let mut malformed = data.clone();
            malformed[0] = if tag == 12 { 3 } else { 12 };
            assert_eq!(positive_transfer(n, &malformed), None);
            data.push(0);
            assert_eq!(positive_transfer(n, &data), None);
        }
    }

    #[test]
    fn ordinary_zero_and_boundaries() {
        check(3, 3, (1, 2));
    }

    #[test]
    fn checked_zero_and_boundaries() {
        check(4, 12, (2, 3));
    }
}

