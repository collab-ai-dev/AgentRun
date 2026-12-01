use super::*;

#[test]
fn the_extremes_round_trip() {
    for value in [0u128, 1, 35, 36, u128::MAX] {
        let text = encode_u128(value);
        assert_eq!(decode_u128(&text), Some(value));
    }
    assert_eq!(&encode_u128(0), b"0000000000000000000000000");
    assert_eq!(&encode_u128(35), b"000000000000000000000000z");
}

#[test]
fn a_value_past_128_bits_is_refused() {
    // 2^128 in base36.
    assert_eq!(decode_u128(b"f5lxx1zz5pnorynqglhzmsp34"), None);
    assert_eq!(decode_u128(b"f5lxx1zz5pnorynqglhzmsp33"), Some(u128::MAX));
}

#[test]
fn text_order_is_numeric_order() {
    let mut values = [7u128, 1 << 100, 36, 0, u128::MAX, 1 << 64];
    let mut texts: Vec<_> = values.iter().map(|v| encode_u128(*v)).collect();
    values.sort_unstable();
    texts.sort_unstable();
    let decoded: Vec<_> = texts.iter().map(|t| decode_u128(t).unwrap()).collect();
    assert_eq!(decoded, values);
}
