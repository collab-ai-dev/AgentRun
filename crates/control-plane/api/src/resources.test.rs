use agentrun_api::models as public;
use agentrun_internal_api::models as internal;

use agentrun_scheduling::HoldingFlags;

use super::*;

#[test]
fn a_deleted_toolkit_is_not_one() {
    let stored = internal::StoreToolkit {
        id: "art1-tenant01-0190f0e87c1a70008000000000000001".into(),
        tenant_id: "tenant01".into(),
        state: internal::StoreToolkitState::Ready,
        description: Some("tools".into()),
        owner: Default::default(),
        pushed: true,
        digest: None,
        size_bytes: Some(10),
        copy: None,
        error: None,
        operation_id: None,
        created_at: 5,
    };
    let toolkit = toolkit(&stored).unwrap();
    assert_eq!(toolkit.state, public::ToolkitState::Ready);
    assert_eq!(toolkit.created_at_ms, 5);
    let deleted = internal::StoreToolkit {
        state: internal::StoreToolkitState::Deleted,
        ..stored
    };
    assert!(super::toolkit(&deleted).is_none());
}

#[test]
fn a_page_limit_is_one_to_a_thousand() {
    assert_eq!(page_limit(None).unwrap(), 100);
    assert_eq!(page_limit(Some(1_000)).unwrap(), 1_000);
    assert!(page_limit(Some(0)).is_err());
    assert!(page_limit(Some(1_001)).is_err());
}

fn registration(copies: Vec<public::ObjectCopy>) -> public::TemplateRegistration {
    let root = public::ObjectCopy::new(
        format!("sha256:{}", "ab".repeat(32)),
        "0190f000aaaa7bbb8ccc000000000001".to_owned(),
    );
    public::TemplateRegistration {
        backend: public::Backend::Simulated,
        manifest_digest: String::new(),
        manifest: serde_json::json!({"kind": "acceptance"}),
        lower_manifests: None,
        origin: "origin-a".to_owned(),
        root,
        copies,
        start: None,
        mount_slots: None,
        published: None,
        grants: None,
        tools_release: None,
        runtime: None,
        virtual_size: None,
    }
}

#[test]
fn a_manifest_is_checked_against_the_digest_of_its_canonical_json() {
    let manifest = serde_json::json!({"kind": "acceptance"});
    assert!(
        check_manifest(
            &manifest,
            "sha256:f18908d9247d01a71c0f42aee6c7fddbfbdac607ccb23c219169a1bd9f11e011"
        )
        .is_ok()
    );
    assert!(check_manifest(&manifest, &format!("sha256:{}", "ab".repeat(32))).is_err());
    assert!(check_manifest(&serde_json::json!([1]), "sha256:00").is_err());
}

#[test]
fn a_registration_binds_one_new_copy_of_each_object_its_root_first() {
    let other = format!("sha256:{}", "cd".repeat(32));
    let copy = "0190f000aaaa7bbb8ccc000000000002".to_owned();
    let copies = registration_copies(&registration(vec![
        public::ObjectCopy::new(other.clone(), copy.clone()),
        public::ObjectCopy::new(other.clone(), copy.clone()),
    ]))
    .unwrap();
    assert_eq!(copies.len(), 2, "the root and each object once");
    assert!(copies.iter().all(|c| c.new == Some(true)));
    assert_eq!(copies[1].name, other);
    // A name with two copies, a copy that is no UUIDv7, a name that is no object, none at all.
    for bad in [
        vec![
            public::ObjectCopy::new(other.clone(), copy.clone()),
            public::ObjectCopy::new(other.clone(), "0190f000aaaa7bbb8ccc000000000003".into()),
        ],
        vec![public::ObjectCopy::new(other.clone(), "c1".into())],
        vec![public::ObjectCopy::new("blob".into(), copy.clone())],
        Vec::new(),
    ] {
        assert!(registration_copies(&registration(bad)).is_err());
    }
}

#[test]
fn an_artifact_manifest_is_checked_against_the_digest_of_its_own_encoding() {
    let blob = agentrun_artifact_format::Blob {
        name: "chain".to_owned(),
        digest: agentrun_identity::ObjectDigest::of_bytes(b"chain"),
        size: 5,
        media_type: "application/json".to_owned(),
    };
    let frozen = agentrun_artifact_format::Manifest {
        artifact_id: agentrun_identity::ArtifactId::parse(
            "art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        )
        .unwrap(),
        kind: agentrun_artifact_format::ArtifactKind::Rootfs,
        parent: None,
        blobs: vec![blob],
    }
    .freeze()
    .unwrap();
    let value: serde_json::Value = serde_json::from_slice(frozen.bytes()).unwrap();
    assert!(check_manifest(&value, &frozen.digest().to_string()).is_ok());
    // Its canonical JSON (keys sorted, the null parent dropped) is another digest.
    let canon = agentrun_identity::canon(&value).unwrap();
    let other = agentrun_identity::ContentDigest::of_bytes(&canon).to_string();
    assert!(check_manifest(&value, &other).is_err());
}

#[test]
fn a_distribution_counts_each_node_holding_each_level_and_form_once() {
    let artifact = "art1-tenant01-0190f0e87c1a70008000000000000001";
    let holding = |name: &str, flags: HoldingFlags| -> SharedMap<Arc<str>, Holding> {
        std::iter::once((Arc::from(name), Holding { flags, hash: 0 })).collect()
    };
    let of = |flags: HoldingFlags| holding(artifact, flags);
    let head = of(HoldingFlags {
        head: true,
        ..HoldingFlags::default()
    });
    let warmed = of(HoldingFlags {
        head: true,
        realized: true,
        hot: true,
        flat_memory: true,
        ..HoldingFlags::default()
    });
    let whole = of(HoldingFlags {
        encoded: true,
        flat_disk: true,
        ..HoldingFlags::default()
    });
    let other = holding("art1-other", HoldingFlags::default());
    let nodes = [
        ("node-c", Some(&warmed)),
        ("node-a", Some(&head)),
        ("node-b", Some(&whole)),
        // Two incarnations of one node count once; a node with no holdings, or with another
        // template's, holds nothing.
        ("node-c", Some(&warmed)),
        ("node-d", None),
        ("node-e", Some(&other)),
    ];
    let names = |names: &[&str]| {
        names
            .iter()
            .map(|name| (*name).to_owned())
            .collect::<Vec<_>>()
    };
    let held = Held::of(artifact, Some(public::DistributionLevel::Hot), nodes);
    assert_eq!(
        held,
        Held {
            head: names(&["node-a", "node-c"]),
            hot: names(&["node-c"]),
            disk: names(&["node-b", "node-c"]),
            full: Vec::new(),
            flat_disk: names(&["node-b"]),
            flat_memory: names(&["node-c"]),
        }
    );
    // Asked at `full`, a warmed node holding its root whole holds `full`.
    let held = Held::of(artifact, Some(public::DistributionLevel::Full), nodes);
    assert_eq!(held.full, names(&["node-c"]));
}

#[test]
fn a_flat_disk_is_asked_by_default_at_the_levels_that_hold_the_disk_whole() {
    use agentrun_internal_api::models::DistributionLevel as Level;
    for (level, asked) in [
        (Some(Level::Head), false),
        (Some(Level::Hot), false),
        (Some(Level::Disk), true),
        (Some(Level::Full), true),
        (None, false),
    ] {
        assert_eq!(
            super::asked_flat_disk(level.as_ref(), None),
            asked,
            "{level:?}"
        );
    }
    assert!(!super::asked_flat_disk(Some(&Level::Full), Some(false)));
    assert!(super::asked_flat_disk(Some(&Level::Hot), Some(true)));
}
