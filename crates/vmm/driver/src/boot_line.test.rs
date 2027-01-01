use agentrun_domain::{BootShape, Size};
use agentrun_vmm_ir::test_support::{linux_spec, resizable_spec};
use agentrun_vmm_ir::{
    BlockSize, GuestBoot, HostPath, Root, RootBacking, RootLayout, VmDescription, VmSpec,
};

use super::*;

const DIR: &str = "/srv/vms/x";
const MIB: u64 = 1 << 20;

fn d(spec: VmSpec) -> VmDescription {
    VmDescription::new(spec).unwrap()
}

fn at_memory(mut spec: VmSpec, mem_mib: u64) -> VmSpec {
    spec.boot = BootShape::new(2, mem_mib, false, None, false).unwrap();
    spec.size = Size::new(2, mem_mib).unwrap();
    spec
}

fn words(description: &VmDescription, base: &str, line: &BootLine) -> Vec<String> {
    node_words(description, base, line)
}

fn has(words: &[String], word: &str) -> bool {
    words.iter().any(|w| w == word)
}

fn starts(words: &[String], prefix: &str) -> bool {
    words.iter().any(|w| w.starts_with(prefix))
}

#[test]
fn a_cold_boot_takes_reclaim_reporting_and_features_in_order() {
    let description = d(linux_spec(DIR).unwrap());
    assert_eq!(
        words(&description, "console=off quiet", &BootLine::default()),
        [
            "damon_reclaim.enabled=Y",
            "damon_reclaim.min_age=30000000",
            "damon_reclaim.quota_ms=20",
            "damon_reclaim.quota_sz=1073741824",
            "damon_reclaim.quota_reset_interval_ms=500",
            "damon_reclaim.wmarks_high=990",
            "damon_reclaim.wmarks_mid=990",
            "damon_reclaim.wmarks_low=200",
            "damon_reclaim.wmarks_interval=1000000",
            "damon_reclaim.skip_anon=Y",
            "damon_reclaim.monitor_region_start=4096",
            "damon_reclaim.monitor_region_end=2147483648",
            "page_reporting.page_reporting_order=6",
            "mitigations=off",
            "nowatchdog",
            "selinux=0",
            "debugfs=off",
            "nopvspin",
        ]
    );
}

#[test]
fn the_class_age_goes_in_microseconds() {
    let description = d(linux_spec(DIR).unwrap());
    let line = BootLine {
        reclaim_min_age_ms: 5_000,
        ..BootLine::default()
    };
    assert!(has(
        &words(&description, "", &line),
        "damon_reclaim.min_age=5000000"
    ));
}

#[test]
fn a_word_the_base_names_is_left_out() {
    let description = d(linux_spec(DIR).unwrap());
    let base = "console=off damon_reclaim.min-age=60000000 damon-reclaim.enabled=N \
                page_reporting.page_reporting_order=9 selinux=1 nosoftlockup debugfs \
                mitigations=auto nopvspin";
    let words = words(&description, base, &BootLine::default());
    assert!(!starts(&words, "damon_reclaim.min_age="), "{words:?}");
    assert!(!starts(&words, "damon_reclaim.enabled="), "{words:?}");
    assert!(has(&words, "damon_reclaim.quota_ms=20"), "{words:?}");
    assert!(!starts(&words, "page_reporting."), "{words:?}");
    for word in [
        "selinux=0",
        "nowatchdog",
        "debugfs=off",
        "mitigations=off",
        "nopvspin",
    ] {
        assert!(!has(&words, word), "{word} in {words:?}");
    }
}

#[test]
fn the_range_goes_as_a_pair() {
    let description = d(linux_spec(DIR).unwrap());
    let words = words(
        &description,
        "damon_reclaim.monitor_region_end=8589934592",
        &BootLine::default(),
    );
    assert!(
        !starts(&words, "damon_reclaim.monitor_region_"),
        "{words:?}"
    );
    assert!(has(&words, "damon_reclaim.enabled=Y"));
}

#[test]
fn the_x86_64_range_skips_the_pci_holes() {
    let x = GuestArch::X86_64;
    assert_eq!(monitored_range(x, GIB), (4096, GIB));
    assert_eq!(monitored_range(x, 3 * GIB), (4096, 3 * GIB));
    assert_eq!(monitored_range(x, 3 * GIB + MIB), (4096, 4 * GIB + MIB));
    assert_eq!(monitored_range(x, 255 * GIB), (4096, 256 * GIB));
    assert_eq!(monitored_range(x, 255 * GIB + MIB), (4096, 512 * GIB + MIB));
    assert_eq!(monitored_range(x, 300 * GIB), (4096, 557 * GIB));
}

#[test]
fn the_aarch64_range_starts_at_two_gib() {
    let a = GuestArch::Aarch64;
    assert_eq!(monitored_range(a, GIB), (2 * GIB, 3 * GIB));
    assert_eq!(monitored_range(a, 254 * GIB), (2 * GIB, 256 * GIB));
    assert_eq!(
        monitored_range(a, 254 * GIB + MIB),
        (2 * GIB, 512 * GIB + MIB)
    );
}

#[test]
fn the_range_follows_the_guests_memory_and_architecture() {
    let big = d(at_memory(linux_spec(DIR).unwrap(), 4096));
    let words = words(&big, "", &BootLine::default());
    assert!(has(&words, "damon_reclaim.monitor_region_end=5368709120"));
    let mut spec = at_memory(linux_spec(DIR).unwrap(), 4096);
    spec.runtime.architecture = GuestArch::Aarch64;
    let words = words_of(spec);
    assert!(has(&words, "damon_reclaim.monitor_region_start=2147483648"));
    assert!(has(&words, "damon_reclaim.monitor_region_end=6442450944"));
    assert!(!has(&words, "nopvspin"), "{words:?}");
}

fn words_of(spec: VmSpec) -> Vec<String> {
    words(&d(spec), "", &BootLine::default())
}

#[test]
fn a_guest_whose_memory_grows_gives_the_age_to_its_agent() {
    let description = d(resizable_spec(DIR).unwrap());
    let line = BootLine {
        reclaim_min_age_ms: 5_000,
        ..BootLine::default()
    };
    let words = words(&description, "", &line);
    assert_eq!(words[0], "agentrun_reclaim_min_age_ms=5000");
    assert!(!starts(&words, "damon_reclaim."), "{words:?}");
    assert!(has(&words, "page_reporting.page_reporting_order=6"));
    assert!(has(&words, "nowatchdog"));
}

#[test]
fn the_page_reporting_order_follows_the_most_memory_the_guest_can_have() {
    let order = |spec: VmSpec, page_reporting: PageReporting, base: &str| {
        let line = BootLine {
            page_reporting,
            ..BootLine::default()
        };
        let words = words(&d(spec), base, &line);
        let named = words
            .iter()
            .find_map(|word| word.strip_prefix("page_reporting.page_reporting_order="));
        named.map(str::to_owned)
    };
    let counted = PageReporting::BySize(Some(65_530));
    let fixed = linux_spec(DIR).unwrap();
    let grows = resizable_spec(DIR).unwrap();
    let boots_with = grows.boot.boot_mem_mib() << 20;
    let most = grows.boot.mem_max_mib().unwrap() << 20;
    // The fixture's two sizes pick different orders at this count.
    assert!(counted.order(boots_with) < counted.order(most));
    assert_eq!(
        order(grows, counted, ""),
        Some(counted.order(most).to_string())
    );
    assert_eq!(
        order(fixed.clone(), PageReporting::Fixed(9), ""),
        Some("9".to_owned())
    );
    let base = "page_reporting.page_reporting_order=3";
    assert_eq!(order(fixed, counted, base), None);
}

#[test]
fn android_keeps_selinux_and_debugfs_unless_told() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.runtime.os = GuestOs::Android;
    let description = d(spec);
    let words = words(&description, "", &BootLine::default());
    assert!(!has(&words, "selinux=0") && !has(&words, "debugfs=off"));
    assert!(has(&words, "nopvspin") && has(&words, "mitigations=off"));
    let told = BootLine {
        kernel_features: KernelFeatures {
            selinux: Some(false),
            debugfs: Some(false),
            ..KernelFeatures::default()
        },
        ..BootLine::default()
    };
    let words = node_words(&description, "", &told);
    assert!(has(&words, "selinux=0") && has(&words, "debugfs=off"));
}

#[test]
fn a_kept_feature_adds_nothing() {
    let description = d(linux_spec(DIR).unwrap());
    let line = BootLine {
        kernel_features: KernelFeatures {
            cpu_mitigations: true,
            lockup_detector: true,
            selinux: Some(true),
            debugfs: Some(true),
            pv_spinlocks: true,
        },
        ..BootLine::default()
    };
    let words = words(&description, "", &line);
    assert_eq!(
        words.last().map(String::as_str),
        Some("page_reporting.page_reporting_order=6")
    );
}

#[test]
fn a_sentry_guest_takes_its_mitigations_from_its_start() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.sentry = true;
    let description = d(spec);
    let words = words(&description, "aspace=on oops=panic", &BootLine::default());
    assert!(!has(&words, "mitigations=off"), "{words:?}");
    assert!(has(&words, "nowatchdog") && has(&words, "nopvspin"));
}

#[test]
fn a_uefi_guest_gets_none() {
    let mut spec = linux_spec(DIR).unwrap();
    spec.runtime = GuestRuntime {
        os: GuestOs::Windows,
        architecture: GuestArch::X86_64,
        boot: GuestBoot::Uefi,
    };
    spec.root = Root::Block {
        layout: RootLayout::WholeDisk,
        backing: RootBacking::LocalChain {
            writer: HostPath::new("/srv/disk.cow").unwrap(),
            size_bytes: 1 << 30,
        },
        block_size: BlockSize::B512,
    };
    spec.overlay = None;
    let description = d(spec);
    assert!(words(&description, "", &BootLine::default()).is_empty());
    let summary = KernelFeatures::default().summary(&description.spec().runtime, "");
    assert!(!summary.contains("off"), "{summary}");
}

#[test]
fn the_start_names_what_a_cold_boot_keeps() {
    let features = KernelFeatures {
        lockup_detector: true,
        ..KernelFeatures::default()
    };
    let x86 = GuestRuntime::linux(GuestArch::X86_64);
    assert_eq!(
        features.summary(&x86, "console=off debugfs=on"),
        "cpu_mitigations=off, lockup_detector=kept, selinux=off, \
         debugfs=named by the base, pv_spinlocks=off"
    );
    let arm = GuestRuntime::linux(GuestArch::Aarch64);
    assert_eq!(
        features.kept(KernelFeature::PvSpinlocks, &arm, "nopvspin"),
        Kept::Absent
    );
    let android = GuestRuntime {
        os: GuestOs::Android,
        ..x86
    };
    assert_eq!(
        features.kept(KernelFeature::Selinux, &android, ""),
        Kept::Kept
    );
}

#[test]
fn a_parameter_matches_its_whole_name() {
    assert!(names("a mitigations=auto", "mitigations"));
    assert!(names("damon-reclaim.min-age=1", "damon_reclaim.min_age"));
    assert!(!names("mitigationsx=1 nowatchdogs", "mitigations"));
    assert!(!names("nowatchdogs", "nowatchdog"));
    assert!(names("nowatchdog", "nowatchdog"));
}

fn node_network(ipv6: bool) -> GuestNetwork {
    use std::net::{Ipv4Addr, Ipv6Addr};
    GuestNetwork {
        mtu: 1500,
        gateway_mac: [0x02, 0x53, 0x42, 0, 0, 0x01],
        ipv4: Some(GuestFamily {
            address: IpAddr::V4(Ipv4Addr::new(169, 254, 0, 21)),
            prefix: 30,
            gateway: IpAddr::V4(Ipv4Addr::new(169, 254, 0, 22)),
        }),
        ipv6: ipv6.then(|| GuestFamily {
            address: IpAddr::V6(Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 0x15)),
            prefix: 126,
            gateway: IpAddr::V6(Ipv6Addr::new(0xfd00, 0, 0, 0, 0, 0, 0, 0x16)),
        }),
        dns: Some(IpAddr::V4(Ipv4Addr::new(169, 254, 0, 22))),
    }
}

#[test]
fn a_vm_with_a_nic_names_the_node_network_first() {
    let description = d(agentrun_vmm_ir::test_support::networked_spec(DIR).unwrap());
    let line = BootLine {
        network: Some(node_network(true)),
        ..BootLine::default()
    };
    // A base that names a network word does not drop the node's.
    let words = words(&description, "agentrun_net_v1_mtu=9000", &line);
    assert_eq!(
        &words[..6],
        [
            "agentrun_net_v1_mtu=1500",
            "agentrun_net_v1_gateway_mac=02:53:42:00:00:01",
            "agentrun_net_v1_ipv4=169.254.0.21/30,169.254.0.22",
            "agentrun_net_v1_ipv6=fd00::15/126,fd00::16",
            "agentrun_net_v1_dns=169.254.0.22",
            "damon_reclaim.enabled=Y",
        ]
    );
}

#[test]
fn a_vm_with_no_nic_or_a_node_with_no_network_names_none() {
    let bare = d(linux_spec(DIR).unwrap());
    let line = BootLine {
        network: Some(node_network(true)),
        ..BootLine::default()
    };
    assert!(!starts(&words(&bare, "", &line), "agentrun_net_v1_"));
    let networked = d(agentrun_vmm_ir::test_support::networked_spec(DIR).unwrap());
    assert!(!starts(
        &words(&networked, "", &BootLine::default()),
        "agentrun_net_v1_"
    ));
}

#[test]
fn a_single_family_names_its_family_alone() {
    let networked = d(agentrun_vmm_ir::test_support::networked_spec(DIR).unwrap());
    let line = BootLine {
        network: Some(node_network(false)),
        ..BootLine::default()
    };
    let words = words(&networked, "", &line);
    assert!(has(
        &words,
        "agentrun_net_v1_ipv4=169.254.0.21/30,169.254.0.22"
    ));
    assert!(!starts(&words, "agentrun_net_v1_ipv6="));
    assert_eq!(words[4], "damon_reclaim.enabled=Y");
}
