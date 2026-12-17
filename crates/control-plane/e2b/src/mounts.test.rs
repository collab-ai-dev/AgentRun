use agentrun_api::models::{
    LiveFsCapture, LiveFsDelivery, MountAccess, MountCacheLookups, MountSnapshotPolicy,
    MountSourceKind,
};

use super::{VolumeUrl, live_mounts};
use crate::wire::models::SandboxVolumeMount;

fn mount(name: &str, path: &str) -> SandboxVolumeMount {
    SandboxVolumeMount::new(name.to_owned(), path.to_owned())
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
        "s3://vol/",
        "s3://vol/a//b",
        "s3://vol/../b",
        "s3://vol?",
        "s3://vol?secret=",
        "s3://vol?secret=-x",
        "s3://vol?access=write",
        "s3://vol?cache=yes",
        "s3://vol?mode=1",
        "s3://vol?access=read_only&access=exclusive",
        "s3://vol?access=shared_write&cache=true",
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
    assert_eq!(mounts[0].guest_path, "/mnt/data");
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
