use super::*;

#[test]
fn decimals_have_one_spelling() {
    for (value, text) in [
        (0i64, "0"),
        (7, "7"),
        (-7, "-7"),
        (1_767_225_600, "1767225600"),
        (i64::MAX, "9223372036854775807"),
        (i64::MIN, "-9223372036854775808"),
    ] {
        assert_eq!(Decimal::new(value).as_bytes(), text.as_bytes());
    }
}

#[test]
fn decimal_parsing_refuses_every_other_spelling() {
    assert_eq!(parse_decimal(b"0"), Some(0));
    assert_eq!(parse_decimal(b"1767225600"), Some(1_767_225_600));
    assert_eq!(parse_decimal(b"9223372036854775807"), Some(i64::MAX));
    for text in [
        &b""[..],
        b"01",
        b"00",
        b"+1",
        b"-1",
        b" 1",
        b"1 ",
        b"1.0",
        b"1e3",
        b"9223372036854775808",
    ] {
        assert_eq!(
            parse_decimal(text),
            None,
            "{}",
            String::from_utf8_lossy(text)
        );
    }
}

#[test]
fn thirty_two_bytes_round_trip_through_their_one_spelling() {
    let bytes: [u8; 32] = std::array::from_fn(|i| (i * 37 + 11) as u8);
    let text = encode_32(&bytes);
    assert_eq!(text.len(), B64U_32_LEN);
    assert_eq!(decode_32(&text), Some(bytes));
}

#[test]
fn decoding_refuses_padding_other_alphabets_and_stray_bits() {
    let text = encode_32(&[0xffu8; 32]);
    assert_eq!(text[..42], [b'_'; 42]);
    assert_eq!(text[42], b'8');
    // Padding, the standard alphabet, a wrong length.
    let mut padded = text.to_vec();
    padded.push(b'=');
    assert_eq!(decode_32(&padded), None);
    let standard: Vec<u8> = text
        .iter()
        .map(|&c| if c == b'_' { b'/' } else { c })
        .collect();
    assert_eq!(decode_32(&standard), None);
    assert_eq!(decode_32(&text[..42]), None);
    // The last character carries two bits that must be zero: `8` is 111100, `9` is 111101.
    let mut stray = text;
    stray[42] = b'9';
    assert_eq!(decode_32(&stray), None);
}
