use super::*;
use crate::capacity::{VolumeRole, VolumeSettings};
use crate::error::NodeConfigError;
use crate::node::TenantEntry;

/// The smallest valid standalone file.
const STANDALONE: &str = r#"
[api]
listen = "127.0.0.1:2670"

[vmm]
backend = "simulated"

[auth]
ticket_seed_file = "/etc/agentrun/ticket.seed"
ticket_kid = "k1"
ticket_keys = [{ kid = "k1", public_key_file = "/etc/agentrun/ticket-k1.pub" }]
"#;

fn standalone() -> NodeConfiguration {
    NodeConfiguration::parse(STANDALONE).unwrap()
}

fn managed() -> NodeConfiguration {
    let mut c = NodeConfiguration::default();
    c.node.managed = true;
    c.node.control_plane_url = Some("https://cp.example.net".into());
    c.node.fact_listen = Some("10.0.0.5:2675".parse().unwrap());
    c.node.node_token_file = Some("/etc/agentrun/node.token".into());
    c.api.listen = Some("10.0.0.5:2670".parse().unwrap());
    c.api.transport = Transport::Tls;
    c.tls = Some(TlsSettings {
        cert_file: "/etc/agentrun/node.crt".into(),
        key_file: "/etc/agentrun/node.key".into(),
        ca_file: "/etc/agentrun/ca.crt".into(),
    });
    c.vmm.backend = Some(Backend::Simulated);
    c.auth.ticket_keys = vec![TicketKey {
        kid: "cell".into(),
        public_key_file: "/etc/agentrun/cell.pub".into(),
    }];
    c
}

fn violations(configuration: &NodeConfiguration) -> Vec<String> {
    match configuration.validate() {
        Ok(()) => Vec::new(),
        Err(error) => error
            .violations()
            .iter()
            .map(|violation| violation.key.clone())
            .collect(),
    }
}

#[test]
fn a_minimal_file_takes_every_default() {
    let c = standalone();
    assert_eq!(c.node, NodeSettings::default());
    assert_eq!(c.capacity, CapacitySettings::default());
    assert_eq!(c.machine, MachineSettings::default());
    assert_eq!(c.lifecycle, LifecycleSettings::default());
    assert_eq!(c.network, NetworkSettings::default());
    assert_eq!(c.remote_block, RemoteBlockSettings::default());
    assert_eq!(c.pool, PoolSettings::default());
    assert_eq!(c.migration, MigrationSettings::default());
    assert_eq!(c.tls, None);
    assert_eq!(c.api.transport, Transport::LoopbackCleartext);
    assert!(
        violations(&managed()).is_empty(),
        "{:?}",
        violations(&managed())
    );
}

#[test]
fn the_default_configuration_names_what_has_no_default() {
    assert_eq!(
        violations(&NodeConfiguration::default()),
        ["vmm.backend", "auth.ticket_seed_file", "api.listen"]
    );
}

#[test]
fn an_unknown_key_is_refused_at_every_level() {
    for unknown in [
        "surprise = 1\n",
        "[node]\nnode_name = \"a\"\n",
        "[node.lanes]\nwrites = 4\n",
        "[node.placement]\noffers = 4\n",
        "[capacity.memory]\nswap_mib = 1\n",
        "[capacity.disk]\nwatermark = 0.5\n",
        "[capacity.overhead]\nmemory_gpu_mib = 1\n",
        "[capacity.components.control]\nmemory_mib = 1\ncpu_millicores = 1\nio = 1\n",
        "[machine]\nmax_gpus = 1\n",
        "[diagnostics]\nkeep = 1\n",
        "[lifecycle]\nttl_secs = 1\n",
        "[classes.latency_sensitive.limits]\nnet_iops = 1\n",
        "[classes.gold]\nreclaim_min_age_ms = 1\n",
        "[warm]\nmin_fraction = 0.1\n",
        "[snapshot]\nlevel = 3\n",
        "[reclaim]\nbudget = 1\n",
        "[local_cow]\nfold = 1\n",
        "[vmm.firecracker]\njailer = \"/usr/bin/jailer\"\n",
        "[vmm.cloud_hv]\nprocess_pool = 4\n",
        "[vmm.firecracker.kernel_features]\nkvm_clock = true\n",
        "[remote]\nthreads = 4\n",
        "[remote_block.device]\nqueue = 4\n",
        "[remote_block.range_provider.limits]\nmax_peers = 4\n",
        "[remote_memory]\npager = true\n",
        "[remote_read.stream]\nwindow = 4\n",
        "[pool.device]\nlow_watermark = 1\n",
        "[pool.ublk.disk]\nhigh_watermark = 1\n",
        "[network.native]\nnat = true\n",
        "[network.native.hub]\nerror_burst = 1\n",
        "[network.native.workers]\nthreads = 1\n",
        "[network.ingress]\nport = 1\n",
        "[network.audit]\npath = \"/x\"\n",
        "[network.probes]\nendpoint = \"1.1.1.1:80\"\n",
        "[mounts]\nproviders_dir = \"/x\"\n",
        "[migration]\nrounds_max = 4\n",
        "[replica]\nrounds = 2\n",
        "[template.startup_settle]\nbudget_ms = 1\n",
        "[hydration]\nmin_bytes = 1\n",
        "[publication]\nthreads = 1\n",
        "[admission]\nmax_sandboxes = 1\n",
        "[tls]\ncert_file = \"/c\"\nkey_file = \"/k\"\nca_file = \"/a\"\nciphers = \"all\"\n",
    ] {
        let text = format!("{STANDALONE}\n{unknown}");
        let error = NodeConfiguration::parse(&text).unwrap_err();
        assert!(
            matches!(error, NodeConfigError::Parse { .. }),
            "{unknown}: {error:?}"
        );
    }
    // Unknown keys in an inline table of the base text are refused too.
    let text = STANDALONE.replace(
        "public_key_file = \"/etc/agentrun/ticket-k1.pub\" }",
        "public_key_file = \"/etc/agentrun/ticket-k1.pub\", public_key = \"x\" }",
    );
    assert!(NodeConfiguration::parse(&text).is_err());
    // A value of the wrong type is refused.
    let text = format!("{STANDALONE}\n[warm]\nmax_fraction = \"a quarter\"\n");
    assert!(NodeConfiguration::parse(&text).is_err());
}

#[test]
fn every_violation_is_named_at_once() {
    let text = format!(
        "{STANDALONE}\n[warm]\nmax_fraction = 0.0\n[snapshot]\nencode_threads = 0\n\
         [capacity.cpu]\novercommit = 33\n"
    );
    let error = NodeConfiguration::parse(&text).unwrap_err();
    let keys: Vec<&str> = error.violations().iter().map(|v| v.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "capacity.cpu.overcommit",
            "warm.max_fraction",
            "snapshot.encode_threads"
        ]
    );
    assert!(error.to_string().contains("3 rule(s)"), "{error}");
}

#[test]
fn a_managed_node_names_its_control_plane_and_signs_nothing() {
    let mut c = managed();
    c.node.control_plane_url = None;
    c.node.fact_listen = None;
    c.node.node_token_file = None;
    assert_eq!(
        violations(&c),
        [
            "node.control_plane_url",
            "node.fact_listen",
            "node.node_token_file"
        ]
    );

    // Its creates are tenants', and a path of the host is not theirs to name.
    let mut c = managed();
    c.mounts.host_paths = vec!["/srv/share".into()];
    assert_eq!(violations(&c), ["mounts.host_paths"]);

    // One process holds the store credentials of all its tenants: the operator says so.
    let mut c = managed();
    let provider = "kind = \"s3\"\nmax_mounts = 1\nserver = \"/s\"\nendpoint = \"e\"";
    let provider = toml::from_str(provider).unwrap();
    c.mounts.providers.insert("lake".into(), provider);
    assert_eq!(violations(&c), ["mounts.providers"]);
    c.mounts.allow_shared_mount_server = true;
    assert!(violations(&c).is_empty());

    let mut c = managed();
    c.auth.tenants = vec![TenantEntry {
        name: "acme0001".into(),
        token_file: Some("/etc/agentrun/acme.token".into()),
        token_env: None,
    }];
    c.auth.ticket_keys.clear();
    c.auth.ticket_seed_file = Some("/etc/agentrun/ticket.seed".into());
    assert_eq!(
        violations(&c),
        ["auth.tenants", "auth.ticket_keys", "auth.ticket_seed_file"]
    );
    assert!(c.tenants().is_empty());

    let mut c = managed();
    c.classes.best_effort.limits.disk_iops = Some(100);
    assert_eq!(violations(&c), ["classes"]);
    c.classes.best_effort.limits.disk_iops = None;
    c.classes.best_effort.limits.open_flows = Some(100);
    assert_eq!(violations(&c), ["classes"]);

    let mut c = managed();
    c.api.listen = Some("/run/agentrun/control.sock".parse().unwrap());
    assert_eq!(violations(&c), ["api.listen"]);

    let mut c = managed();
    c.api.listen = Some("0.0.0.0:2670".parse().unwrap());
    assert_eq!(violations(&c), ["api.advertise"]);
    c.api.advertise = Some("node-a.cell.example.net:2670".into());
    assert!(violations(&c).is_empty());
}

#[test]
fn a_standalone_node_registers_nowhere_and_signs_its_tickets() {
    let mut c = standalone();
    c.node.control_plane_url = Some("http://cp:2680".into());
    c.node.node_token_file = Some("/etc/agentrun/node.token".into());
    assert_eq!(
        violations(&c),
        ["node.control_plane_url", "node.node_token_file"]
    );

    let mut c = standalone();
    c.auth.ticket_seed_file = None;
    assert_eq!(violations(&c), ["auth.ticket_seed_file"]);
    let mut c = standalone();
    c.auth.ticket_kid = Some("k2".into());
    assert_eq!(violations(&c), ["auth.ticket_keys"]);
}

#[test]
fn an_https_control_plane_needs_tls() {
    let mut c = managed();
    c.tls = None;
    c.api.transport = Transport::TrustedProxy;
    c.node.fact_transport = Transport::TrustedProxy;
    assert_eq!(violations(&c), ["tls"]);
    c.node.control_plane_url = Some("http://cp.example.net".into());
    assert!(violations(&c).is_empty());
    c.node.control_plane_url = Some("ftp://cp.example.net".into());
    assert_eq!(violations(&c), ["node.control_plane_url"]);
    c.node.control_plane_url = Some("https://".into());
    assert_eq!(violations(&c), ["tls", "node.control_plane_url"]);
}

#[test]
fn listeners_and_their_transports_agree() {
    let mut c = standalone();
    c.api.listen = Some("0.0.0.0:2670".parse().unwrap());
    assert_eq!(violations(&c), ["api.transport"]);
    c.api.transport = Transport::Tls;
    assert_eq!(violations(&c), ["tls"]);
    c.api.transport = Transport::TrustedProxy;
    assert!(violations(&c).is_empty());

    let mut c = standalone();
    c.node.fact_listen = Some("0.0.0.0:2675".parse().unwrap());
    assert_eq!(violations(&c), ["tls"]);
    c.node.fact_transport = Transport::LoopbackCleartext;
    assert_eq!(violations(&c), ["node.fact_transport"]);
    c.node.fact_listen = Some("127.0.0.1:2675".parse().unwrap());
    assert!(violations(&c).is_empty());
    c.api.advertise = Some("missing-port".into());
    assert_eq!(violations(&c), ["api.advertise"]);
}

#[test]
fn memory_overcommit_needs_free_page_reporting() {
    let mut c = standalone();
    c.machine.balloon_free_page_reporting = false;
    assert_eq!(violations(&c), ["capacity.memory.overcommit"]);
    c.capacity.memory.overcommit = 1.0;
    assert!(violations(&c).is_empty());
}

#[test]
fn firecracker_needs_native_networking_and_refuses_full_captures() {
    let mut c = standalone();
    c.vmm.backend = Some(Backend::Firecracker);
    c.vmm.firecracker.binary = Some("/opt/agentrun/firecracker".into());
    c.vmm.firecracker.kernel = Some("/opt/agentrun/vmlinux".into());
    assert_eq!(violations(&c), ["network.native.enabled"]);
    c.network.native.enabled = true;
    c.network.native.net_uid = Some(990);
    c.network.native.control_uid = Some(0);
    c.network.native.marks = Some("0x10000-0x1ffff".into());
    c.network.native.claim_directory = Some("/run/agentrun-host".into());
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));
    c.snapshot.mode = SnapshotMode::Full;
    assert_eq!(violations(&c), ["snapshot.mode"]);
}

#[test]
fn cloud_hypervisor_runs_only_full_or_anon_and_takes_the_rates_of_a_class() {
    let mut c = standalone();
    c.vmm.backend = Some(Backend::CloudHv);
    c.vmm.cloud_hv.binary = Some("/opt/agentrun/cloud-hypervisor".into());
    c.vmm.cloud_hv.kernel = Some("/opt/agentrun/vmlinux".into());
    assert_eq!(violations(&c), ["snapshot.mode"]);
    for mode in [SnapshotMode::Full, SnapshotMode::Anon] {
        c.snapshot.mode = mode;
        assert!(violations(&c).is_empty());
    }
    c.classes.latency_sensitive.limits.egress_mbit_per_sec = Some(100);
    c.classes.best_effort.limits.disk_mib_per_sec = Some(8);
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));
}

#[test]
fn a_cpu_catalog_needs_a_backend_that_applies_it() {
    let catalog = vec![
        PathBuf::from("/etc/agentrun/cpu/baseline.json"),
        PathBuf::from("/etc/agentrun/cpu/hide-rdseed.json"),
    ];
    // The simulated backend applies no template.
    let mut c = standalone();
    assert!(!c.cpu.has_catalog());
    c.cpu.templates = catalog.clone();
    assert_eq!(violations(&c), ["cpu.templates"]);
    assert_eq!(c.control().cpu.templates, catalog);

    // Firecracker reads the host through its CPU template helper.
    let mut c = standalone();
    c.vmm.backend = Some(Backend::Firecracker);
    c.vmm.firecracker.binary = Some("/opt/agentrun/firecracker".into());
    c.vmm.firecracker.kernel = Some("/opt/agentrun/vmlinux".into());
    c.network.native.enabled = true;
    c.network.native.net_uid = Some(990);
    c.network.native.control_uid = Some(0);
    c.network.native.marks = Some("0x10000-0x1ffff".into());
    c.network.native.claim_directory = Some("/run/agentrun-host".into());
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));
    c.cpu.templates = catalog.clone();
    assert_eq!(violations(&c), ["vmm.firecracker.cpu_template_helper"]);
    c.vmm.firecracker.cpu_template_helper = Some("/opt/agentrun/bin/cpu-template-helper".into());
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));

    // Cloud Hypervisor reads its own KVM.
    let mut c = standalone();
    c.vmm.backend = Some(Backend::CloudHv);
    c.vmm.cloud_hv.binary = Some("/opt/agentrun/cloud-hypervisor".into());
    c.vmm.cloud_hv.kernel = Some("/opt/agentrun/vmlinux".into());
    c.snapshot.mode = SnapshotMode::Full;
    c.cpu.templates = catalog;
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));

    // The file's own bounds hold on any backend; an unknown key of the section is refused.
    c.cpu.templates = vec!["cpu/relative.json".into()];
    assert_eq!(violations(&c), ["cpu.templates"]);
    let text = format!("{STANDALONE}\n[cpu]\nprofiles = []\n");
    assert!(matches!(
        NodeConfiguration::parse(&text).unwrap_err(),
        NodeConfigError::Parse { .. }
    ));
    let text = format!("{STANDALONE}\n[cpu]\ntemplates = []\n");
    assert!(!NodeConfiguration::parse(&text).unwrap().cpu.has_catalog());
}

#[test]
fn native_slots_pooled_jails_and_the_uplink_fit_the_transit_pool() {
    let mut c = standalone();
    c.network.native.enabled = true;
    c.network.native.net_uid = Some(990);
    c.network.native.control_uid = Some(0);
    c.network.native.marks = Some("100-200".into());
    c.network.native.claim_directory = Some("/run/agentrun-host".into());
    // A /20 holds 2,048 /31s: 767 slots + 1,024 processes' + 256 stocked ones + the uplink fit
    // exactly.
    c.network.native.ipv4_cidr = "10.240.0.0/20".into();
    c.network.native.guest_profile = crate::network::GuestProfile::Ipv4Only;
    c.pool.process.high_watermark = 1_024;
    c.pool.process.low_watermark = 1_024;
    c.pool.slot.high_watermark = 256;
    c.pool.slot.low_watermark = 256;
    c.admission.max_network_slots = 767;
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));
    c.admission.max_network_slots = 768;
    assert_eq!(violations(&c), ["admission.max_network_slots"]);
    // However large the pools are, the kernel tells 65,536 zones apart, the uplink's included.
    c.network.native.ipv4_cidr = "10.0.0.0/8".into();
    c.admission.max_network_slots = 65_535 - 1_280;
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));
    c.admission.max_network_slots += 1;
    assert_eq!(violations(&c), ["admission.max_network_slots"]);
    c.admission.max_network_slots = 0;
    assert_eq!(violations(&c), ["admission.max_network_slots"]);
    let mut off = standalone();
    off.admission.max_network_slots = MAX_NETWORK_SLOTS_LIMIT + 1;
    assert_eq!(violations(&off), ["admission.max_network_slots"]);
    off.admission.max_network_slots = MAX_NETWORK_SLOTS_LIMIT;
    assert!(violations(&off).is_empty());
}

#[test]
fn the_node_file_tells_the_size_of_every_guest_but_a_plain_linux_one() {
    let mut c = standalone();
    c.machine.default_mem_mib = 8_192;
    assert_eq!(c.guests_mem_mib(), None);
    c.vmm.firecracker.runtime.platform.os = crate::vmm::GuestOs::Android;
    assert_eq!(c.guests_mem_mib(), Some(8_192));
    // The other VMM's section says nothing of this node.
    c.vmm.cloud_hv.runtime.boot.kind = "uefi".to_owned();
    c.vmm.firecracker.runtime.platform.os = crate::vmm::GuestOs::Linux;
    assert_eq!(c.guests_mem_mib(), None);
    c.vmm.backend = Some(Backend::CloudHv);
    assert_eq!(c.guests_mem_mib(), Some(8_192));
}

#[test]
fn android_without_ipv4_needs_a_global_link_and_an_ipv6_resolver() {
    use crate::network::GuestProfile;
    use crate::vmm::GuestOs;
    let of = |os, profile, link: &str, resolver: &str| {
        let mut c = standalone();
        c.vmm.firecracker.runtime.platform.os = os;
        c.network.native.enabled = true;
        c.network.native.net_uid = Some(990);
        c.network.native.control_uid = Some(0);
        c.network.native.marks = Some("0x10000-0x1ffff".into());
        c.network.native.claim_directory = Some("/run/agentrun-host".into());
        c.network.native.guest_profile = profile;
        c.network.native.guest_ipv6_cidr = link.to_owned();
        c.network.native.dns_resolver = resolver.parse().unwrap();
        let mut refused = violations(&c);
        // An arm host refuses the system itself.
        refused.retain(|key| key != "vmm.firecracker.runtime.platform.architecture");
        (c.guests_solicit(), refused)
    };
    let (link, resolver) = (
        "network.native.guest_ipv6_cidr",
        "network.native.dns_resolver",
    );
    let (local, global) = ("fd42:7362:6e62:ffff::/126", "2001:db8:ffff::/126");
    let (v4, v6) = ("1.1.1.1:53", "[2606:4700:4700::1111]:53");
    let (android, linux) = (GuestOs::Android, GuestOs::Linux);
    let alone = GuestProfile::Ipv6Only;
    for (os, profile, cidr, server, solicit, refused) in [
        (android, alone, local, v6, true, &[link][..]),
        (android, alone, "fc00:1::/126", v6, true, &[link]),
        (android, alone, global, v4, true, &[resolver]),
        (android, alone, local, v4, true, &[link, resolver]),
        (android, alone, global, v6, true, &[]),
        (android, GuestProfile::DualStack, local, v4, false, &[]),
        (android, GuestProfile::Ipv4Only, local, v4, false, &[]),
        (linux, alone, local, v4, false, &[]),
    ] {
        let judged = of(os, profile, cidr, server);
        assert_eq!(judged.0, solicit, "{os:?} {profile:?}");
        assert_eq!(judged.1, refused, "{os:?} {profile:?} {cidr} {server}");
    }
}

#[test]
fn data_directories_are_absolute_apart_and_beside_the_system_directory() {
    let dirs = |system: &str, data: &[&str]| {
        let mut c = standalone();
        c.node.system_dir = system.into();
        c.node.data_dirs = data.iter().map(PathBuf::from).collect();
        violations(&c)
    };
    assert!(dirs("/var/lib/agentrun", &[]).is_empty());
    assert!(dirs("/var/lib/agentrun", &["/var/lib/agentrun", "/data1"]).is_empty());
    assert!(dirs("/var/lib/agentrun", &["/data1", "/data2"]).is_empty());
    assert_eq!(dirs("/var/lib/agentrun", &["data1"]), ["node.data_dirs"]);
    assert_eq!(dirs("var/lib/agentrun", &["/data1"]), ["node.system_dir"]);
    assert_eq!(
        dirs("/var/lib/agentrun", &["/data", "/data/a"]),
        ["node.data_dirs"]
    );
    assert_eq!(
        dirs("/var/lib/agentrun", &["/data", "/data"]),
        ["node.data_dirs"]
    );
    // Inside a data directory it does not equal, or holding one.
    assert_eq!(dirs("/data/system", &["/data"]), ["node.system_dir"]);
    assert_eq!(dirs("/srv", &["/srv/data"]), ["node.system_dir"]);
    // A prefix that is not a parent is no nesting.
    assert!(dirs("/srv/agentrun", &["/srv/agentrun-data"]).is_empty());
}

#[test]
fn every_per_vm_socket_fits_sun_path() {
    let fits = SUN_PATH_MAX - 1 - VM_SOCKET_SUFFIX_MAX;
    let path = |len: usize| format!("/{}", "a".repeat(len - 1));
    let mut c = standalone();
    c.node.system_dir = path(fits).into();
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));
    c.node.system_dir = path(fits + 1).into();
    assert_eq!(violations(&c), ["node.system_dir"]);
}

#[test]
fn a_managed_nodes_artifact_root_is_under_no_node_directory() {
    let mut c = managed();
    c.artifact_storage.root = Some("/var/lib/agentrun/artifacts".into());
    assert_eq!(violations(&c), ["artifact_storage.root"]);
    c.artifact_storage.root = Some("/run/agentrun/artifacts".into());
    assert_eq!(violations(&c), ["artifact_storage.root"]);
    c.artifact_storage.root = Some("/srv/agentrun-artifacts".into());
    assert!(violations(&c).is_empty());
    // A standalone node may keep it in a node directory.
    let mut s = standalone();
    s.artifact_storage.root = Some("/var/lib/agentrun/artifacts".into());
    assert!(violations(&s).is_empty());
    assert_eq!(
        s.artifact_root(),
        PathBuf::from("/var/lib/agentrun/artifacts")
    );
    assert_eq!(
        standalone().artifact_root(),
        PathBuf::from("/var/lib/agentrun/artifacts")
    );
}

#[test]
fn a_volume_is_not_judged_by_the_paths_under_its_mount() {
    let volume = |mount: &str, role, reserve_mib| VolumeSettings {
        mount: mount.into(),
        role,
        reserve_mib,
    };
    // Whether a volume holds a data directory, or a data directory is on an internal volume,
    // is a matter of devices the node reads at start, not of paths: a directory under `/` may
    // be a filesystem of its own, and one named under a volume's mount may be another.
    let mut c = standalone();
    c.node.data_dirs = vec!["/var/lib/agentrun".into()];
    c.capacity.disk.volumes = vec![
        volume("/", VolumeRole::Internal, None),
        volume("/data2", VolumeRole::Mixed, Some(1_024)),
    ];
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));
}

#[test]
fn the_tenants_a_standalone_node_serves() {
    let text = format!(
        "{STANDALONE}\n[[auth.tenants]]\nname = \"acme0001\"\ntoken_file = \"/etc/agentrun/acme.token\"\n\
         [[auth.tenants]]\nname = \"beta0002\"\ntoken_env = \"BETA_TOKEN\"\n"
    );
    let c = NodeConfiguration::parse(&text).unwrap();
    let tenants = c.tenants();
    assert_eq!(tenants.len(), 2);
    assert_eq!(tenants[0].id, TenantId::parse("acme0001").unwrap());
    assert_eq!(
        tenants[0].token,
        TokenSource::File("/etc/agentrun/acme.token".into())
    );
    assert_eq!(tenants[1].token, TokenSource::Env("BETA_TOKEN".into()));
    let none = format!("{STANDALONE}\n[[auth.tenants]]\nname = \"acme0001\"\n");
    let error = NodeConfiguration::parse(&none).unwrap_err();
    assert_eq!(error.violations()[0].key, "auth.tenants");
}

#[test]
fn each_process_reads_its_own_view() {
    let c = managed();
    let control = c.control();
    assert_eq!(control.node.node_id, "node1");
    assert!(control.tls.is_some());
    assert_eq!(control.auth.ticket_keys.len(), 1);
    let remote = c.remote();
    assert_eq!(remote.remote.demand_ceiling, 1_024);
    assert_eq!(remote.remote_block.realizations.len(), 2);
    let net = c.net();
    assert_eq!(net.node_id, "node1");
    assert_eq!(net.run_dir, Path::new("/run/agentrun"));
    assert_eq!(net.ticket_keys.len(), 1);
    assert_eq!(net.ticket_clock_skew_secs, 30);
    assert_eq!(net.network.ingress.listen.to_string(), "127.0.0.1:8443");
}

#[test]
fn the_development_profile_is_valid_as_it_is() {
    let profile = DevProfile {
        root: "/tmp/agentrun-dev".into(),
        listen: "127.0.0.1:2670".parse().unwrap(),
    };
    let c = profile.configuration();
    assert!(violations(&c).is_empty(), "{:?}", violations(&c));
    assert_eq!(c.vmm.backend, Some(Backend::Simulated));
    assert!(!c.node.managed);
    assert_eq!(c.node.system_dir, PathBuf::from("/tmp/agentrun-dev/system"));
    assert_eq!(
        c.node.data_dirs(),
        [PathBuf::from("/tmp/agentrun-dev/system")]
    );
    assert!(c.api.listen.as_ref().is_some_and(Listen::is_loopback));
    // It starts on a host of 2 CPUs: one is reserved, and its own processes request none.
    assert_eq!(c.capacity.components.cpu_millicores(), 0);
    assert_eq!(c.capacity.cpu.reserved, 1);
}

#[test]
fn the_default_path_is_the_node_file() {
    assert_eq!(DEFAULT_PATH, "/etc/agentrun/config.toml");
}

#[test]
fn a_class_section_without_an_age_keeps_its_class_age() {
    let file = format!(
        "{STANDALONE}\n[classes.best_effort.limits]\nburst_secs = 10\n\
         [classes.latency_sensitive]\nreclaim_min_age_ms = 20000\n"
    );
    let c = NodeConfiguration::parse(&file).unwrap();
    assert_eq!(c.classes.best_effort.reclaim_min_age_ms, 5_000);
    assert_eq!(c.classes.best_effort.limits.burst_secs, 10);
    assert_eq!(c.classes.latency_sensitive.reclaim_min_age_ms, 20_000);
    assert_eq!(
        c.classes
            .of(agentrun_domain::SandboxClass::BestEffort)
            .reclaim_min_age_ms,
        5_000
    );
    assert!(violations(&c).is_empty());
}

#[test]
fn a_class_s_rate_fits_its_bucket_for_the_largest_sandbox() {
    let mut c = standalone();
    c.classes.best_effort.limits.disk_mib_per_sec = Some(1 << 40);
    c.classes.latency_sensitive.limits.egress_packets_per_sec = Some(u64::MAX / 30);
    assert_eq!(
        violations(&c),
        [
            "classes.latency_sensitive.limits.egress_packets_per_sec",
            "classes.best_effort.limits.disk_mib_per_sec",
        ]
    );
    c.classes.best_effort.limits.disk_mib_per_sec = Some(10_000);
    c.classes.latency_sensitive.limits.egress_packets_per_sec = Some(10_000_000);
    assert!(violations(&c).is_empty());
}

#[test]
fn a_reclaim_age_is_a_millisecond_to_a_day() {
    let mut c = standalone();
    c.classes.best_effort.reclaim_min_age_ms = 0;
    c.classes.latency_sensitive.reclaim_min_age_ms = crate::RECLAIM_MIN_AGE_MAX_MS + 1;
    assert_eq!(
        violations(&c),
        [
            "classes.latency_sensitive.reclaim_min_age_ms",
            "classes.best_effort.reclaim_min_age_ms"
        ]
    );
    c.classes.best_effort.reclaim_min_age_ms = 1;
    c.classes.latency_sensitive.reclaim_min_age_ms = crate::RECLAIM_MIN_AGE_MAX_MS;
    assert!(violations(&c).is_empty());
}

#[test]
fn kernel_features_are_off_unless_named_and_selinux_and_debugfs_may_be_unset() {
    let c = standalone();
    assert_eq!(
        c.vmm.firecracker.kernel_features,
        crate::KernelFeatures::default()
    );
    assert_eq!(c.vmm.firecracker.kernel_features.selinux, None);
    let file = format!(
        "{STANDALONE}\n[vmm.firecracker.kernel_features]\nselinux = false\ndebugfs = true\n\
         lockup_detector = true\n[vmm.cloud_hv.kernel_features]\npv_spinlocks = true\n"
    );
    let c = NodeConfiguration::parse(&file).unwrap();
    let features = c.vmm.firecracker.kernel_features;
    assert_eq!(features.selinux, Some(false));
    assert_eq!(features.debugfs, Some(true));
    assert!(features.lockup_detector && !features.cpu_mitigations && !features.pv_spinlocks);
    assert!(c.vmm.cloud_hv.kernel_features.pv_spinlocks);
    assert!(violations(&c).is_empty());
    let typo = format!("{STANDALONE}\n[vmm.cloud_hv.kernel_features]\nselinux = \"no\"\n");
    assert!(NodeConfiguration::parse(&typo).is_err());
}

#[test]
fn a_class_s_ceilings_of_flows_are_what_one_sandbox_can_get() {
    let refused = |new_flows_per_sec, open_flows| {
        let mut c = NodeConfiguration::parse(STANDALONE).unwrap();
        c.classes.best_effort.limits.new_flows_per_sec = new_flows_per_sec;
        c.classes.best_effort.limits.open_flows = open_flows;
        violations(&c)
    };
    assert!(refused(Some(512), Some(6_528)).is_empty());
    let new = "classes.best_effort.limits.new_flows_per_sec";
    assert_eq!(refused(Some(513), None), [new]);
    assert_eq!(refused(Some(0), None), [new]);
    let open = "classes.best_effort.limits.open_flows";
    assert_eq!(refused(None, Some(6_529)), [open]);
    assert_eq!(refused(None, Some(0)), [open]);
}
