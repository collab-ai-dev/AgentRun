use agentrun_domain::MountAccess;
use agentrun_error::{ErrorExt, PublicCode, StatusCode};

use super::*;
use crate::test_support::{
    fields, host, host_directory, in_band, live, live_source, name, scratch, socket,
};

fn is_invalid<T: fmt::Debug>(result: Result<T>) -> bool {
    match result {
        Err(error) => matches!(
            error.status_code(),
            StatusCode::Public(answer) if answer.code == PublicCode::InvalidRequest
        ),
        Ok(value) => panic!("accepted: {value:?}"),
    }
}

fn host_dir_source(access: MountAccess) -> Source {
    Source::HostDirectory(HostDirectory {
        path: host("/srv/data"),
        access,
    })
}

#[test]
fn each_source_has_its_delivery_and_family() {
    assert_eq!(SourceKind::Ephemeral.delivery(), Delivery::Device);
    assert_eq!(SourceKind::Ephemeral.family(), Family::Block);
    assert_eq!(SourceKind::HostDirectory.family(), Family::VirtioFs);
    assert_eq!(SourceKind::ExternalSocket.delivery(), Delivery::Device);
    assert_eq!(SourceKind::Provider.delivery(), Delivery::Nfs);
    assert_eq!(SourceKind::Provider.family(), Family::Nfs);
    assert_eq!(SourceKind::InBand.delivery(), Delivery::InBand);
}

#[test]
fn only_a_live_filesystem_may_be_captured_read_only() {
    for kind in [
        SourceKind::Ephemeral,
        SourceKind::Provider,
        SourceKind::InBand,
    ] {
        assert!(kind.allows(SnapshotPolicy::Excluded));
        assert!(!kind.allows(SnapshotPolicy::ReadOnly), "{kind}");
    }
    for kind in [SourceKind::HostDirectory, SourceKind::ExternalSocket] {
        assert!(kind.allows(SnapshotPolicy::ReadOnly));
    }
    let mut read_only_scratch = fields("tmp", "/scratch", scratch("x", "/x", 1).source().clone());
    read_only_scratch.snapshot_policy = SnapshotPolicy::ReadOnly;
    assert!(is_invalid(Declaration::new(read_only_scratch)));
    let mut read_only_dir = fields("data", "/data", host_dir_source(MountAccess::ReadOnly));
    read_only_dir.snapshot_policy = SnapshotPolicy::ReadOnly;
    assert!(Declaration::new(read_only_dir).is_ok());
}

#[test]
fn a_read_only_policy_on_a_writable_mount_is_refused() {
    let mut f = fields("data", "/data", host_dir_source(MountAccess::Exclusive));
    f.snapshot_policy = SnapshotPolicy::ReadOnly;
    assert!(is_invalid(Declaration::new(f)));
}

#[test]
fn a_policy_outside_the_two_fails_to_parse() {
    assert!(serde_json::from_str::<SnapshotPolicy>("\"rollback\"").is_err());
    assert_eq!(
        serde_json::from_str::<SnapshotPolicy>("\"read_only\"").unwrap(),
        SnapshotPolicy::ReadOnly
    );
}

#[test]
fn reserved_guest_paths_are_refused() {
    for path in ["/proc", "/sys/fs", "/run/agentrun/x", "/dev"] {
        let f = fields("tmp", path, scratch("x", "/x", 1).source().clone());
        assert!(is_invalid(Declaration::new(f)), "{path}");
    }
    // Above a reserved directory.
    let f = fields("tmp", "/run", scratch("x", "/x", 1).source().clone());
    assert!(is_invalid(Declaration::new(f)));
}

#[test]
fn a_device_profile_follows_the_access() {
    let writeback =
        DeviceProfile::new(Dax::Disabled, CachePreset::ExclusiveWriteback, 1, 256).unwrap();
    let conservative =
        DeviceProfile::new(Dax::Disabled, CachePreset::SharedConservative, 2, 128).unwrap();
    let immutable =
        DeviceProfile::new(Dax::Disabled, CachePreset::ImmutableLongTtl, 1, 1024).unwrap();

    let with = |access, profile| {
        let mut f = fields("data", "/data", host_dir_source(access));
        f.device_profile = Some(profile);
        Declaration::new(f)
    };
    assert!(with(MountAccess::Exclusive, writeback).is_ok());
    assert!(is_invalid(with(MountAccess::ReadOnly, writeback)));
    assert!(is_invalid(with(MountAccess::SharedWrite, writeback)));
    assert!(with(MountAccess::SharedWrite, conservative).is_ok());
    assert!(is_invalid(with(MountAccess::SharedWrite, immutable)));
    assert!(with(MountAccess::ReadOnly, immutable).is_ok());

    let mut on_scratch = fields("tmp", "/scratch", scratch("x", "/x", 1).source().clone());
    on_scratch.device_profile = Some(conservative);
    assert!(is_invalid(Declaration::new(on_scratch)));
}

#[test]
fn a_device_mount_without_a_profile_takes_the_default() {
    let d = host_directory("data", "/data", "/srv/data", MountAccess::SharedWrite);
    assert_eq!(d.device_profile(), Some(DeviceProfile::DEFAULT));
    assert_eq!(
        DeviceProfile::DEFAULT.cache(),
        CachePreset::SharedConservative
    );
    assert_eq!(scratch("tmp", "/tmp2", 1).device_profile(), None);
}

#[test]
fn queue_shapes_and_dax_windows_are_bounded() {
    assert!(is_invalid(DeviceProfile::new(
        Dax::Disabled,
        CachePreset::SharedConservative,
        0,
        128
    )));
    assert!(is_invalid(DeviceProfile::new(
        Dax::Disabled,
        CachePreset::SharedConservative,
        65,
        128
    )));
    assert!(is_invalid(DeviceProfile::new(
        Dax::Disabled,
        CachePreset::SharedConservative,
        1,
        100
    )));
    assert!(is_invalid(DeviceProfile::new(
        Dax::Disabled,
        CachePreset::SharedConservative,
        1,
        2048
    )));
    assert!(DeviceProfile::new(Dax::Disabled, CachePreset::SharedConservative, 64, 1).is_ok());

    assert_eq!(Dax::window(4, true).unwrap(), Dax::Window { size_mib: 4 });
    assert!(is_invalid(Dax::window(4, false)));
    assert!(is_invalid(Dax::window(3, true)));
    assert!(is_invalid(Dax::window(0, true)));
    assert!(is_invalid(Dax::window(MAX_DAX_MIB + 2, true)));

    let window: Dax =
        serde_json::from_str(r#"{"mode":"window","size_mib":8,"read_only":true}"#).unwrap();
    assert!(window.is_window());
    assert!(serde_json::from_str::<Dax>(r#"{"mode":"window","size_mib":8}"#).is_err());
    assert!(serde_json::from_str::<Dax>(r#"{"mode":"disabled","size_mib":8}"#).is_err());
    assert_eq!(
        serde_json::from_str::<Dax>(r#"{"mode":"disabled"}"#).unwrap(),
        Dax::Disabled
    );
}

#[test]
fn the_cache_is_a_provider_volumes_alone() {
    let mut shared = fields(
        "data",
        "/data",
        live_source("s3", "v", MountAccess::SharedWrite),
    );
    shared.cache = Some(true);
    assert!(is_invalid(Declaration::new(shared.clone())));
    shared.cache = Some(false);
    assert!(Declaration::new(shared).is_ok());

    let mut on_dir = fields("data", "/data", host_dir_source(MountAccess::ReadOnly));
    on_dir.cache = Some(true);
    assert!(is_invalid(Declaration::new(on_dir)));
}

#[test]
fn the_nodes_rule_decides_which_live_mount_is_cached() {
    let cached = |access, cache| {
        let mut f = fields("data", "/data", live_source("s3", "v", access));
        f.cache = cache;
        Declaration::new(f).unwrap().live_cached()
    };
    assert!(cached(MountAccess::ReadOnly, None));
    assert!(!cached(MountAccess::ReadOnly, Some(false)));
    assert!(!cached(MountAccess::Exclusive, None));
    assert!(cached(MountAccess::Exclusive, Some(true)));
    assert!(!cached(MountAccess::SharedWrite, None));
}

#[test]
fn a_cache_bound_names_a_cached_mount_alone() {
    let bounded = |access, cache, secs, lookups| {
        let mut f = fields("data", "/data", live_source("s3", "v", access));
        f.cache = cache;
        f.cache_secs = secs;
        f.cache_lookups = lookups;
        Declaration::new(f)
    };
    let read_only = bounded(
        MountAccess::ReadOnly,
        None,
        Some(600),
        Some(CacheLookups::Positive),
    )
    .unwrap();
    assert_eq!(
        read_only.live_cache(),
        Some(LiveCache {
            secs: 600,
            lookups: CacheLookups::Positive
        })
    );
    let exclusive = bounded(
        MountAccess::Exclusive,
        Some(true),
        None,
        Some(CacheLookups::All),
    );
    assert_eq!(
        exclusive.unwrap().live_cache(),
        Some(LiveCache::DEFAULT),
        "an absent bound is the default's"
    );
    // A bound of a mount the guest does not cache, and a bound out of its range, are refused.
    assert!(is_invalid(bounded(
        MountAccess::Exclusive,
        None,
        Some(600),
        None
    )));
    assert!(is_invalid(bounded(
        MountAccess::ReadOnly,
        Some(false),
        None,
        Some(CacheLookups::All)
    )));
    assert!(is_invalid(bounded(
        MountAccess::SharedWrite,
        None,
        Some(60),
        None
    )));
    assert!(is_invalid(bounded(
        MountAccess::ReadOnly,
        None,
        Some(0),
        None
    )));
    assert!(is_invalid(bounded(
        MountAccess::ReadOnly,
        None,
        Some(3_601),
        None
    )));
    assert!(bounded(MountAccess::ReadOnly, None, Some(3_600), None).is_ok());
    let mut on_dir = fields("data", "/data", host_dir_source(MountAccess::ReadOnly));
    on_dir.cache_secs = Some(60);
    assert!(is_invalid(Declaration::new(on_dir)));
    // An uncached mount keeps nothing.
    assert_eq!(
        bounded(MountAccess::Exclusive, None, None, None)
            .unwrap()
            .live_cache(),
        None
    );
}

#[test]
fn text_fields_keep_their_rules() {
    assert!(Subpath::parse("users/42").is_ok());
    for bad in ["", "/abs", "a//b", "a/../b", "./a", "a/", "a\0b"] {
        assert!(is_invalid(Subpath::parse(bad)), "{bad:?}");
    }
    assert!(is_invalid(Subpath::parse(&"a".repeat(513))));

    assert!(SecretRef::parse("s3-key.prod_1").is_ok());
    for bad in ["", ".hidden", "a/b", "../x", &"k".repeat(65)] {
        assert!(is_invalid(SecretRef::parse(bad)), "{bad:?}");
    }

    assert_eq!(ScratchOwner::parse("1000").unwrap().uid(), Some(1000));
    assert_eq!(ScratchOwner::parse("builder").unwrap().uid(), None);
    assert!(ScratchOwner::parse("_svc.x-1").is_ok());
    for bad in ["", "-x", "a b", &"u".repeat(33)] {
        assert!(is_invalid(ScratchOwner::parse(bad)), "{bad:?}");
    }

    assert_eq!(ScratchMode::new(0o1777).unwrap().bits(), 0o1777);
    assert!(is_invalid(ScratchMode::new(0o10000)));
    assert!(serde_json::from_str::<ScratchMode>("4096").is_err());

    assert!(ExportId::parse("export:42").is_ok());
    assert!(is_invalid(ExportId::parse("with space")));
}

#[test]
fn an_external_socket_path_fits_a_socket_address() {
    let long = format!("/{}", "s".repeat(107));
    let f = fields(
        "ext",
        "/ext",
        Source::ExternalSocket(ExternalSocket {
            socket_path: host(&long),
            export_id: None,
            access: MountAccess::ReadOnly,
        }),
    );
    assert!(is_invalid(Declaration::new(f)));
    assert!(
        socket(
            "ext",
            "/ext",
            &format!("/{}", "s".repeat(106)),
            MountAccess::ReadOnly
        )
        .source()
        .access()
        .is_some()
    );
}

#[test]
fn a_scratch_disk_has_a_size() {
    let f = fields(
        "tmp",
        "/scratch",
        Source::Ephemeral(ScratchSpec {
            keeps_versions: false,
            from_version: None,
            size_bytes: 0,
            fs: ScratchFs::Xfs,
            owner: None,
            mode: None,
        }),
    );
    assert!(is_invalid(Declaration::new(f)));
    let d = scratch("tmp", "/scratch", 1);
    assert_eq!(d.access(), Some(MountAccess::Exclusive));
    assert!(d.is_device());
    assert!(!d.is_filesystem());
}

fn versioned(name: &str, path: &str, change: impl FnOnce(&mut ScratchSpec)) -> Result<Declaration> {
    let mut spec = ScratchSpec {
        keeps_versions: true,
        from_version: None,
        size_bytes: 2 << 30,
        fs: ScratchFs::Ext4,
        owner: None,
        mode: None,
    };
    change(&mut spec);
    Declaration::new(fields(name, path, Source::Ephemeral(spec)))
}

#[test]
fn a_disk_that_keeps_versions_is_ext4_of_whole_gib_and_one_of_a_start() {
    let version: agentrun_identity::DiskVersionId =
        "dv1-ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6-0190f1e2d3c47a5b8c6d7e8f90a1b2c3"
            .parse()
            .unwrap();
    let work = versioned("work", "/work", |_| {}).unwrap();
    assert!(work.scratch().unwrap().versioned());
    // Each rule, and the opposite that is taken.
    assert!(is_invalid(
        versioned("work", "/work", |disk| disk.fs = ScratchFs::Xfs)
    ));
    assert!(is_invalid(versioned("work", "/work", |disk| disk
        .size_bytes +=
        1)));
    assert!(is_invalid(versioned("work", "/work", |disk| disk
        .size_bytes =
        257 << 30)));
    versioned("work", "/work", |disk| disk.size_bytes = 256 << 30).unwrap();
    // A disk that begins as a version keeps versions itself, and has its owner and mode.
    let clone = versioned("work", "/work", |disk| {
        disk.keeps_versions = false;
        disk.from_version = Some(version);
    })
    .unwrap();
    assert!(clone.scratch().unwrap().versioned());
    assert!(is_invalid(versioned("work", "/work", |disk| {
        disk.from_version = Some(version);
        disk.mode = Some(serde_json::from_str("493").unwrap());
    })));
    versioned("work", "/work", |disk| {
        disk.mode = Some(serde_json::from_str("493").unwrap());
    })
    .unwrap();
    // One of a start: two would be cut at two instants.
    let other = versioned("other", "/other", |_| {}).unwrap();
    let plain = scratch("tmp", "/scratch", 1);
    let set = MountSet::new(vec![work.clone(), plain.clone()]).unwrap();
    assert_eq!(set.versioned().unwrap().name().as_str(), "work");
    assert!(
        MountSet::new(vec![plain.clone()])
            .unwrap()
            .versioned()
            .is_none()
    );
    let two = MountSet::new(vec![work.clone(), other]);
    assert!(
        matches!(&two, Err(error) if error.to_string().contains("under one mount point")),
        "{two:?}"
    );
    // A template outlives a version: its own mounts name none.
    assert!(is_invalid(MountSet::merge(
        std::slice::from_ref(&clone),
        &[]
    )));
    MountSet::merge(std::slice::from_ref(&work), &[plain]).unwrap();
    MountSet::merge(&[], std::slice::from_ref(&clone)).unwrap();
    // The fields are on the wire only where they say something.
    let plain_json = serde_json::to_value(scratch("tmp", "/scratch", 1)).unwrap();
    assert!(plain_json["source"].get("keeps_versions").is_none());
    let clone_json = serde_json::to_value(&clone).unwrap();
    assert_eq!(clone_json["source"]["from_version"], version.to_string());
    assert_eq!(
        serde_json::from_value::<Declaration>(clone_json).unwrap(),
        clone
    );
}

#[test]
fn in_band_options_cannot_inject_another_option() {
    let mut options = BTreeMap::new();
    options.insert("uid".to_string(), "1000,exec".to_string());
    let f = fields(
        "gcs",
        "/gcs",
        Source::InBand(InBandMount {
            provider: crate::test_support::provider("gcsfuse"),
            volume: crate::test_support::volume("b"),
            options,
        }),
    );
    assert!(is_invalid(Declaration::new(f)));
    assert_eq!(in_band("gcs", "/gcs").access(), None);
}

#[test]
fn a_declaration_round_trips_through_its_check() {
    let d = live("data", "/data", "bucket", MountAccess::Exclusive);
    let text = serde_json::to_string(&d).unwrap();
    assert!(text.contains(r#""kind":"provider""#), "{text}");
    assert_eq!(serde_json::from_str::<Declaration>(&text).unwrap(), d);

    let mut bad: serde_json::Value = serde_json::from_str(&text).unwrap();
    bad["snapshot_policy"] = "read_only".into();
    assert!(serde_json::from_str::<Declaration>(&bad.to_string()).is_err());

    let mut unknown: serde_json::Value = serde_json::from_str(&text).unwrap();
    unknown["domain"] = "t0a1b2c3".into();
    assert!(
        serde_json::from_str::<Declaration>(&unknown.to_string()).is_err(),
        "the domain is never a declaration field"
    );
}

#[test]
fn a_set_is_in_name_order_with_unique_names_and_paths() {
    let set = MountSet::new(vec![
        scratch("zeta", "/z", 1),
        live("alpha", "/a", "v", MountAccess::ReadOnly),
        host_directory("mid", "/m", "/srv/m", MountAccess::ReadOnly),
        in_band("band", "/b"),
    ])
    .unwrap();
    let names: Vec<&str> = set.iter().map(|d| d.name().as_str()).collect();
    assert_eq!(names, ["alpha", "band", "mid", "zeta"]);
    assert_eq!(set.scratch().count(), 1);
    assert_eq!(set.live().count(), 1);
    assert_eq!(set.filesystems().count(), 1);
    assert_eq!(set.in_band().count(), 1);
    assert!(set.has_device_mount());
    assert!(set.has_live_mount());
    assert!(set.forces_copy_restore());
    assert!(set.get(&name("mid")).is_some());

    assert!(is_invalid(MountSet::new(vec![
        scratch("a", "/a", 1),
        scratch("a", "/b", 1)
    ])));
    assert!(is_invalid(MountSet::new(vec![
        scratch("a", "/a", 1),
        scratch("b", "/a/b", 1)
    ])));
    let only_live = MountSet::new(vec![live("a", "/a", "v", MountAccess::ReadOnly)]).unwrap();
    assert!(!only_live.has_device_mount());
    assert!(!only_live.forces_copy_restore());
}

#[test]
fn a_merge_refuses_a_name_in_both() {
    let template = [scratch("tmp", "/scratch", 1)];
    assert!(
        MountSet::merge(
            &template,
            &[live("data", "/data", "v", MountAccess::ReadOnly)]
        )
        .is_ok()
    );
    assert!(is_invalid(MountSet::merge(
        &template,
        &[scratch("tmp", "/other", 1)]
    )));
}

#[test]
fn cache_presets_name_their_exporter_flags() {
    assert_eq!(
        CachePreset::ImmutableLongTtl.virtiofsd_args(),
        ["--cache=always"]
    );
    assert_eq!(
        CachePreset::ExclusiveWriteback.virtiofsd_args(),
        ["--cache=auto", "--writeback"]
    );
    assert_eq!(
        CachePreset::SharedConservative.virtiofsd_args(),
        ["--cache=auto"]
    );
}
