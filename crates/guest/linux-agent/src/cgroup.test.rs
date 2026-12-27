use super::*;

#[test]
fn a_sentry_guest_writes_the_soft_limit_beside_the_hard_one() {
    assert_eq!(
        limits(1600, false),
        Limits {
            max: 1600,
            high: None
        }
    );
    assert_eq!(
        limits(1600, true),
        Limits {
            max: 1600,
            high: Some(1500)
        }
    );
}

/// The guest's hierarchy stood in for by a directory: the root's interface files are plain
/// files, made where the kernel would have them.
fn fake_root() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("cgroup.subtree_control"), "").unwrap();
    root
}

#[test]
fn the_workload_group_is_made_under_the_root_with_its_limits() {
    let root = fake_root();
    assert_eq!(WORKLOAD, format!("{ROOT}/{WORKLOAD_NAME}"));
    make_under(root.path(), limits(1600, true)).unwrap();
    let read = |name: &str| std::fs::read_to_string(root.path().join(name)).unwrap();
    assert_eq!(read("cgroup.subtree_control"), "+memory");
    assert_eq!(read("user/memory.max"), "1600");
    assert_eq!(read("user/memory.high"), "1500");
    // The SDK daemon's group stands inside it, with no limit of its own.
    let sdk = root.path().join("user/sdk");
    assert_eq!(std::fs::read_dir(&sdk).unwrap().count(), 0);
    assert_eq!(
        agentrun_guest_wire::boot::SDK_CGROUP,
        format!("{WORKLOAD}/{SDK_NAME}")
    );
    // A second start keeps the group; a plain guest writes no soft limit.
    std::fs::remove_file(root.path().join("user/memory.high")).unwrap();
    make_under(root.path(), limits(2048, false)).unwrap();
    assert_eq!(read("user/memory.max"), "2048");
    assert!(!root.path().join("user/memory.high").exists());

    enter_under(root.path(), 1).unwrap();
    assert_eq!(read("user/cgroup.procs"), "1");
}

#[test]
fn a_hierarchy_that_is_not_mounted_is_a_typed_failure() {
    let root = fake_root();
    let missing = root.path().join("absent");
    let error = make_under(&missing, limits(1600, false)).unwrap_err();
    assert!(
        error.to_string().contains("turn on the memory controller"),
        "{error}"
    );
    // The workload group was never made: the move fails the same way.
    let error = enter_under(root.path(), 1).unwrap_err();
    assert!(error.to_string().contains("move the agent"), "{error}");
    // A file where the group should be: the make reports it.
    std::fs::write(root.path().join(WORKLOAD_NAME), "").unwrap();
    let error = make_under(root.path(), limits(1600, false)).unwrap_err();
    assert!(
        error.to_string().contains("make the SDK daemon's cgroup"),
        "{error}"
    );
}
