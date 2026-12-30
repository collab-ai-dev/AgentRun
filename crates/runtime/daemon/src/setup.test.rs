#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use agentrun_identity::NodeId;
use agentrun_node_config::{GuestProfile, NodeConfiguration};

use super::{
    CONNTRACK_MAX, Change, EVERY_GROUP, HostState, KVM_MODPROBE_FILE, KvmState, LIMITS, MODULES,
    MODULES_FILE, NETWORKD, NETWORKD_FILE, SYSCTL_FILE, SYSUSERS, UBLK_MODPROBE, UDEV_RULES, apply,
    limits, plan, sysctl_file, sysctl_path, unmet,
};

fn host(value: u64) -> HostState {
    HostState {
        sysctls: LIMITS
            .iter()
            .map(|limit| (limit.key, Some(value)))
            .collect(),
        ping_groups: Some(EVERY_GROUP),
        networkd: true,
        modules_load: true,
        itlb_multihit: Some("Not affected".to_owned()),
        kvm: KvmState::default(),
    }
}

/// `host` with one setting of its own.
fn with(mut host: HostState, key: &str, value: Option<u64>) -> HostState {
    let held = host.sysctls.iter_mut().find(|(held, _)| *held == key);
    held.unwrap().1 = value;
    host
}

/// What the file for the next boot says of a setting.
fn at_boot(plan: &super::Plan, key: &str) -> u64 {
    let content = plan.changes.iter().find_map(|change| match change {
        Change::Install { path, content } if path == Path::new(SYSCTL_FILE) => Some(content),
        _ => None,
    });
    let line = content.unwrap().lines().find(|line| line.starts_with(key));
    line.unwrap().rsplit(' ').next().unwrap().parse().unwrap()
}

fn set(plan: &super::Plan) -> Vec<&'static str> {
    plan.changes
        .iter()
        .filter_map(|change| match change {
            Change::Set { limit, .. } => Some(limit.key),
            _ => None,
        })
        .collect()
}

fn installed(plan: &super::Plan) -> Vec<PathBuf> {
    plan.changes
        .iter()
        .filter_map(|change| match change {
            Change::Install { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_limits_follow_the_profile_and_the_slot_stock() {
    let mut configuration = NodeConfiguration::default();
    assert_eq!(limits(&configuration), LIMITS.to_vec());
    configuration.network.native.guest_profile = GuestProfile::Ipv4Only;
    assert!(
        limits(&configuration)
            .iter()
            .all(|limit| !limit.key.starts_with("net.ipv6"))
    );
    configuration.pool.slot.high_watermark = 100_000;
    let hard = limits(&configuration)
        .into_iter()
        .find(|limit| limit.key == "net.ipv4.neigh.default.gc_thresh3")
        .unwrap();
    assert_eq!(
        hard.wanted, 101_024,
        "the host's own entries and the whole stock"
    );
}

#[test]
fn a_host_below_the_limits_is_raised_and_one_above_is_kept() {
    let configuration = NodeConfiguration::default();
    let low = plan(&configuration, &host(10));
    assert_eq!(set(&low).len(), LIMITS.len());
    assert_eq!(unmet(&configuration, &host(10)).len(), LIMITS.len());
    let large = with(host(u64::from(u32::MAX)), "net.ipv4.tcp_tw_reuse", Some(1));
    let high = plan(&configuration, &large);
    assert!(set(&high).is_empty(), "a limit is never lowered");
    assert!(unmet(&configuration, &large).is_empty());
    // The groups that may ping with them.
    assert_eq!(high.kept.len(), LIMITS.len() + 1);
    // The file for the next boot never holds less than the host now.
    assert_eq!(at_boot(&high, "vm.max_map_count"), u64::from(u32::MAX));
}

#[test]
fn the_connection_table_follows_the_slots_up_to_what_the_hash_carries() {
    let mut configuration = NodeConfiguration::default();
    let wanted = |configuration: &NodeConfiguration| {
        let limits = limits(configuration);
        let limit = limits.iter().find(|limit| limit.key == CONNTRACK_MAX);
        limit.unwrap().wanted
    };
    assert_eq!(wanted(&configuration), 2_097_152);
    assert_eq!(plan(&configuration, &host(10)).kept.len(), 1);
    configuration.admission.max_network_slots = 8_192;
    assert_eq!(wanted(&configuration), 2_097_152);
    let kept = plan(&configuration, &host(10)).kept;
    assert!(kept[1].contains("8192 network slots"), "{kept:?}");
    configuration.admission.max_network_slots = 1 << 20;
    assert_eq!(wanted(&configuration), 2_097_152);
    configuration.admission.max_network_slots = 100;
    assert_eq!(wanted(&configuration), 51_200);
    // The host's larger value stays, and so does 0, which is no limit at all.
    for held in [262_144, 0] {
        let host = with(host(10), CONNTRACK_MAX, Some(held));
        let plan = plan(&configuration, &host);
        assert!(!set(&plan).contains(&CONNTRACK_MAX));
        assert_eq!(at_boot(&plan, CONNTRACK_MAX), held);
        assert!(
            !unmet(&configuration, &host)
                .iter()
                .any(|line| line.starts_with(CONNTRACK_MAX))
        );
    }
    // A table that cannot be read is set, and said to be unread.
    let unread = with(host(10), CONNTRACK_MAX, None);
    assert_eq!(
        at_boot(&plan(&configuration, &unread), CONNTRACK_MAX),
        51_200
    );
    let lines = unmet(&configuration, &unread);
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with(CONNTRACK_MAX) && line.contains("cannot be read"))
    );
}

#[test]
fn a_setting_that_is_a_mode_is_set_to_its_value_from_above_too() {
    const REUSE: &str = "net.ipv4.tcp_tw_reuse";
    let configuration = NodeConfiguration::default();
    for held in [0, 2] {
        let host = with(host(u64::from(u32::MAX)), REUSE, Some(held));
        let plan = plan(&configuration, &host);
        assert_eq!(set(&plan), [REUSE]);
        assert_eq!(at_boot(&plan, REUSE), 1);
    }
}

/// A host whose groups may ping keeps its own choice, at the next boot too.
#[test]
fn every_group_may_ping_where_none_may() {
    const KEY: &str = "proc/sys/net/ipv4/ping_group_range";
    let configuration = NodeConfiguration::default();
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join(KEY);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    for (held, after) in [
        ("1\t0\n", "0 2147483647"),
        ("100\t200\n", "100 200"),
        ("0\t2147483647\n", "0 2147483647"),
    ] {
        std::fs::write(&file, held).unwrap();
        let mut state = host(u64::from(u32::MAX));
        state.ping_groups = HostState::read(root.path()).ping_groups;
        let none = held.starts_with('1') && held.ends_with("0\n") && !held.starts_with("100");
        assert_eq!(state.ping_groups.is_none(), none, "{held}");
        let warned = unmet(&configuration, &state);
        let warned = warned.iter().any(|line| line.contains("ping_group_range"));
        assert_eq!(warned, none, "{held}");
        let mut plan = plan(&configuration, &state);
        assert_eq!(plan.changes.contains(&Change::OpenPings), none, "{held}");
        let line = format!("net.ipv4.ping_group_range = {after}\n");
        assert!(plan.changes.iter().any(|change| matches!(
            change,
            Change::Install { content, .. } if content.ends_with(&line)
        )));
        plan.changes.retain(|change| *change == Change::OpenPings);
        apply(&plan, root.path()).unwrap();
        let set = std::fs::read_to_string(&file).unwrap();
        assert_eq!(set.split_whitespace().collect::<Vec<_>>().join(" "), after);
        // One the host opened meanwhile is left.
        plan.changes = vec![Change::OpenPings];
        assert_eq!(apply(&plan, root.path()).unwrap().left.len(), 1);
    }
}

#[test]
fn the_modules_file_is_installed_where_the_host_reads_one() {
    let configuration = NodeConfiguration::default();
    let mut state = host(10);
    assert!(installed(&plan(&configuration, &state)).contains(&PathBuf::from(MODULES_FILE)));
    state.modules_load = false;
    let without = plan(&configuration, &state);
    assert!(!installed(&without).contains(&PathBuf::from(MODULES_FILE)));
    assert_eq!(without.kept.len(), 2);
}

#[test]
fn networkd_and_kvm_files_are_installed_only_where_they_apply() {
    let configuration = NodeConfiguration::default();
    let all = installed(&plan(&configuration, &host(10)));
    assert!(all.contains(&PathBuf::from(NETWORKD_FILE)));
    assert!(all.contains(&PathBuf::from(KVM_MODPROBE_FILE)));
    let mut state = host(10);
    state.networkd = false;
    state.itlb_multihit = Some("KVM: Mitigation: Split huge pages".to_owned());
    let some = plan(&configuration, &state);
    let files = installed(&some);
    assert!(!files.contains(&PathBuf::from(NETWORKD_FILE)));
    assert!(
        !files.contains(&PathBuf::from(KVM_MODPROBE_FILE)),
        "never on a CPU the erratum reaches"
    );
    assert_eq!(some.kept.len(), 3);
    state.itlb_multihit = None;
    assert!(!installed(&plan(&configuration, &state)).contains(&PathBuf::from(KVM_MODPROBE_FILE)));
}

#[test]
fn kvm_is_set_now_where_its_cpu_allows_it_and_our_file_goes_where_it_does_not() {
    let root = tempfile::tempdir().unwrap();
    let at = |path: &str| root.path().join(path.strip_prefix('/').unwrap());
    let write = |path: &str, text: &str| {
        std::fs::create_dir_all(at(path).parent().unwrap()).unwrap();
        std::fs::write(at(path), text).unwrap();
    };
    let itlb = "/sys/devices/system/cpu/vulnerabilities/itlb_multihit";
    let configuration = NodeConfiguration::default();
    // The settings of KVM alone: the rest has its own tests.
    let of_kvm = || {
        let whole = plan(&configuration, &HostState::read(root.path()));
        let changes = whole.changes.into_iter().filter(|change| {
            matches!(change, Change::StopNxRecovery | Change::Remove { .. })
                || matches!(change, Change::Install { path, .. } if path == Path::new(KVM_MODPROBE_FILE))
        });
        super::Plan {
            changes: changes.collect(),
            kept: (whole.kept.into_iter())
                .filter(|kept| kept.contains("KVM"))
                .collect(),
        }
    };
    write(itlb, "Not affected\n");
    write("/sys/module/kvm/parameters/nx_huge_pages", "N\n");
    write("/sys/module/kvm/initstate", "live\n");
    let changed = of_kvm();
    assert_eq!(changed.changes.len(), 2, "{changed:?}");
    apply(&changed, root.path()).unwrap();
    let state = HostState::read(root.path()).kvm;
    assert_eq!(state.nx_huge_pages.as_deref(), Some("never"));
    assert!(state.our_file && !state.built_in);
    assert!(!of_kvm().changes.contains(&Change::StopNxRecovery));

    // The disk moved to a host whose CPU has the erratum, before that KVM took the file.
    write(itlb, "KVM: Mitigation: Split huge pages\n");
    write("/sys/module/kvm/parameters/nx_huge_pages", "Y\n");
    apply(&of_kvm(), root.path()).unwrap();
    assert!(!at(KVM_MODPROBE_FILE).exists());
    assert_eq!(of_kvm().changes, []);
    // The operator is told of a KVM that took it already.
    write("/sys/module/kvm/parameters/nx_huge_pages", "never\n");
    assert!(of_kvm().kept[0].contains("a guest can stop this host"));
    // A file of somebody else's stays.
    write(KVM_MODPROBE_FILE, "options kvm nx_huge_pages=never\n");
    assert_eq!(of_kvm().changes, []);

    // A KVM of the kernel itself reads no module file.
    std::fs::remove_file(at(KVM_MODPROBE_FILE)).unwrap();
    std::fs::remove_file(at("/sys/module/kvm/initstate")).unwrap();
    write(itlb, "Not affected\n");
    write("/sys/module/kvm/parameters/nx_huge_pages", "Y\n");
    let built_in = of_kvm();
    assert_eq!(built_in.changes, [Change::StopNxRecovery]);
    assert!(built_in.kept[0].contains("command line"), "{built_in:?}");
}

#[test]
fn a_plan_is_applied_under_a_root_and_never_lowers_a_limit() {
    let root = tempfile::tempdir().unwrap();
    for limit in LIMITS {
        let path = root
            .path()
            .join(sysctl_path(limit.key).strip_prefix("/").unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "10\n").unwrap();
    }
    std::fs::create_dir_all(root.path().join("etc/modules-load.d")).unwrap();
    std::fs::create_dir_all(root.path().join("usr/lib/systemd")).unwrap();
    std::fs::write(root.path().join("usr/lib/systemd/systemd-networkd"), "").unwrap();
    let state = HostState::read(root.path());
    assert_eq!(state.value("vm.max_map_count"), Some(10));
    assert!(state.networkd);
    assert_eq!(state.itlb_multihit, None);
    let configuration = NodeConfiguration::default();
    let plan = plan(&configuration, &state);
    // The host raises one limit meanwhile, and lifts another: they are left as they are.
    let max_map = root.path().join("proc/sys/vm/max_map_count");
    std::fs::write(&max_map, "2000000\n").unwrap();
    let tracked = root.path().join("proc/sys/net/netfilter/nf_conntrack_max");
    std::fs::write(&tracked, "0\n").unwrap();
    let applied = apply(&plan, root.path()).unwrap();
    assert_eq!(std::fs::read_to_string(&max_map).unwrap(), "2000000\n");
    assert_eq!(std::fs::read_to_string(&tracked).unwrap(), "0\n");
    let reuse = root.path().join("proc/sys/net/ipv4/tcp_tw_reuse");
    assert_eq!(std::fs::read_to_string(reuse).unwrap(), "1\n");
    let modules = root.path().join("etc/modules-load.d/agentrun.conf");
    assert_eq!(std::fs::read_to_string(modules).unwrap(), MODULES);
    assert_eq!(
        std::fs::read_to_string(root.path().join("proc/sys/net/core/somaxconn")).unwrap(),
        "4096\n"
    );
    assert!(
        applied
            .left
            .iter()
            .any(|left| left.contains("vm.max_map_count"))
    );
    assert!(
        applied
            .left
            .iter()
            .any(|left| left.starts_with("run udevadm")),
        "no program runs under a test root"
    );
    let rules = root.path().join("etc/udev/rules.d/59-agentrun.rules");
    assert_eq!(std::fs::read_to_string(&rules).unwrap(), UDEV_RULES);
    let mode = std::fs::metadata(&rules).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o644);
    assert!(
        root.path()
            .join("etc/systemd/network/10-agentrun-uplink.network")
            .exists()
    );
    assert!(
        !root
            .path()
            .join("etc/modprobe.d/agentrun-kvm.conf")
            .exists()
    );
}

fn shipped(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../deploy/systemd")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn the_shipped_host_files_are_the_ones_setup_installs() {
    let values: Vec<(&str, u64)> = LIMITS
        .iter()
        .map(|limit| (limit.key, limit.wanted))
        .collect();
    assert_eq!(
        shipped("90-agentrun.conf"),
        sysctl_file(&values, EVERY_GROUP)
    );
    assert_eq!(shipped("agentrun-modules.conf"), MODULES);
    assert_eq!(shipped("agentrun-ublk.conf"), UBLK_MODPROBE);
    assert_eq!(shipped("10-agentrun-uplink.network"), NETWORKD);
    assert_eq!(shipped("59-agentrun.rules"), UDEV_RULES);
    assert_eq!(shipped("agentrun.sysusers.conf"), SYSUSERS);
}

/// Whether `name` matches a udev or networkd glob of `?` and literal characters.
fn matches(glob: &str, name: &str) -> bool {
    glob.len() == name.len()
        && glob
            .chars()
            .zip(name.chars())
            .all(|(g, n)| g == '?' || g == n)
}

#[test]
fn the_uplink_glob_matches_every_node_s_uplink_root_end_and_no_tap() {
    for node in ["node1", "n-2", "a-much-longer-node-name"] {
        let names = agentrun_net::HostNames::new(NodeId::parse(node).unwrap());
        let uplink = names.uplink_root().to_string();
        assert!(matches("av???0000000000", &uplink), "{uplink}");
        assert!(NETWORKD.contains("Name=av???0000000000"));
        assert!(UDEV_RULES.contains("KERNEL==\"av???0000000000\""));
        let tap = names.sandbox_tap(&sandbox(), 1).to_string();
        assert!(!matches("av???0000000000", &tap), "{tap}");
    }
}

fn sandbox() -> agentrun_identity::SandboxId {
    use agentrun_identity::{NodeTag, SandboxId, TenantId, Uuid};
    SandboxId::from_uuid(
        TenantId::from_value(1).unwrap(),
        Uuid::now_v7(),
        NodeTag::from_value(42).unwrap(),
    )
}
