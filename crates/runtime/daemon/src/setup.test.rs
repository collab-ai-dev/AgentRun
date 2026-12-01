#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use agentrun_identity::NodeId;
use agentrun_node_config::{GuestProfile, NodeConfiguration};

use super::{
    Change, HostState, KVM_MODPROBE_FILE, LIMITS, NETWORKD, NETWORKD_FILE, SYSCTL_FILE, SYSUSERS,
    UBLK_MODPROBE, UDEV_RULES, apply, limits, plan, sysctl_file, sysctl_path,
};

fn host(value: u64) -> HostState {
    HostState {
        sysctls: LIMITS
            .iter()
            .map(|limit| (limit.key, Some(value)))
            .collect(),
        networkd: true,
        itlb_multihit: Some("Not affected".to_owned()),
    }
}

fn raised(plan: &super::Plan) -> Vec<&'static str> {
    plan.changes
        .iter()
        .filter_map(|change| match change {
            Change::Raise { key, .. } => Some(*key),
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
        hard.least, 101_024,
        "the host's own entries and the whole stock"
    );
}

#[test]
fn a_host_below_the_limits_is_raised_and_one_above_is_kept() {
    let configuration = NodeConfiguration::default();
    let low = plan(&configuration, &host(10));
    assert_eq!(raised(&low).len(), LIMITS.len());
    let high = plan(&configuration, &host(u64::from(u32::MAX)));
    assert!(raised(&high).is_empty(), "a limit is never lowered");
    assert_eq!(high.kept.len(), LIMITS.len());
    // The file for the next boot never holds less than the host now.
    let Some(Change::Install { content, .. }) = high.changes.iter().find(
        |change| matches!(change, Change::Install { path, .. } if path == Path::new(SYSCTL_FILE)),
    ) else {
        panic!("no sysctl file");
    };
    assert!(content.contains(&format!("vm.max_map_count = {}", u32::MAX)));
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
    assert_eq!(some.kept.len(), 2);
    state.itlb_multihit = None;
    assert!(!installed(&plan(&configuration, &state)).contains(&PathBuf::from(KVM_MODPROBE_FILE)));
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
    std::fs::create_dir_all(root.path().join("usr/lib/systemd")).unwrap();
    std::fs::write(root.path().join("usr/lib/systemd/systemd-networkd"), "").unwrap();
    let state = HostState::read(root.path());
    assert_eq!(state.value("vm.max_map_count"), Some(10));
    assert!(state.networkd);
    assert_eq!(state.itlb_multihit, None);
    let configuration = NodeConfiguration::default();
    let plan = plan(&configuration, &state);
    // The host raises one limit meanwhile: it is left as it is.
    let max_map = root.path().join("proc/sys/vm/max_map_count");
    std::fs::write(&max_map, "2000000\n").unwrap();
    let applied = apply(&plan, root.path()).unwrap();
    assert_eq!(std::fs::read_to_string(&max_map).unwrap(), "2000000\n");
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
        .map(|limit| (limit.key, limit.least))
        .collect();
    assert_eq!(shipped("90-agentrun.conf"), sysctl_file(&values));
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
