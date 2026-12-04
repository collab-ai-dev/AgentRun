use super::{NodeClass, RestoreFormat, StateFamily, Virt};

#[test]
fn a_node_class_round_trips() {
    let class = NodeClass {
        restore_format: RestoreFormat::new(
            "fc-async",
            "linux-6.1",
            &StateFamily::Versioned { major: 14 },
            0,
            Some(Virt::Hardware),
        )
        .unwrap(),
        cpu_template: "T2S".into(),
    };
    let bytes = class.encode();
    assert_eq!(
        std::str::from_utf8(&bytes).unwrap(),
        "{\"restore_format\":{\"family\":\"fc-async\\u001flinux-6.1\\u001fv14\",\"revision\":0,\"virt\":\"hardware\"},\"cpu_template\":\"T2S\"}"
    );
    assert_eq!(NodeClass::decode(&bytes).unwrap(), class);
}

#[test]
fn a_build_has_revision_zero_and_families_compare_by_value() {
    let build = StateFamily::Build { id: "55".into() };
    assert!(RestoreFormat::new("ch", "linux-6.1-pvm", &build, 1, None).is_err());
    let saved = RestoreFormat::new(
        "fc",
        "linux-6.1",
        &StateFamily::Versioned { major: 14 },
        0,
        None,
    )
    .unwrap();
    let newer = RestoreFormat::new(
        "fc",
        "linux-6.1",
        &StateFamily::Versioned { major: 14 },
        2,
        None,
    )
    .unwrap();
    assert!(newer.reads(&saved));
    assert!(!saved.reads(&newer));
    assert!(RestoreFormat::from_parts("a\u{1f}b".into(), 0, None).is_err());
    assert!(RestoreFormat::from_parts("a\u{1f}b\u{1f}v01".into(), 0, None).is_err());
}
