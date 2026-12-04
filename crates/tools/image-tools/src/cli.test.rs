use super::{compression, missing, parse_direct, parse_size};

#[test]
fn sizes_take_binary_units() {
    assert_eq!(parse_size("4096").unwrap(), 4096);
    assert_eq!(parse_size("10G").unwrap(), 10 << 30);
    assert_eq!(parse_size("10GiB").unwrap(), 10 << 30);
    assert_eq!(parse_size("512M").unwrap(), 512 << 20);
    assert_eq!(parse_size("2t").unwrap(), 2 << 40);
    assert_eq!(parse_size("64KB").unwrap(), 64 << 10);
    for bad in ["", "G", "1.5G", "10X", "-1", "99999999999999999999T"] {
        assert!(parse_size(bad).is_err(), "{bad}");
    }
}

#[test]
fn options_parse_through_the_builder() {
    let direct = parse_direct(&["/workspace:1000:1000:755".to_owned()]).unwrap();
    assert_eq!(direct[0].owner, Some((1000, 1000, 0o755)));
    assert!(parse_direct(&["relative".to_owned()]).is_err());
    assert!(compression("lz4", 16).is_ok());
    assert!(compression("zstd:3", 16).is_ok());
    assert!(compression("zstd:23", 16).is_err());
    assert!(missing("--size").to_string().contains("--size"));
}
