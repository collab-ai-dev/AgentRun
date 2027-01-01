use agentrun_api::models as public;
use agentrun_artifact_format::{RootRole, test_support};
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
    assert_eq!(toolkit.error, None);
    let failed = internal::StoreToolkit {
        state: internal::StoreToolkitState::Failed,
        error: Some("the source answered 404".into()),
        ..stored.clone()
    };
    let failed = super::toolkit(&failed).unwrap();
    assert_eq!(failed.state, public::ToolkitState::Failed);
    assert_eq!(failed.error.as_deref(), Some("the source answered 404"));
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

/// The registration of an overlay whose content `seed` names, every object with a copy.
fn registration(seed: &str) -> public::TemplateRegistration {
    let version = test_support::overlay(seed);
    let images = VersionImages::check(
        version.root.clone(),
        version.chain.bytes(),
        vec![version.layer.clone()],
    )
    .unwrap();
    let copy = |at: usize| format!("0190f000aaaa7bbb8ccc0000000000{at:02x}");
    let copies: Vec<public::ObjectCopy> = images
        .objects()
        .iter()
        .enumerate()
        .map(|(at, name)| public::ObjectCopy::new(name.to_string(), copy(at)))
        .collect();
    let chain = images.chain().to_string();
    let root = copies.iter().find(|copy| copy.name == chain).unwrap();
    public::TemplateRegistration {
        backend: public::Backend::Simulated,
        manifest_digest: images.digest().to_string(),
        manifest: test_support::json(&version.root),
        chain: String::from_utf8(version.chain.bytes().to_vec()).unwrap(),
        lower_manifests: Some(vec![test_support::json(&version.layer)]),
        origin: "origin-a".to_owned(),
        root: root.clone(),
        copies,
        start: None,
        mount_slots: None,
        scratch_disks: None,
        published: None,
        grants: None,
        tools_release: None,
    }
}

/// What the registration `request` is refused for, by its images or its copies.
fn why(request: &public::TemplateRegistration) -> String {
    let checked = version_images(request)
        .and_then(|images| check_copies(&images, &registration_copies(request)?));
    let refused = checked.unwrap_err();
    assert_eq!(
        refused.public_code(agentrun_error::OperationKind::Other),
        PublicCode::InvalidRequest
    );
    refused.to_string()
}

#[test]
fn a_registration_is_of_images_that_belong_together() {
    let whole = registration("a");
    let images = version_images(&whole).unwrap();
    check_copies(&images, &registration_copies(&whole).unwrap()).unwrap();
    assert_eq!(object_sizes(&images).len(), whole.copies.len());

    let other = registration("b");
    let changed = |change: fn(&mut public::TemplateRegistration, &public::TemplateRegistration)| {
        let mut request = whole.clone();
        change(&mut request, &other);
        why(&request)
    };
    let refused =
        changed(|request, _| request.manifest = serde_json::json!({"kind": "acceptance"}));
    assert!(refused.contains("no image manifest"), "{refused}");
    let refused =
        changed(|request, other| request.manifest_digest.clone_from(&other.manifest_digest));
    assert!(refused.contains(&whole.manifest_digest), "{refused}");
    let refused = changed(|request, other| request.chain.clone_from(&other.chain));
    assert!(refused.contains("is not the"), "{refused}");
    let refused = changed(|request, _| request.lower_manifests = None);
    assert!(refused.contains("no manifest of the layer"), "{refused}");
    let refused =
        changed(|request, other| request.lower_manifests.clone_from(&other.lower_manifests));
    assert!(refused.contains("no manifest of the layer"), "{refused}");
}

#[test]
fn a_registration_names_a_copy_of_each_object_and_of_no_other() {
    let whole = registration("a");
    for at in 0..whole.copies.len() {
        let mut request = whole.clone();
        let gone = request.copies.remove(at);
        if gone.name == request.root.name {
            // The root is a copy of its own.
            continue;
        }
        let refused = why(&request);
        assert!(refused.contains(&gone.name), "{refused}");
    }
    let stray = format!("sha256:{}", "cd".repeat(32));
    let mut request = whole.clone();
    request.copies.push(public::ObjectCopy::new(
        stray.clone(),
        "0190f000aaaa7bbb8ccc0000000000ff".to_owned(),
    ));
    let refused = why(&request);
    assert!(refused.contains(&stray), "{refused}");
    let mut request = whole.clone();
    let layer = whole
        .copies
        .iter()
        .find(|copy| copy.name != whole.root.name);
    request.root = layer.unwrap().clone();
    let refused = why(&request);
    assert!(refused.contains("disk chain document"), "{refused}");
}

/// A read of a version names the layers of its root, the base first, and not the image of their
/// metadata, which a registration keeps before them; and the document of the root's own disk.
#[test]
fn a_version_names_its_layers_and_its_own_disk() {
    let role = RootRole::OverlayLower;
    let (base, _) = test_support::image("base", role.clone());
    let (change, _) = test_support::image("change", role);
    let layers = vec![base.digest(), change.digest()];
    let (metadata, _) = test_support::image("metadata", RootRole::OverlayMetadata { layers });
    let held = |images: &[&agentrun_artifact_format::Frozen<Manifest>]| {
        let mut record = crate::testkit::version(&[]);
        record.lower_manifests = Some(
            (images.iter())
                .map(|image| serde_json::from_slice(image.bytes()).unwrap())
                .collect(),
        );
        record
    };
    let named = |record: &internal::StoreTemplateRecord| {
        let version = template_version(record, None).unwrap();
        (version.layers.into_iter())
            .map(|layer| (layer.digest, layer.size_bytes))
            .collect::<Vec<_>>()
    };
    let layer = |image: &agentrun_artifact_format::Frozen<Manifest>| {
        let stored: u64 = image.document().blobs.iter().map(|blob| blob.size).sum();
        assert!(stored > 0);
        (image.digest().to_string(), stored)
    };
    assert_eq!(
        named(&held(&[&metadata, &base, &change])),
        [layer(&base), layer(&change)]
    );
    assert_eq!(named(&held(&[&base])), [layer(&base)]);
    // A whole disk lies over none.
    let mut whole = held(&[]);
    assert_eq!(named(&whole), []);
    whole.lower_manifests = None;
    assert_eq!(named(&whole), []);

    let mut disk = |location: Option<&str>| {
        whole.durable_location = location.map(str::to_owned);
        template_version(&whole, None).unwrap().disk_digest
    };
    let digest = format!("sha256:{}", "ab".repeat(32));
    let copy = "0190f000aaaa7bbb8ccc000000000001";
    let location = format!("origin://s3-main/objects/{digest}.{copy}");
    assert_eq!(disk(Some(&location)), Some(digest));
    assert_eq!(disk(Some("s3://bucket/x")), None);
    assert_eq!(disk(None), None);

    // What is no manifest is not passed over: the version would name too few layers.
    let mut broken = held(&[&base]);
    broken.lower_manifests.as_mut().unwrap()[0].remove("blobs");
    let error = template_version(&broken, None).unwrap_err();
    assert!(
        error.to_string().contains("no manifest of a layer"),
        "{error}"
    );
}

/// A system that brings its own firmware boots at one shape, with the tools of its own platform.
#[test]
fn a_version_s_runtime_is_the_one_its_document_names() {
    assert_eq!(runtime_of(&registration("a").chain).unwrap(), None);
    let runtime = test_support::windows();
    let (root, chain) = test_support::image("disk", RootRole::WholeDisk { runtime });
    let chain = String::from_utf8(chain.bytes().to_vec()).unwrap();
    let whole_disk = public::TemplateRegistration {
        manifest_digest: root.digest().to_string(),
        manifest: test_support::json(&root),
        chain: chain.clone(),
        lower_manifests: None,
        ..registration("a")
    };
    let read = runtime_of(&chain).unwrap().unwrap();
    assert_eq!(read.platform.os, internal::template_platform::Os::Windows);

    let mut request = whole_disk;
    let images = version_images(&request).unwrap();
    assert!(images.runtime().is_some() && images.lowers().is_empty());
    request.backend = public::Backend::Firecracker;
    let refused = why(&request);
    assert!(refused.contains("firmware"), "{refused}");
}

#[test]
fn a_registration_binds_one_new_copy_of_each_object_its_root_first() {
    let whole = registration("a");
    let of = |copies: Vec<public::ObjectCopy>| {
        registration_copies(&public::TemplateRegistration {
            copies,
            ..whole.clone()
        })
    };
    let other = format!("sha256:{}", "cd".repeat(32));
    let copy = "0190f000aaaa7bbb8ccc0000000000f2".to_owned();
    let copies = of(vec![
        public::ObjectCopy::new(other.clone(), copy.clone()),
        public::ObjectCopy::new(other.clone(), copy.clone()),
    ])
    .unwrap();
    assert_eq!(copies.len(), 2, "the root and each object once");
    assert!(copies.iter().all(|c| c.new == Some(true)));
    assert_eq!(copies[1].name, other);
    // A name with two copies, a copy that is no UUIDv7, a name that is no object, none at all.
    for bad in [
        vec![
            public::ObjectCopy::new(other.clone(), copy.clone()),
            public::ObjectCopy::new(other.clone(), "0190f000aaaa7bbb8ccc0000000000f3".into()),
        ],
        vec![public::ObjectCopy::new(other.clone(), "c1".into())],
        vec![public::ObjectCopy::new("blob".into(), copy.clone())],
        Vec::new(),
    ] {
        assert!(of(bad).is_err());
    }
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
    let held = Held::of(artifact, Some(public::DistributionLevel::Hot), nodes);
    assert_eq!(
        held,
        Held {
            head: 2,
            hot: 1,
            disk: 2,
            full: 0,
            flat_disk: 1,
            flat_memory: 1,
        }
    );
    // Asked at `full`, a warmed node holding its root whole holds `full`.
    let held = Held::of(artifact, Some(public::DistributionLevel::Full), nodes);
    assert_eq!(held.full, 1);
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
