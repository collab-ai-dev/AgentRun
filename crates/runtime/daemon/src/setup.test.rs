#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use agentrun_identity::NodeId;
use agentrun_node_config::{GuestProfile, NodeConfiguration};

use super::{
    CONNTRACK_MAX, Change, EVERY_GROUP, Held, HostState, KVM_MODPROBE_FILE, KvmState, LIMITS,
    MODULES, MODULES_FILE, NETWORKD, NETWORKD_FILE, Networkd, SYSCTL_FILE, SYSUSERS, UBLK_MODPROBE,
    UDEV_FILE, UDEV_RULES, advertised, apply, limits, plan, sysctl_file, sysctl_path, told, unmet,
};

fn host(value: u64) -> HostState {
    HostState {
        sysctls: LIMITS
            .iter()
            .map(|limit| (limit.key, Held::Value(value)))
            .collect(),
        ping_groups: Some(EVERY_GROUP),
        networkd: Networkd {
            installed: true,
            ..Networkd::default()
        },
        modules_load: true,
        itlb_multihit: Some("Not affected".to_owned()),
        kvm: KvmState::default(),
        accounts: true,
        ..HostState::default()
    }
}

/// `host` with one setting of its own.
fn with(mut host: HostState, key: &str, value: Held) -> HostState {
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
fn the_limits_follow_the_profile() {
    let mut configuration = NodeConfiguration::default();
    assert_eq!(limits(&configuration), LIMITS.to_vec());
    configuration.network.native.guest_profile = GuestProfile::Ipv4Only;
    assert!(
        limits(&configuration)
            .iter()
            .all(|limit| !limit.key.starts_with("net.ipv6"))
    );
    // A slot adds no neighbour, however many are kept.
    let before = limits(&configuration);
    configuration.pool.slot.high_watermark = 100_000;
    assert_eq!(limits(&configuration), before);
}

#[test]
fn a_host_below_the_limits_is_raised_and_one_above_is_kept() {
    let configuration = NodeConfiguration::default();
    let low = plan(&configuration, &host(10));
    assert_eq!(set(&low).len(), LIMITS.len());
    assert_eq!(unmet(&configuration, &host(10)).len(), LIMITS.len());
    let large = with(
        host(u64::from(u32::MAX)),
        "net.ipv4.tcp_tw_reuse",
        Held::Value(1),
    );
    let high = plan(&configuration, &large);
    assert!(set(&high).is_empty(), "a limit is never lowered");
    assert!(unmet(&configuration, &large).is_empty());
    let enough = high.kept.iter().filter(|line| line.contains("enough for"));
    assert_eq!(enough.count(), LIMITS.len());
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
    let more_than_most = |configuration: &NodeConfiguration| {
        let kept = plan(configuration, &host(10)).kept;
        kept.into_iter().find(|line| line.contains("network slots"))
    };
    assert_eq!(more_than_most(&configuration), None);
    configuration.admission.max_network_slots = 8_192;
    assert_eq!(wanted(&configuration), 2_097_152);
    assert!(
        more_than_most(&configuration)
            .unwrap()
            .contains("8192 network slots")
    );
    configuration.admission.max_network_slots = 1 << 20;
    assert_eq!(wanted(&configuration), 2_097_152);
    configuration.admission.max_network_slots = 100;
    assert_eq!(wanted(&configuration), 51_200);
    // The host's larger value stays, and so does 0, which is no limit at all.
    for held in [262_144, 0] {
        let host = with(host(10), CONNTRACK_MAX, Held::Value(held));
        let plan = plan(&configuration, &host);
        assert!(!set(&plan).contains(&CONNTRACK_MAX));
        assert_eq!(at_boot(&plan, CONNTRACK_MAX), held);
        assert!(
            !unmet(&configuration, &host)
                .iter()
                .any(|line| line.starts_with(CONNTRACK_MAX))
        );
    }
    // A table that cannot be read is set, and said to be unread; one whose module is not loaded
    // is set for the boot that loads it alone.
    let denied = Held::Unread("permission denied".to_owned());
    for (held, now, said) in [
        (denied, true, "cannot be read (permission denied)"),
        (Held::Absent, false, "is not there yet"),
    ] {
        let host = with(host(10), CONNTRACK_MAX, held);
        let plan = plan(&configuration, &host);
        assert_eq!(at_boot(&plan, CONNTRACK_MAX), 51_200);
        assert_eq!(set(&plan).contains(&CONNTRACK_MAX), now);
        let lines = unmet(&configuration, &host);
        let mut lines = lines.iter().filter(|line| line.starts_with(CONNTRACK_MAX));
        assert!(lines.next().unwrap().contains(said));
    }
}

#[test]
fn a_setting_the_kernel_does_not_have_is_left_out_and_keeps_nothing_else_from_being_set() {
    // A kernel booted without IPv6.
    let mut state = host(10);
    for (key, held) in &mut state.sysctls {
        if key.starts_with("net.ipv6") {
            *held = Held::Absent;
        }
    }
    let configuration = NodeConfiguration::default();
    let without = plan(&configuration, &state);
    assert_eq!(set(&without).len(), LIMITS.len() - 3);
    let file = without.changes.iter().find_map(|change| match change {
        Change::Install { path, content } if path == Path::new(SYSCTL_FILE) => Some(content),
        _ => None,
    });
    assert!(!file.unwrap().contains("ipv6"));
    let kept = |plan: &super::Plan| {
        let of_ipv6 = plan.kept.iter().filter(|kept| kept.contains("net.ipv6"));
        of_ipv6.count()
    };
    assert_eq!(kept(&without), 3);
    // Nothing of a setup would help: nothing is asked for.
    let lines = unmet(&configuration, &state);
    assert!(!lines.iter().any(|line| line.contains("ipv6")), "{lines:?}");
}

#[test]
fn a_setting_that_is_a_mode_is_set_to_its_value_from_above_too() {
    const REUSE: &str = "net.ipv4.tcp_tw_reuse";
    let configuration = NodeConfiguration::default();
    for held in [0, 2] {
        let host = with(host(u64::from(u32::MAX)), REUSE, Held::Value(held));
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
        assert_eq!(apply(&plan, root.path()).failed, Vec::<String>::new());
        let set = std::fs::read_to_string(&file).unwrap();
        assert_eq!(set.split_whitespace().collect::<Vec<_>>().join(" "), after);
        // One the host opened meanwhile is left.
        plan.changes = vec![Change::OpenPings];
        assert_eq!(apply(&plan, root.path()).left.len(), 1);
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
    assert!(
        without
            .kept
            .iter()
            .any(|kept| kept.contains("modules-load.d"))
    );
}

#[test]
fn networkd_and_kvm_files_are_installed_only_where_they_apply() {
    let configuration = NodeConfiguration::default();
    let all = installed(&plan(&configuration, &host(10)));
    assert!(all.contains(&PathBuf::from(NETWORKD_FILE)));
    assert!(all.contains(&PathBuf::from(KVM_MODPROBE_FILE)));
    let mut state = host(10);
    state.networkd.installed = false;
    state.itlb_multihit = Some("KVM: Mitigation: Split huge pages".to_owned());
    let some = plan(&configuration, &state);
    let files = installed(&some);
    assert!(!files.contains(&PathBuf::from(NETWORKD_FILE)));
    assert!(
        !files.contains(&PathBuf::from(KVM_MODPROBE_FILE)),
        "never on a CPU the erratum reaches"
    );
    assert!(some.kept.iter().any(|kept| kept.contains("networkd")));
    assert!(some.kept.iter().any(|kept| kept.contains("KVM keeps")));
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
            wants: Vec::new(),
        }
    };
    write(itlb, "Not affected\n");
    write("/sys/module/kvm/parameters/nx_huge_pages", "N\n");
    write("/sys/module/kvm/initstate", "live\n");
    let changed = of_kvm();
    assert_eq!(changed.changes.len(), 2, "{changed:?}");
    assert_eq!(apply(&changed, root.path()).failed, Vec::<String>::new());
    let state = HostState::read(root.path()).kvm;
    assert_eq!(state.nx_huge_pages.as_deref(), Some("never"));
    assert!(state.our_file && !state.built_in);
    assert!(!of_kvm().changes.contains(&Change::StopNxRecovery));

    // The disk moved to a host whose CPU has the erratum, before that KVM took the file.
    write(itlb, "KVM: Mitigation: Split huge pages\n");
    write("/sys/module/kvm/parameters/nx_huge_pages", "Y\n");
    assert_eq!(apply(&of_kvm(), root.path()).failed, Vec::<String>::new());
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
    assert_eq!(state.held("vm.max_map_count"), &Held::Value(10));
    assert!(state.networkd.installed && !state.networkd.runs);
    assert_eq!(state.itlb_multihit, None);
    let configuration = NodeConfiguration::default();
    let plan = plan(&configuration, &state);
    // The host raises one limit meanwhile, and lifts another: they are left as they are.
    let max_map = root.path().join("proc/sys/vm/max_map_count");
    std::fs::write(&max_map, "2000000\n").unwrap();
    let tracked = root.path().join("proc/sys/net/netfilter/nf_conntrack_max");
    std::fs::write(&tracked, "0\n").unwrap();
    let applied = apply(&plan, root.path());
    assert_eq!(applied.failed, Vec::<String>::new());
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
            .any(|left| left.starts_with("run systemd-sysusers")),
        "no program runs under a test root"
    );
    let rules = root.path().join("etc/udev/rules.d/59-agentrun.rules");
    assert_eq!(std::fs::read_to_string(&rules).unwrap(), UDEV_RULES);
    let mode = std::fs::metadata(&rules).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o644);
    assert!(
        root.path()
            .join("etc/systemd/network/05-agentrun-uplink.network")
            .exists()
    );
    assert!(
        !root
            .path()
            .join("etc/modprobe.d/agentrun-kvm.conf")
            .exists()
    );
}

/// A host under a root that lacks everything a node needs.
fn bare(root: &Path) -> impl Fn(&str, &str) {
    let root = root.to_owned();
    let write = move |path: &str, text: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    for limit in LIMITS {
        write(
            sysctl_path(limit.key)
                .strip_prefix("/")
                .unwrap()
                .to_str()
                .unwrap(),
            "10\n",
        );
    }
    write("proc/sys/net/ipv4/ping_group_range", "1\t0\n");
    write("proc/sys/net/ipv4/ip_forward", "0\n");
    write("proc/sys/net/ipv6/conf/all/forwarding", "0\n");
    write("proc/812/comm", "systemd-udevd\n");
    write("proc/813/comm", "systemd-network\n");
    write("sys/module/ublk_drv/parameters/ublks_max", "64\n");
    write(
        "sys/devices/system/cpu/vulnerabilities/itlb_multihit",
        "Not affected\n",
    );
    write("sys/module/kvm/parameters/nx_huge_pages", "Y\n");
    write("sys/module/kvm/initstate", "live\n");
    write("usr/lib/systemd/systemd-networkd", "");
    write("etc/modules-load.d/other.conf", "");
    write
}

#[test]
fn a_host_that_has_it_all_is_changed_no_more_and_is_told_so() {
    let root = tempfile::tempdir().unwrap();
    let write = bare(root.path());
    let configuration = NodeConfiguration::default();
    let first = plan(&configuration, &HostState::read(root.path()));
    let programs = |plan: &super::Plan| {
        let of = plan.changes.iter().filter_map(|change| match change {
            Change::Run { program, args, .. } => Some(format!("{program} {}", args[0])),
            _ => None,
        });
        of.collect::<Vec<_>>()
    };
    assert_eq!(
        programs(&first),
        [
            "networkctl reload",
            "systemd-sysusers /etc/sysusers.d/agentrun.conf",
            "udevadm control",
        ]
    );
    let applied = apply(&first, root.path());
    assert_eq!(applied.failed, Vec::<String>::new());
    let read = |path: &str| std::fs::read_to_string(root.path().join(path)).unwrap();
    assert_eq!(read("sys/module/ublk_drv/parameters/ublks_max"), "8192\n");
    write(
        "etc/passwd",
        "root:x:0:0::/:\nagentrun-net:x:9:9::/:\nagentrun-build:x:8:8::/:\n",
    );
    // The accounts' group is missing still, and so is only what makes it due.
    let second = plan(&configuration, &HostState::read(root.path()));
    assert_eq!(
        programs(&second),
        ["systemd-sysusers /etc/sysusers.d/agentrun.conf"]
    );
    assert_eq!(second.changes.len(), 1, "{:?}", second.changes);
    write("etc/group", "agentrun-vmm:x:7:\n");
    let state = HostState::read(root.path());
    let third = plan(&configuration, &state);
    assert!(third.is_empty(), "{:?}", third.changes);
    assert_eq!(unmet(&configuration, &state), Vec::<String>::new());
    let (lines, went_well) = told(&third, &apply(&third, root.path()), false);
    assert!(went_well);
    assert!(lines.contains(&"the host already has every setting".to_owned()));

    // A file that someone changed is put back, and the program that reads it is told.
    write(UDEV_FILE.strip_prefix('/').unwrap(), "# mine\n");
    let state = HostState::read(root.path());
    assert!(unmet(&configuration, &state)[0].contains("udevd runs"));
    assert_eq!(programs(&plan(&configuration, &state)), ["udevadm control"]);
}

#[test]
fn one_change_that_fails_keeps_no_other_from_being_made() {
    let root = tempfile::tempdir().unwrap();
    let write = bare(root.path());
    // The directory of one setting is a file, and so is the place of udev's rules.
    std::fs::remove_dir_all(root.path().join("proc/sys/net/core")).unwrap();
    std::fs::create_dir_all(root.path().join("proc/sys/net/core/somaxconn")).unwrap();
    write("proc/sys/net/core/rmem_max", "10\n");
    write("etc/udev", "");
    let configuration = NodeConfiguration::default();
    let plan = plan(&configuration, &HostState::read(root.path()));
    let applied = apply(&plan, root.path());
    assert_eq!(applied.failed.len(), 2, "{:?}", applied.failed);
    assert!(applied.failed[0].starts_with("set net.core.somaxconn"));
    assert!(applied.failed[1].starts_with("install /etc/udev/rules.d/59-agentrun.rules"));
    let reload = applied.left.iter().find(|left| left.contains("udevadm"));
    assert!(reload.unwrap().contains("was not installed"));
    let max = std::fs::read_to_string(root.path().join("proc/sys/net/core/rmem_max"));
    assert_eq!(max.unwrap(), "4194304\n");
    let (lines, went_well) = told(&plan, &applied, false);
    assert!(!went_well);
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("failed: set net.core.somaxconn"))
    );
}

#[test]
fn what_is_only_asked_for_is_told_and_not_done() {
    let root = tempfile::tempdir().unwrap();
    drop(bare(root.path()));
    let plan = plan(&NodeConfiguration::default(), &HostState::read(root.path()));
    let (lines, _) = told(&plan, &super::Applied::default(), true);
    assert!(lines.contains(&"would set vm.max_map_count from 10 to 1048576".to_owned()));
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("would "))
            .count(),
        plan.changes.len()
    );
}

#[test]
fn forwarding_is_left_to_the_operator_with_the_lines_that_turn_it_on() {
    let root = tempfile::tempdir().unwrap();
    let write = bare(root.path());
    let mut configuration = NodeConfiguration::default();
    let wants = |configuration: &NodeConfiguration| {
        plan(configuration, &HostState::read(root.path())).wants
    };
    assert_eq!(
        wants(&configuration),
        Vec::<String>::new(),
        "no network of its own"
    );
    configuration.network.native.enabled = true;
    let both = wants(&configuration);
    assert_eq!(both.len(), 3, "{both:?}");
    assert!(both[0].ends_with("sysctl -w net.ipv4.ip_forward=1"));
    assert!(both[1].ends_with("sysctl -w net.ipv6.conf.all.forwarding=1"));
    // A default route out of an advertisement ends once the host forwards.
    let zero = "0".repeat(32);
    let route = |flags: &str, length: &str, link: &str| {
        format!(
            "{zero} {length} {zero} 00 fe80{} 00000400 00000001 00000000 {flags} {link}\n",
            "0".repeat(28)
        )
    };
    let routes = route("00450003", "00", "eno1.7")
        + &route("00000003", "00", "eno2")
        + &route("00040001", "40", "eno3");
    assert_eq!(advertised(&routes), ["eno1.7"]);
    write("proc/net/ipv6_route", &routes);
    let told = &wants(&configuration)[1];
    let first = told
        .find("sysctl -w net.ipv6.conf.eno1/7.accept_ra=2")
        .unwrap();
    assert!(first < told.find("net.ipv6.conf.all.forwarding=1").unwrap());
    write("proc/sys/net/ipv4/ip_forward", "1\n");
    write("proc/sys/net/ipv6/conf/all/forwarding", "1\n");
    assert_eq!(wants(&configuration), Vec::<String>::new());
}

#[test]
fn an_uplink_that_networkd_manages_is_named() {
    let root = tempfile::tempdir().unwrap();
    let write = bare(root.path());
    for (link, index, state) in [
        ("ava1b0000000000", "7", "configured"),
        ("avc2d0000000000", "8", "unmanaged"),
        ("eno1", "2", "configured"),
    ] {
        write(
            &format!("sys/class/net/{link}/ifindex"),
            &format!("{index}\n"),
        );
        write(
            &format!("run/systemd/netif/links/{index}"),
            &format!("# private\nADMIN_STATE={state}\nOPER_STATE=routable\n"),
        );
    }
    let state = HostState::read(root.path());
    assert_eq!(state.networkd.manages, ["ava1b0000000000"]);
    let configuration = NodeConfiguration::default();
    let named = |lines: Vec<String>| lines.iter().any(|line| line.contains("ava1b0000000000"));
    assert!(named(unmet(&configuration, &state)));
    assert!(named(plan(&configuration, &state).kept));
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
    assert_eq!(shipped("05-agentrun-uplink.network"), NETWORKD);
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
