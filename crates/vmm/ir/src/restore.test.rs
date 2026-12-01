use super::*;

fn linux(major: u32, minor: u32) -> KvmAbiClass {
    KvmAbiClass::Linux {
        major,
        minor,
        pvm: false,
    }
}

#[test]
fn a_kvm_abi_class_has_one_spelling() {
    for text in ["none", "linux-6.8", "linux-6.12-pvm", "linux-10.0"] {
        assert_eq!(KvmAbiClass::parse(text).unwrap().to_string(), text);
    }
    for bad in [
        "",
        "linux",
        "linux-6",
        "linux-06.8",
        "linux-6.8-kvm",
        "Linux-6.8",
        "linux-+6.8",
        "linux-6.8.1",
    ] {
        assert!(KvmAbiClass::parse(bad).is_err(), "{bad}");
    }
    assert_eq!(KvmAbiClass::None.virt(), None);
    assert_eq!(linux(6, 8).virt(), Some(Virt::Hardware));
}

#[test]
fn a_firecracker_key_projects_its_tag_class_and_state() {
    let key = RestoreFormatKey::firecracker(IoEngine::Async, linux(6, 8), 14, 0).unwrap();
    assert_eq!(key.layout_tag(), "fc-v1/async");
    assert_eq!(
        key.projected().family(),
        "fc-v1/async\u{1f}linux-6.8\u{1f}v14"
    );
    assert_eq!(key.projected().revision(), 0);
    assert_eq!(key.projected().virt(), Some(Virt::Hardware));
}

#[test]
fn a_reader_reads_its_family_up_to_its_revision() {
    let saved = RestoreFormatKey::firecracker(IoEngine::Sync, linux(6, 8), 14, 0).unwrap();
    let newer = RestoreFormatKey::firecracker(IoEngine::Sync, linux(6, 8), 14, 2).unwrap();
    assert!(newer.reads(&saved));
    assert!(!saved.reads(&newer));
    let other_engine = RestoreFormatKey::firecracker(IoEngine::Async, linux(6, 8), 14, 2).unwrap();
    assert!(!other_engine.reads(&saved));
    let other_kernel = RestoreFormatKey::firecracker(IoEngine::Sync, linux(6, 12), 14, 2).unwrap();
    assert!(!other_kernel.reads(&saved));
    let pvm = RestoreFormatKey::firecracker(
        IoEngine::Sync,
        KvmAbiClass::Linux {
            major: 6,
            minor: 8,
            pvm: true,
        },
        14,
        2,
    )
    .unwrap();
    assert!(!pvm.reads(&saved), "a PVM state never shares a family");
}

#[test]
fn a_cloud_hypervisor_release_line_reads_only_itself() {
    let v55 = RestoreFormatKey::cloud_hypervisor(linux(6, 8), 55).unwrap();
    let v56 = RestoreFormatKey::cloud_hypervisor(linux(6, 8), 56).unwrap();
    assert!(v55.reads(&v55));
    assert!(!v56.reads(&v55));
    assert_eq!(v55.projected().family(), "ch-v1\u{1f}linux-6.8\u{1f}v55");
}

#[test]
fn the_simulated_key_is_versioned_1_0_with_no_kvm() {
    let key = RestoreFormatKey::simulated().unwrap();
    assert_eq!(key.layout_tag(), "sim-v1");
    assert_eq!(key.kvm_abi(), KvmAbiClass::None);
    assert_eq!(key.state(), &StateFormat::Versioned { major: 1, minor: 0 });
    assert_eq!(key.projected().family(), "sim-v1\u{1f}none\u{1f}v1");
    assert!(key.reads(&key));
}

#[test]
fn a_build_format_has_revision_zero_and_no_separator() {
    let key = RestoreFormatKey::new(
        "ch-v1".into(),
        linux(6, 8),
        StateFormat::Build {
            id: "abc123".into(),
        },
    )
    .unwrap();
    assert_eq!(
        key.projected().family(),
        "ch-v1\u{1f}linux-6.8\u{1f}babc123"
    );
    assert!(
        RestoreFormatKey::new(
            "ch-v1".into(),
            linux(6, 8),
            StateFormat::Build {
                id: "a\u{1f}b".into()
            },
        )
        .is_err()
    );
    assert!(
        RestoreFormatKey::new(
            "".into(),
            linux(6, 8),
            StateFormat::Build { id: "x".into() }
        )
        .is_err()
    );
    assert!(
        RestoreFormatKey::new(
            "a b".into(),
            linux(6, 8),
            StateFormat::Build { id: "x".into() }
        )
        .is_err()
    );
}

#[test]
fn a_key_round_trips_through_serde_and_refuses_unknown_fields() {
    let key = RestoreFormatKey::firecracker(IoEngine::Async, linux(6, 8), 14, 1).unwrap();
    let value = serde_json::to_value(&key).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "layout_tag": "fc-v1/async",
            "kvm_abi_class": "linux-6.8",
            "state": {"kind": "versioned", "major": 14, "minor": 1},
        })
    );
    assert_eq!(
        serde_json::from_value::<RestoreFormatKey>(value.clone()).unwrap(),
        key
    );
    let mut extra = value;
    extra["more"] = serde_json::json!(true);
    assert!(serde_json::from_value::<RestoreFormatKey>(extra).is_err());
}
