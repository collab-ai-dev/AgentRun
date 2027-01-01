use super::*;

const IMAGE: u64 = 16 * 4096;

fn body(regions: &[(u64, u64, u64)]) -> Vec<u8> {
    let list: Vec<String> = regions
        .iter()
        .map(|(host, size, offset)| {
            format!(r#"{{"base_host_virt_addr":{host},"size":{size},"offset":{offset}}}"#)
        })
        .collect();
    format!("[{}]", list.join(",")).into_bytes()
}

fn two() -> Regions {
    // The image's second half sits at a lower host address than its first.
    Regions::parse(
        &body(&[(0x10_0000, 8 * 4096, 0), (0x8_0000, 8 * 4096, 8 * 4096)]),
        IMAGE,
    )
    .unwrap()
}

#[test]
fn addresses_translate_both_ways() {
    let r = two();
    assert_eq!(r.regions()[0].host, 0x8_0000);
    assert_eq!(r.page_at(0x10_0000), Some(0));
    assert_eq!(r.page_at(0x10_0fff), Some(0));
    assert_eq!(r.page_at(0x8_1000), Some(9));
    assert_eq!(r.page_at(0x9_0000), None);
    assert_eq!(r.host_of(9), Some(0x8_1000));
    assert_eq!(r.host_of(16), None);
    assert_eq!(r.region_pages(3), Some(0..8));
    assert_eq!(r.region_pages(9), Some(8..16));
    assert_eq!(r.region_pages(16), None);
}

#[test]
fn a_removal_is_rounded_inward_per_region() {
    let r = two();
    assert_eq!(r.whole_pages(0x10_0800, 0x10_3000), vec![1..3]);
    assert_eq!(
        r.whole_pages(0x10_0800, 0x10_1000),
        Vec::<Range<u64>>::new()
    );
    // A range over both regions in host space.
    assert_eq!(r.whole_pages(0x8_7000, 0x10_1000), vec![15..16, 0..1]);
}

#[test]
fn each_page_size_field_is_in_bytes() {
    let parsed = |fields: &str| {
        let region = r#""base_host_virt_addr":4096,"size":65536,"offset":0"#;
        Regions::parse(format!("[{{{region}{fields}}}]").as_bytes(), IMAGE)
    };
    for ours in [
        "",
        r#","page_size_kib":4096"#,
        r#","page_size":4096"#,
        r#","page_size":4096,"page_size_kib":4096"#,
    ] {
        assert!(parsed(ours).is_ok(), "{ours}");
    }
    for other in [
        r#","page_size_kib":4"#,
        r#","page_size":2097152"#,
        r#","page_size":4096,"page_size_kib":4"#,
        r#","page_size":2097152,"page_size_kib":4096"#,
    ] {
        assert!(parsed(other).is_err(), "{other}");
    }
}

#[test]
fn bad_handshakes_are_refused() {
    for bad in [
        body(&[]),
        body(&[(4096, IMAGE - 4096, 0)]),
        body(&[(4096, IMAGE, 1)]),
        body(&[(4097, IMAGE, 0)]),
        body(&[(4096, 0, 0), (8192, IMAGE, 0)]),
        body(&[(0x10_0000, 8 * 4096, 0), (0x10_1000, 8 * 4096, 8 * 4096)]),
        body(&[(0x10_0000, 8 * 4096, 0), (0x20_0000, 8 * 4096, 4096)]),
        body(&[(u64::MAX - 4095, IMAGE, 0)]),
        b"{}".to_vec(),
        br#"[{"base_host_virt_addr":4096,"size":65536,"offset":0,"extra":1}]"#.to_vec(),
    ] {
        assert!(
            Regions::parse(&bad, IMAGE).is_err(),
            "{}",
            String::from_utf8_lossy(&bad)
        );
    }
    let many: Vec<(u64, u64, u64)> = (0..257).map(|i| (i * 8192, 4096, i * 4096)).collect();
    assert!(Regions::parse(&body(&many), 257 * 4096).is_err());
}
