use agentrun_api::models::{
    LiveFsCapture, LiveFsDelivery, MountAccess, MountCacheLookups, MountSnapshotPolicy,
    MountSourceKind,
};

use agentrun_domain::MountSlots;

use super::{VolumeUrl, Volumes};
use crate::wire::models::SandboxVolumeMount;

fn mount(name: &str, path: &str) -> SandboxVolumeMount {
    SandboxVolumeMount::new(name.to_owned(), path.to_owned())
}

/// The live mounts of `mounts` on a version with no slots.
fn live_mounts(
    mounts: &[SandboxVolumeMount],
) -> crate::error::Result<
    Option<(
        Vec<agentrun_api::models::MountDeclaration>,
        agentrun_api::models::LiveFs,
    )>,
> {
    Volumes::parse(mounts)?.declared(&MountSlots::default())
}

fn slots(value: serde_json::Value) -> MountSlots {
    serde_json::from_value(value).unwrap()
}

fn refused(mounts: &[SandboxVolumeMount], slots: &MountSlots) -> String {
    let answer = Volumes::parse(mounts)
        .unwrap()
        .declared(slots)
        .unwrap_err()
        .answer();
    assert_eq!(answer.status, 400);
    answer.message
}

#[test]
fn a_volume_url_names_provider_volume_subpath_and_options() {
    let url =
        VolumeUrl::parse("s3.drill://bucket-a/data/set?secret=cred-1&access=exclusive&cache=true")
            .unwrap();
    assert_eq!(url.provider.as_str(), "s3.drill");
    assert_eq!(url.volume.as_str(), "bucket-a");
    assert_eq!(url.subpath.as_deref(), Some("data/set"));
    assert_eq!(url.secret.as_deref(), Some("cred-1"));
    assert_eq!(url.access, Some(MountAccess::Exclusive));
    assert_eq!(url.cache, Some(true));

    // A slash at the end is a way to write a directory.
    for (text, subpath) in [
        ("nfs://vol/", None),
        ("nfs://vol//", None),
        ("nfs://vol/data/set/", Some("data/set")),
        ("nfs://vol/data/?cache=true", Some("data")),
    ] {
        let url = VolumeUrl::parse(text).unwrap();
        assert_eq!(url.volume.as_str(), "vol", "{text}");
        assert_eq!(url.subpath.as_deref(), subpath, "{text}");
    }

    let bare = VolumeUrl::parse("nfs://vol").unwrap();
    assert_eq!(bare.subpath, None);
    assert_eq!(bare.secret, None);
    assert_eq!(bare.access, None);
    assert_eq!(bare.cache, None);
}

#[test]
fn a_malformed_volume_url_is_refused() {
    for bad in [
        "vol",
        "://vol",
        "S3://vol",
        "s3://",
        "s3:///",
        "s3:///a",
        "s3://vol//b",
        "s3://vol/a//b",
        "s3://vol/../b",
        "s3://vol?",
        "s3://vol?secret=",
        "s3://vol?secret=-x",
        "s3://vol?access=write",
        "s3://vol?cache=yes",
        "s3://vol?mode=1",
        "s3://vol?access=read_only&access=exclusive",
        "s3://vol?cache_secs=soon",
        "s3://vol?cache_secs=-1",
        "s3://vol?cache_lookups=none",
        "s3://vol?hold_budget_ms=1.5",
        "s3://vol?cache_secs=60&cache_secs=60",
    ] {
        let error = VolumeUrl::parse(bad).unwrap_err();
        let answer = error.answer();
        assert_eq!(answer.status, 400, "{bad}");
        assert!(
            answer.message.starts_with("volumeMounts"),
            "{bad}: {}",
            answer.message
        );
    }
}

#[test]
fn each_mount_is_a_live_mount_vol_i_over_nfs_that_remounts_on_resume() {
    let (mounts, live_fs) = live_mounts(&[
        mount("s3://data?access=read_only", "/mnt/data"),
        mount(
            "s3://scratch/run-1?secret=key&access=exclusive&cache=false",
            "/mnt/scratch",
        ),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(live_fs.delivery, LiveFsDelivery::Nfs);
    assert_eq!(live_fs.capture, LiveFsCapture::RemountOnResume);
    assert_eq!(mounts.len(), 2);
    assert_eq!(mounts[0].name, "vol0");
    assert_eq!(mounts[0].guest_path.as_deref(), Some("/mnt/data"));
    assert_eq!(mounts[0].snapshot_policy, MountSnapshotPolicy::Excluded);
    assert_eq!(mounts[0].source.kind, MountSourceKind::Provider);
    assert_eq!(mounts[0].source.provider.as_deref(), Some("s3"));
    assert_eq!(mounts[0].source.volume.as_deref(), Some("data"));
    assert_eq!(mounts[0].source.access, Some(MountAccess::ReadOnly));
    assert_eq!(mounts[0].cache, None);
    assert_eq!(mounts[1].name, "vol1");
    assert_eq!(mounts[1].source.subpath.as_deref(), Some("run-1"));
    assert_eq!(mounts[1].source.secret_ref.as_deref(), Some("key"));
    assert_eq!(mounts[1].cache, Some(false));
}

#[test]
fn no_mount_is_no_live_filesystem() {
    assert!(live_mounts(&[]).unwrap().is_none());
}

#[test]
fn guest_paths_must_be_absolute_distinct_and_unreserved() {
    for paths in [
        vec!["mnt/data"],
        vec!["/"],
        vec!["/mnt/data/"],
        vec!["/proc/x"],
        vec!["/run/agentrun/x"],
        vec!["/mnt", "/mnt/data"],
        vec!["/mnt/a", "/mnt/a"],
    ] {
        let mounts: Vec<_> = paths.iter().map(|p| mount("s3://v", p)).collect();
        let error = live_mounts(&mounts).unwrap_err();
        assert_eq!(error.answer().status, 400, "{paths:?}");
    }
}

#[test]
fn at_most_sixteen_mounts() {
    let mounts: Vec<_> = (0..17)
        .map(|i| mount("s3://v", &format!("/mnt/{i}")))
        .collect();
    assert_eq!(live_mounts(&mounts).unwrap_err().answer().status, 400);
    assert_eq!(live_mounts(&mounts[..16]).unwrap().unwrap().0.len(), 16);
}

#[test]
fn a_mount_names_its_cache_bounds_and_the_sandbox_s_hold_budget() {
    let (mounts, live_fs) = live_mounts(&[mount(
        "s3://bucket/work?access=exclusive&cache=true&cache_secs=600&cache_lookups=positive&hold_budget_ms=30000",
        "/mnt/work",
    )])
    .unwrap()
    .unwrap();
    assert_eq!(mounts[0].cache, Some(true));
    assert_eq!(mounts[0].cache_secs, Some(600));
    assert_eq!(mounts[0].cache_lookups, Some(MountCacheLookups::Positive));
    assert_eq!(live_fs.hold_budget_ms, Some(30_000));

    let all = VolumeUrl::parse("s3://bucket?cache_lookups=all").unwrap();
    assert_eq!(all.cache_lookups, Some(MountCacheLookups::All));

    // A mount that names none leaves each to the native default.
    let (mounts, live_fs) = live_mounts(&[mount("s3://bucket", "/mnt/b")])
        .unwrap()
        .unwrap();
    assert_eq!(
        (mounts[0].cache_secs, mounts[0].cache_lookups),
        (None, None)
    );
    assert_eq!(live_fs.hold_budget_ms, None);

    // The ranges, and whether the mount is cached, are the native create's rules.
    let url = VolumeUrl::parse("s3://bucket?cache_secs=0&hold_budget_ms=600001").unwrap();
    assert_eq!(
        (url.cache_secs, url.hold_budget_ms),
        (Some(0), Some(600_001))
    );
}

#[test]
fn two_mounts_that_name_two_hold_budgets_are_refused() {
    let error = live_mounts(&[
        mount("s3://one?access=exclusive&hold_budget_ms=30000", "/mnt/one"),
        mount("s3://two?access=exclusive&hold_budget_ms=20000", "/mnt/two"),
    ])
    .unwrap_err();
    let answer = error.answer();
    assert_eq!(answer.status, 400);
    assert!(
        answer.message.starts_with("volumeMounts[1]") && answer.message.contains("one value"),
        "{}",
        answer.message
    );
    // The same budget twice, or one mount's alone, is the sandbox's.
    for second in ["s3://two?hold_budget_ms=30000", "s3://two"] {
        let (_, live_fs) = live_mounts(&[
            mount("s3://one?hold_budget_ms=30000", "/mnt/one"),
            mount(second, "/mnt/two"),
        ])
        .unwrap()
        .unwrap();
        assert_eq!(live_fs.hold_budget_ms, Some(30_000), "{second}");
    }
}

#[test]
fn a_mount_with_no_access_is_shared_write() {
    let (mounts, _) = live_mounts(&[mount("s3://datasets", "/data")])
        .unwrap()
        .unwrap();
    assert_eq!(mounts[0].source.access, Some(MountAccess::SharedWrite));
    assert_eq!(mounts[0].name, "vol0");
}

#[test]
fn a_cached_mount_must_name_an_access_that_caches() {
    let none = MountSlots::default();
    let unnamed = refused(&[mount("s3://datasets?cache=true", "/data")], &none);
    assert!(unnamed.contains("names access="), "{unnamed}");
    let shared = refused(
        &[mount("s3://vol?access=shared_write&cache=true", "/data")],
        &none,
    );
    assert!(shared.contains("shared_write"), "{shared}");
    assert!(live_mounts(&[mount("s3://v?access=read_only&cache=true", "/data")]).is_ok());
}

#[test]
fn a_mount_at_a_slot_s_path_binds_the_slot() {
    let slots = slots(serde_json::json!([
        {"name": "work", "provider": "s3", "access": "exclusive", "guest_path": "/mnt/work"},
        {"name": "data", "provider": "s3", "access": "read_only", "guest_path": "/mnt/data",
         "required": false}
    ]));
    let bound = |name: &str| {
        let (mounts, _) = Volumes::parse(&[mount(name, "/mnt/work")])
            .unwrap()
            .declared(&slots)
            .unwrap()
            .unwrap();
        (mounts[0].name.clone(), mounts[0].source.access)
    };
    assert_eq!(
        bound("s3://acme/users/alice"),
        ("work".to_owned(), Some(MountAccess::Exclusive))
    );
    // An access the name states wins, where the slot gives as much.
    assert_eq!(
        bound("s3://acme?access=read_only"),
        ("work".to_owned(), Some(MountAccess::ReadOnly))
    );
    // The slot's access counts for the cache rule, too.
    assert_eq!(bound("s3://acme?cache=true").0, "work");
    for (name, path, says) in [
        ("s3://acme?access=shared_write", "/mnt/work", "more access"),
        ("gcs://acme", "/mnt/work", "provider"),
        ("s3://acme", "/mnt/other", "/mnt/other is no mount slot"),
        ("s3://acme", "/mnt/data", "needs a volume at /mnt/work"),
    ] {
        let text = refused(&[mount(name, path)], &slots);
        assert!(
            text.starts_with("volumeMounts") && text.contains(says),
            "{text}"
        );
    }
    assert!(refused(&[], &slots).contains("/mnt/work"));
}

#[test]
fn a_required_slot_with_no_path_is_told_by_its_name() {
    let slots =
        slots(serde_json::json!([{"name": "any", "provider": "s3", "access": "exclusive"}]));
    let text = refused(&[], &slots);
    assert!(text.contains("slot any"), "{text}");
}
