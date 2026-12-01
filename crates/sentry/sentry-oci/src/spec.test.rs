use serde_json::json;

use super::*;

/// The spec containerd's CRI plugin writes for an application container of a pod.
pub(crate) fn cri_application() -> Value {
    json!({
        "ociVersion": "1.2.0",
        "process": {
            "user": {"uid": 0, "gid": 0, "additionalGids": [0, 1, 2, 3, 4, 6, 10, 11, 20, 26, 27]},
            "args": ["sh", "-c", "echo app-start; sleep 1000"],
            "env": ["PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin", "HOSTNAME=web-pod"],
            "cwd": "/",
            "capabilities": {
                "bounding": ["CAP_CHOWN", "CAP_DAC_OVERRIDE", "CAP_FSETID", "CAP_FOWNER", "CAP_MKNOD", "CAP_NET_RAW",
                             "CAP_SETGID", "CAP_SETUID", "CAP_SETFCAP", "CAP_SETPCAP", "CAP_NET_BIND_SERVICE",
                             "CAP_SYS_CHROOT", "CAP_KILL", "CAP_AUDIT_WRITE"],
                "effective": ["CAP_CHOWN", "CAP_KILL"],
                "permitted": ["CAP_CHOWN", "CAP_KILL", "CAP_NET_RAW"]
            },
            "rlimits": [{"type": "RLIMIT_NOFILE", "hard": 1048576, "soft": 1024}],
            "noNewPrivileges": false,
            "oomScoreAdj": 1000
        },
        "root": {"path": "rootfs"},
        "hostname": "web-pod",
        "mounts": [
            {"destination": "/proc", "type": "proc", "source": "proc", "options": ["nosuid", "noexec", "nodev"]},
            {"destination": "/dev", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "strictatime", "mode=755", "size=65536k"]},
            {"destination": "/dev/pts", "type": "devpts", "source": "devpts", "options": ["nosuid", "noexec", "newinstance", "ptmxmode=0666", "mode=0620", "gid=5"]},
            {"destination": "/dev/mqueue", "type": "mqueue", "source": "mqueue", "options": ["nosuid", "noexec", "nodev"]},
            {"destination": "/sys", "type": "sysfs", "source": "sysfs", "options": ["nosuid", "noexec", "nodev", "ro"]},
            {"destination": "/sys/fs/cgroup", "type": "cgroup", "source": "cgroup", "options": ["nosuid", "noexec", "nodev", "relatime", "ro"]},
            {"destination": "/etc/hosts", "type": "bind", "source": "/var/lib/containerd/sandboxes/s1/hosts", "options": ["rbind", "rprivate", "rw"]},
            {"destination": "/dev/termination-log", "type": "bind", "source": "/var/lib/kubelet/pods/p/c/term", "options": ["rbind", "rprivate", "rw"]},
            {"destination": "/dev/shm", "type": "bind", "source": "/run/containerd/sandboxes/s1/shm", "options": ["rbind", "ro", "nosuid", "nodev", "noexec"]},
            {"destination": "/tmp/scratch", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "mode=1777", "size=65536k"]}
        ],
        "annotations": {
            "io.kubernetes.cri.container-type": "container",
            "io.kubernetes.cri.sandbox-id": "s1"
        },
        "linux": {
            "resources": {
                "devices": [{"allow": false, "access": "rwm"}],
                "memory": {"limit": 134217728},
                "cpu": {"shares": 512, "quota": 50000, "period": 100000}
            },
            "cgroupsPath": "/kubepods/besteffort/podpod-uid-1/c1",
            "namespaces": [
                {"type": "pid"},
                {"type": "ipc", "path": "/proc/42/ns/ipc"},
                {"type": "uts", "path": "/proc/42/ns/uts"},
                {"type": "mount"},
                {"type": "network", "path": "/proc/42/ns/net"}
            ],
            "maskedPaths": ["/proc/acpi", "/proc/kcore", "/sys/firmware"],
            "readonlyPaths": ["/proc/bus", "/proc/sys//", "/proc/sysrq-trigger"],
            "seccomp": {"defaultAction": "SCMP_ACT_ERRNO", "architectures": ["SCMP_ARCH_X86_64"],
                        "syscalls": [{"names": ["read", "write", "exit_group"], "action": "SCMP_ACT_ALLOW"}]},
            "unknownProperty": {"ignored": true}
        },
        "aPropertyNoRuntimeKnows": 7
    })
}

fn checked(value: &Value) -> Result<SpecView, Error> {
    let spec: Spec = serde_json::from_value(value.clone()).unwrap();
    check(
        &spec,
        CheckContext {
            id: "c1",
            bundle: Path::new("/bundles/c1"),
            systemd_cgroup: false,
        },
    )
}

fn refusal(value: &Value) -> String {
    checked(value).unwrap_err().to_string()
}

fn with(mut base: Value, pointer: &str, v: Value) -> Value {
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let target = if parent.is_empty() {
        &mut base
    } else {
        base.pointer_mut(parent).unwrap()
    };
    target.as_object_mut().unwrap().insert(key.to_owned(), v);
    base
}

#[test]
fn a_cri_application_spec_plans_its_container() {
    let view = checked(&cri_application()).unwrap();
    assert_eq!(view.root, PathBuf::from("/bundles/c1/rootfs"));
    assert!(!view.readonly);
    assert_eq!(
        view.process.groups,
        vec![0, 1, 2, 3, 4, 6, 10, 11, 20, 26, 27]
    );
    assert_eq!(view.process.oom_score_adj, Some(1000));
    assert_eq!(
        view.process.rlimits,
        vec![Rlimit {
            resource: 7,
            soft: 1024,
            hard: 1_048_576
        }]
    );
    let caps = view.process.capabilities.unwrap();
    assert_eq!(caps.effective, (1 << 0) | (1 << 5));
    assert_eq!(caps.permitted, (1 << 0) | (1 << 5) | (1 << 13));
    assert_eq!(caps.bounding.count_ones(), 14);
    assert_eq!(caps.ambient, 0);
    assert_eq!(
        view.namespaces.network,
        Ns::Path("/proc/42/ns/net".to_owned())
    );
    assert_eq!(view.namespaces.ipc, Ns::Path("/proc/42/ns/ipc".to_owned()));
    assert_eq!(view.namespaces.uts, Ns::Path("/proc/42/ns/uts".to_owned()));
    assert_eq!(view.namespaces.user, UserNamespace::None);
    let trees = view
        .mounts
        .iter()
        .filter(|m| m.kind == MountKind::SentryTree)
        .count();
    assert_eq!(trees, 6);
    let shm = view
        .mounts
        .iter()
        .find(|m| m.destination == "/dev/shm")
        .unwrap();
    assert!(matches!(
        shm.kind,
        MountKind::Bind {
            recursive: true,
            ..
        }
    ));
    assert_eq!(shm.flags.letters(), "rsdx");
    let scratch = view
        .mounts
        .iter()
        .find(|m| m.destination == "/tmp/scratch")
        .unwrap();
    assert_eq!(
        scratch.kind,
        MountKind::Tmpfs {
            data: "mode=1777,size=65536k".to_owned()
        }
    );
    assert_eq!(scratch.index, 9);
    assert_eq!(view.cgroups_path, "/kubepods/besteffort/podpod-uid-1/c1");
    assert_eq!(view.resources.len(), 4);
    assert_eq!(view.readonly_paths[1], "/proc/sys");
    assert!(view.seccomp.as_ref().unwrap().is_whole());
    assert!(!view.sandbox);
    assert_eq!(view.hostname.as_deref(), Some("web-pod"));
    assert_eq!(view.process.cwd, "/");
}

#[test]
fn the_sandbox_annotation_in_both_forms() {
    for key in SANDBOX_ANNOTATIONS {
        let spec = with(cri_application(), "/annotations", json!({ key: "sandbox" }));
        assert!(checked(&spec).unwrap().sandbox, "{key}");
    }
    let spec = with(
        cri_application(),
        "/annotations",
        json!({"io.kubernetes.cri.container-type": "container"}),
    );
    assert!(!checked(&spec).unwrap().sandbox);
}

#[test]
fn a_net_sysctl_needs_a_network_namespace_of_its_own() {
    let mut spec = with(
        cri_application(),
        "/linux/sysctl",
        json!({"net.ipv4.ip_unprivileged_port_start": "0"}),
    );
    // A joined one serves.
    assert_eq!(
        checked(&spec).unwrap().sysctls,
        vec![(
            "net.ipv4.ip_unprivileged_port_start".to_owned(),
            "0".to_owned()
        )]
    );
    let namespaces = spec
        .pointer_mut("/linux/namespaces")
        .unwrap()
        .as_array_mut()
        .unwrap();
    namespaces.retain(|n| n["type"] != "network");
    assert!(refusal(&spec).contains("linux.sysctl needs a network namespace"));
    let spec = with(
        cri_application(),
        "/linux/sysctl",
        json!({"kernel.shmmax": "1"}),
    );
    assert!(refusal(&spec).contains("kernel.shmmax"));
    let spec = with(cri_application(), "/linux/sysctl", json!({"net.a/b": "1"}));
    assert!(refusal(&spec).contains("net.a/b"));
}

#[test]
fn an_option_that_holds_a_comma_is_refused() {
    let mut spec = cri_application();
    spec["mounts"][9]["options"] = json!(["mode=1777,size=1m"]);
    assert!(refusal(&spec).contains("holds a comma"));
}

#[test]
fn an_unknown_property_is_ignored() {
    let spec = with(cri_application(), "/process/somethingNew", json!([1, 2]));
    checked(&spec).unwrap();
}

#[test]
fn each_refusal_names_its_property() {
    let base = cri_application;
    let cases: Vec<(Value, &str)> = vec![
        (
            with(base(), "/ociVersion", json!("2.0.0")),
            "ociVersion 2.0.0 is not 1.x",
        ),
        (with(base(), "/root", json!({})), "root.path is required"),
        (with(base(), "/process/args", json!([])), "process.args"),
        (
            with(base(), "/process/commandLine", json!("x")),
            "process.commandLine",
        ),
        (
            with(base(), "/process/apparmorProfile", json!("p")),
            "process.apparmorProfile",
        ),
        (
            with(base(), "/process/selinuxLabel", json!("l")),
            "process.selinuxLabel",
        ),
        (
            with(
                base(),
                "/process/ioPriority",
                json!({"class": "IOPRIO_CLASS_RT"}),
            ),
            "process.ioPriority",
        ),
        (
            with(
                base(),
                "/process/scheduler",
                json!({"policy": "SCHED_FIFO"}),
            ),
            "process.scheduler",
        ),
        (
            with(base(), "/process/execCPUAffinity", json!({"initial": "0"})),
            "process.execCPUAffinity",
        ),
        (
            with(base(), "/process/cwd", json!("relative")),
            "process.cwd relative is not absolute",
        ),
        (
            with(
                base(),
                "/process/capabilities/bounding",
                json!(["CAP_NOPE"]),
            ),
            "unknown capability \"CAP_NOPE\"",
        ),
        (
            with(
                base(),
                "/process/capabilities/effective",
                json!(["CAP_SYS_ADMIN"]),
            ),
            "effective capability",
        ),
        (
            with(
                base(),
                "/process/capabilities/ambient",
                json!(["CAP_CHOWN"]),
            ),
            "ambient capability",
        ),
        (
            with(
                base(),
                "/process/rlimits",
                json!([{"type": "RLIMIT_NOPE", "hard": 1, "soft": 1}]),
            ),
            "RLIMIT_NOPE",
        ),
        (
            with(
                base(),
                "/process/rlimits",
                json!([{"type": "RLIMIT_CORE", "hard": 1, "soft": 2}]),
            ),
            "soft limit above",
        ),
        (
            with(base(), "/process/oomScoreAdj", json!(1001)),
            "oomScoreAdj 1001",
        ),
        (
            with(
                base(),
                "/hooks",
                json!({"prestart": [{"path": "/bin/true"}]}),
            ),
            "hooks.prestart",
        ),
        (
            with(base(), "/linux/timeOffsets", json!({})),
            "linux.timeOffsets",
        ),
        (
            with(base(), "/linux/netDevices", json!({})),
            "linux.netDevices",
        ),
        (with(base(), "/linux/intelRdt", json!({})), "linux.intelRdt"),
        (
            with(base(), "/linux/memoryPolicy", json!({})),
            "linux.memoryPolicy",
        ),
        (
            with(base(), "/linux/mountLabel", json!("l")),
            "linux.mountLabel",
        ),
        (
            with(base(), "/linux/personality", json!({"domain": "LINUX32"})),
            "linux.personality",
        ),
        (
            with(base(), "/linux/rootfsPropagation", json!("shared")),
            "linux.rootfsPropagation shared",
        ),
        (
            with(base(), "/linux/devices", json!([{"path": "/dev/fuse"}])),
            "/dev/fuse",
        ),
        (
            with(base(), "/linux/cgroupsPath", json!("/..")),
            "linux.cgroupsPath",
        ),
        (
            with(
                base(),
                "/linux/resources/hugepageLimits",
                json!([{"pageSize": "2MB", "limit": 4}]),
            ),
            "hugepageLimits",
        ),
        (
            with(
                base(),
                "/linux/namespaces",
                json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}]),
            ),
            "the host's uts namespace",
        ),
        (
            with(
                base(),
                "/linux/namespaces",
                json!([{"type": "pid"}, {"type": "mount"}, {"type": "uts"}]),
            ),
            "the host's ipc namespace",
        ),
        (
            with(
                base(),
                "/linux/namespaces",
                json!([{"type": "mount"}, {"type": "ipc"}, {"type": "uts"}]),
            ),
            "the host's pid namespace",
        ),
        (
            with(
                base(),
                "/linux/namespaces",
                json!([{"type": "pid", "path": "/proc/1/ns/pid"}]),
            ),
            "a sentry cannot join another container's processes",
        ),
        (
            with(
                base(),
                "/linux/namespaces",
                json!([{"type": "pid"}, {"type": "pid"}]),
            ),
            "named twice",
        ),
        (
            with(
                base(),
                "/linux/namespaces",
                json!([{"type": "pid"}, {"type": "other"}]),
            ),
            "unknown namespace type",
        ),
        (
            with(
                base(),
                "/linux/namespaces",
                json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}, {"type": "time"}]),
            ),
            "time namespace",
        ),
        (
            with(
                base(),
                "/linux/namespaces",
                json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}, {"type": "cgroup", "path": "/x"}]),
            ),
            "cgroup namespace /x",
        ),
    ];
    for (spec, text) in cases {
        let got = refusal(&spec);
        assert!(got.contains(text), "{got} does not hold {text}");
    }
    let systemd = checked_with_systemd(&base()).unwrap_err().to_string();
    assert_eq!(
        systemd,
        "--systemd-cgroup: the guest runs no systemd; use cgroupfs"
    );
}

fn checked_with_systemd(value: &Value) -> Result<SpecView, Error> {
    let spec: Spec = serde_json::from_value(value.clone()).unwrap();
    check(
        &spec,
        CheckContext {
            id: "c1",
            bundle: Path::new("/b"),
            systemd_cgroup: true,
        },
    )
}

#[test]
fn the_first_failure_in_order_is_the_error() {
    // A bad process and a bad hook: the process comes first.
    let spec = with(
        with(cri_application(), "/hooks", json!({"poststop": [{}]})),
        "/process/oomScoreAdj",
        json!(-1001),
    );
    assert!(refusal(&spec).contains("oomScoreAdj"));
    // A bad mount and a bad seccomp profile: the mount comes first.
    let mut spec = with(
        cri_application(),
        "/linux/seccomp",
        json!({"defaultAction": "SCMP_ACT_NOTIFY"}),
    );
    spec["mounts"][9]["options"] = json!(["bogus"]);
    assert!(refusal(&spec).contains("option bogus"));
}

#[test]
fn user_namespaces_plan_by_their_table() {
    let maps = json!([{"containerID": 0, "hostID": 131072, "size": 65536}]);
    let base = |ns: Value| {
        let spec = with(cri_application(), "/linux/namespaces", ns);
        with(
            with(spec, "/linux/uidMappings", maps.clone()),
            "/linux/gidMappings",
            maps.clone(),
        )
    };
    let joined = checked(&base(
        json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"},
        {"type": "user", "path": "/proc/42/ns/user"}]),
    ))
    .unwrap();
    let one = vec![IdMap::new(0, 131_072, 65_536)];
    assert_eq!(
        joined.namespaces.user,
        UserNamespace::Join {
            path: "/proc/42/ns/user".to_owned(),
            expect: Some((one.clone(), one.clone())),
        }
    );
    let new = checked(&base(json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}, {"type": "user"}])))
        .unwrap();
    assert_eq!(
        new.namespaces.user,
        UserNamespace::New {
            uid: one.clone(),
            gid: one.clone()
        }
    );
    // A volume with the same maps carries them; idmap with no maps takes the container's.
    let mut spec = base(
        json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}, {"type": "user"}]),
    );
    spec["mounts"][7] = json!({"destination": "/v", "type": "bind", "source": "/s", "options": ["rbind"],
        "uidMappings": maps.clone(), "gidMappings": maps.clone()});
    spec["mounts"][8] =
        json!({"destination": "/w", "type": "bind", "source": "/s", "options": ["idmap"]});
    let view = checked(&spec).unwrap();
    assert_eq!(view.mapped_binds().count(), 1);
    assert!(matches!(
        view.mounts[8].kind,
        MountKind::Bind {
            mapping: Mapping::Container,
            ..
        }
    ));

    let refused_cases = [
        (
            with(
                with(cri_application(), "/linux/uidMappings", maps.clone()),
                "/linux/gidMappings",
                maps.clone(),
            ),
            "need a user namespace",
        ),
        (
            with(
                cri_application(),
                "/linux/namespaces",
                json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}, {"type": "user"}]),
            ),
            "a new user namespace needs",
        ),
        (
            with(
                with(
                    base(
                        json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}, {"type": "user"}]),
                    ),
                    "/linux/uidMappings",
                    json!([{"containerID": 0, "hostID": 100000, "size": 1000}]),
                ),
                "/linux/gidMappings",
                json!([{"containerID": 0, "hostID": 100000, "size": 1000}]),
            ),
            "does not map 65533",
        ),
        (
            with(
                base(
                    json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}, {"type": "user"}]),
                ),
                "/linux/uidMappings",
                json!([{"containerID": 0, "hostID": 1, "size": 0}]),
            ),
            "maps no ID",
        ),
        (
            with(
                base(
                    json!([{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}, {"type": "user"}]),
                ),
                "/linux/uidMappings",
                json!([{"containerID": 0, "hostID": 4294967295u64, "size": 2}]),
            ),
            "passes the last ID",
        ),
    ];
    for (spec, text) in refused_cases {
        let got = refusal(&spec);
        assert!(got.contains(text), "{got} does not hold {text}");
    }
    // A tmpfs with a mapping, and ridmap with no maps and no user namespace.
    let mut spec = cri_application();
    spec["mounts"][9]["options"] = json!(["idmap"]);
    assert!(refusal(&spec).contains("a bind alone"));
    let mut spec = cri_application();
    spec["mounts"][8]["options"] = json!(["rbind", "ridmap"]);
    assert!(refusal(&spec).contains("needs the container's user namespace"));
}

#[test]
fn defaults_of_a_minimal_spec() {
    let spec = json!({
        "root": {"path": "/abs/root", "readonly": true},
        "process": {"args": ["/bin/true"], "consoleSize": {"height": 70000, "width": 80}, "terminal": true},
        "linux": {"namespaces": [{"type": "pid"}, {"type": "mount"}, {"type": "ipc"}, {"type": "uts"}]}
    });
    let view = checked(&spec).unwrap();
    assert_eq!(view.root, PathBuf::from("/abs/root"));
    assert!(view.readonly);
    assert_eq!(view.cgroups_path, "/c1");
    assert_eq!(view.process.cwd, "/");
    assert_eq!(view.process.uid, 0);
    assert!(view.process.capabilities.is_none());
    assert_eq!(
        view.process.console_size,
        Some(TerminalSize {
            rows: 65_535,
            columns: 80
        })
    );
    assert!(view.process.terminal);
    assert_eq!(view.namespaces.network, Ns::Absent);
    assert!(view.seccomp.is_none());
}
