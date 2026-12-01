use super::*;

fn mount(json: &str) -> Mount {
    serde_json::from_str(json).unwrap()
}

fn plan_of(json: &str) -> Result<MountPlan, Error> {
    plan(3, &mount(json), Path::new("/bundle"), false)
}

#[test]
fn the_letters_of_the_flags() {
    assert_eq!(Flags::default().letters(), "-");
    let all = Flags {
        read_only: true,
        nosuid: true,
        nodev: true,
        noexec: true,
    };
    assert_eq!(all.letters(), "rsdx");
    let nodev = Flags {
        nodev: true,
        ..Flags::default()
    };
    assert_eq!(nodev.letters(), "d");
}

#[test]
fn a_later_option_wins() {
    let p = plan_of(r#"{"destination":"/data","type":"bind","source":"/src","options":["ro","rw","nosuid","rbind","noexec","exec"]}"#).unwrap();
    assert_eq!(p.flags.letters(), "s");
    assert_eq!(
        p.kind,
        MountKind::Bind {
            source: PathBuf::from("/src"),
            recursive: true,
            mapping: Mapping::None,
            recursive_mapping: false,
        }
    );
    assert_eq!(p.area_name(), "m3");
}

#[test]
fn sentry_trees_tmpfs_and_binds() {
    for (kind, dest) in [
        ("proc", "/proc"),
        ("sysfs", "/sys"),
        ("tmpfs", "/dev"),
        ("devpts", "/dev/pts"),
        ("mqueue", "/dev/mqueue"),
        ("cgroup", "/sys/fs/cgroup"),
        ("cgroup2", "/sys/fs/cgroup"),
    ] {
        let json = format!(
            r#"{{"destination":"{dest}","type":"{kind}","source":"{kind}","options":["nosuid","noexec","nodev","newinstance","ptmxmode=0666","mode=0620","gid=5"]}}"#
        );
        assert_eq!(
            plan_of(&json).unwrap().kind,
            MountKind::SentryTree,
            "{kind}"
        );
    }
    let shm = plan_of(r#"{"destination":"/dev/shm","type":"tmpfs","source":"shm","options":["nosuid","noexec","nodev","mode=1777","size=65536k"]}"#).unwrap();
    assert_eq!(
        shm.kind,
        MountKind::Tmpfs {
            data: "mode=1777,size=65536k".to_owned()
        }
    );
    let relative = plan_of(
        r#"{"destination":"/etc//hosts/.","type":"none","source":"hosts","options":["bind","ro"]}"#,
    )
    .unwrap();
    assert_eq!(relative.destination, "/etc/hosts");
    assert!(
        matches!(relative.kind, MountKind::Bind { ref source, recursive: false, .. } if source == Path::new("/bundle/hosts"))
    );
}

#[test]
fn refusals_name_the_mount() {
    let cases = [
        (
            r#"{"destination":"/x","type":"tmpfs","options":["shared"]}"#,
            "option shared is not supported",
        ),
        (
            r#"{"destination":"/x","type":"tmpfs","options":["rshared"]}"#,
            "option rshared",
        ),
        (
            r#"{"destination":"/x","type":"tmpfs","options":["mode=755,size=1m"]}"#,
            "holds a comma",
        ),
        (
            r#"{"destination":"/x","type":"tmpfs","options":["lazytime"]}"#,
            "option lazytime is not supported by the sentry",
        ),
        (
            r#"{"destination":"/x","type":"nfs","source":"h:/e"}"#,
            "a mount of type \"nfs\" there is not supported by the sentry",
        ),
        (
            r#"{"destination":"/x","type":"bind"}"#,
            "a bind needs a source",
        ),
        (
            r#"{"destination":"/x","type":"tmpfs","options":["idmap"]}"#,
            "a bind alone",
        ),
        (
            r#"{"destination":"/x","type":"tmpfs","uidMappings":[{"containerID":0,"hostID":1,"size":65536}],"gidMappings":[{"containerID":0,"hostID":1,"size":65536}]}"#,
            "a bind alone",
        ),
        (
            r#"{"destination":"/x","type":"bind","source":"/s","options":["ridmap"]}"#,
            "needs the container's user namespace",
        ),
        (
            r#"{"destination":"/x","type":"bind","source":"/s","uidMappings":[{"containerID":0,"hostID":1,"size":65536}]}"#,
            "both uidMappings and gidMappings",
        ),
    ];
    for (json, text) in cases {
        let err = plan_of(json).unwrap_err();
        assert!(err.to_string().contains(text), "{err}");
        assert!(err.to_string().starts_with("mount /x"), "{err}");
    }
}

#[test]
fn mappings_of_a_bind() {
    let with_userns = |json: &str| plan(0, &mount(json), Path::new("/b"), true).unwrap();
    let p = with_userns(
        r#"{"destination":"/v","type":"bind","source":"/s","options":["rbind","ridmap"]}"#,
    );
    assert!(matches!(
        p.kind,
        MountKind::Bind {
            mapping: Mapping::Container,
            recursive_mapping: true,
            recursive: true,
            ..
        }
    ));
    let p = with_userns(r#"{"destination":"/v","type":"bind","source":"/s","options":["idmap"]}"#);
    assert!(matches!(
        p.kind,
        MountKind::Bind {
            mapping: Mapping::Container,
            recursive_mapping: false,
            ..
        }
    ));
    let p = with_userns(
        r#"{"destination":"/v","type":"bind","source":"/s","uidMappings":[{"containerID":0,"hostID":131072,"size":65536}],"gidMappings":[{"containerID":0,"hostID":131072,"size":65536}]}"#,
    );
    assert!(matches!(
        p.kind,
        MountKind::Bind {
            mapping: Mapping::Own { .. },
            ..
        }
    ));
}

#[test]
fn clean_paths() {
    assert_eq!(clean("/new/./work//dir/."), "/new/work/dir");
    assert_eq!(clean("a/b"), "/a/b");
    assert_eq!(clean("/../.."), "/");
    assert_eq!(clean(""), "/");
    assert_eq!(clean("/a/../b/"), "/b");
}

#[test]
fn which_places_take_a_point() {
    assert!(below_sentry_tree("/dev/termination-log"));
    assert!(below_sentry_tree("/proc"));
    assert!(below_sentry_tree("/sys/fs/cgroup"));
    assert!(!below_sentry_tree("/devices"));
    assert!(!below_sentry_tree("/etc/hosts"));
    assert!(!below_sentry_tree("/"));
}

#[test]
fn mountinfo_paths_decode_their_escapes() {
    let text =
        b"36 35 98:0 /mnt1 /mnt\\040with\\040space rw,noatime master:1 - ext3 /dev/root rw\n\
                 37 36 98:0 / /mnt\\040with\\040space/sub\\134dir rw - tmpfs tmpfs rw\n\
                 garbage\n";
    let infos = parse_mountinfo(text);
    assert_eq!(infos.len(), 2);
    assert_eq!(infos[0].mount_point, PathBuf::from("/mnt with space"));
    assert_eq!(
        infos[1].mount_point,
        PathBuf::from("/mnt with space/sub\\dir")
    );
    assert_eq!(infos[1].parent, 36);
    assert_eq!(
        submounts(&infos, Path::new("/mnt with space")),
        vec![PathBuf::from("/mnt with space/sub\\dir")]
    );
    assert_eq!(unescape(b"a\\0"), b"a\\0".to_vec());
}

#[test]
fn the_holder_of_a_working_directory() {
    let places = ["/", "/vol", "/vol/inner", "/volume"];
    assert_eq!(holder("/vol/inner/x", places), "/vol/inner");
    assert_eq!(holder("/volx/a", places), "/");
    assert_eq!(holder("/vol", places), "/vol");
}
