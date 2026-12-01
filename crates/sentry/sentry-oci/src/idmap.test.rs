use super::*;

#[test]
fn two_lines_write_as_text_and_map_their_ids() {
    let map = [IdMap::new(0, 100_000, 65_536), IdMap::new(65_536, 0, 1)];
    assert_eq!(format(&map), "0 100000 65536\n65536 0 1\n");
    assert_eq!(outside(&map, 65_533), Some(165_533));
    assert_eq!(outside(&map, 65_536), Some(0));
    assert_eq!(outside(&map, 65_537), None);
    check_form(&map, "linux.uidMappings").unwrap();
}

#[test]
fn the_kernels_padded_text_reads_back() {
    let text = "         0     100000      65536\n     65536          0          1\n";
    assert_eq!(
        parse(text).unwrap(),
        vec![IdMap::new(0, 100_000, 65_536), IdMap::new(65_536, 0, 1)]
    );
    assert_eq!(parse("0 1\n"), None);
    assert_eq!(parse("0 1 x\n"), None);
    assert_eq!(parse("").unwrap(), vec![]);
}

#[test]
fn the_kernels_refusals_of_form_are_refused_by_name() {
    assert!(check_form(&[], "m").is_err());
    let many = vec![IdMap::new(0, 0, 1); MAX_LINES + 1];
    assert!(check_form(&many, "m").is_err());
    let err = check_form(&[IdMap::new(0, 1000, 0)], "linux.uidMappings").unwrap_err();
    assert!(err.to_string().starts_with("linux.uidMappings"), "{err}");
    assert!(check_form(&[IdMap::new(0, 4_294_967_295, 2)], "m").is_err());
    assert!(check_form(&[IdMap::new(4_294_967_295, 0, 2)], "m").is_err());
    check_form(&[IdMap::new(0, 4_294_967_294, 1)], "m").unwrap();
}

#[test]
fn a_map_must_hold_the_sentrys_id() {
    let small = [IdMap::new(0, 100_000, 1000)];
    let err = check_sentry_id(&small, &small).unwrap_err();
    assert_eq!(
        err.to_string(),
        "the container's user namespace does not map 65533, the id that the sentry runs as in it"
    );
    let full = [IdMap::new(0, 131_072, 65_536)];
    check_sentry_id(&full, &full).unwrap();
}

#[test]
fn the_ping_range_grows_to_hold_the_group() {
    assert_eq!(ping_range(1, 0, 165_533), (165_533, 165_533));
    assert_eq!(ping_range(0, 2_147_483_647, 165_533), (0, 2_147_483_647));
    assert_eq!(ping_range(0, 0, 165_533), (0, 165_533));
    assert_eq!(ping_range(200_000, 300_000, 165_533), (165_533, 300_000));
    assert_eq!(parse_ping_range("1\t0\n"), Some((1, 0)));
    assert_eq!(parse_ping_range("1"), None);
}

#[test]
fn sorted_maps_compare_equal() {
    let a = [IdMap::new(1, 2, 3), IdMap::new(0, 5, 1)];
    let b = [IdMap::new(0, 5, 1), IdMap::new(1, 2, 3)];
    assert_eq!(sorted(&a), sorted(&b));
}
