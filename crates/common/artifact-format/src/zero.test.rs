use super::is_zero;

#[test]
fn one_byte_that_is_not_zero_is_found_wherever_it_is() {
    assert!(is_zero(&[]));
    for size in [1usize, 512, 4096, 65_536, 65_537, 131_077] {
        let mut bytes = vec![0u8; size];
        assert!(is_zero(&bytes), "{size} zeros");
        for at in [0, size / 2, size - 1] {
            bytes[at] = 1;
            assert!(!is_zero(&bytes), "{size} bytes, one at {at}");
            bytes[at] = 0;
        }
    }
}
