use std::io::Read;

use super::*;

#[test]
fn entropy_is_64_lowercase_hex_digits() {
    let text = "00ff".repeat(16);
    let bytes = parse(&text).unwrap();
    assert_eq!(bytes[0], 0x00);
    assert_eq!(bytes[1], 0xff);
    for refused in [
        "00FF".repeat(16),
        "0".repeat(63),
        "0".repeat(65),
        "zz".repeat(32),
    ] {
        let error = parse(&refused).unwrap_err();
        assert_eq!(
            error.code,
            agentrun_guest_wire::AgentErrorCode::InvalidRequest
        );
    }
}

#[test]
fn the_bytes_are_written_whole_to_the_device() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let bytes = [7u8; 32];
    mix(file.path(), &bytes).unwrap();
    let mut written = Vec::new();
    std::fs::File::open(file.path())
        .unwrap()
        .read_to_end(&mut written)
        .unwrap();
    assert_eq!(written, bytes);
}
