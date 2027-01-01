use std::fs;

use agentrun_node_config::{Backend, ConfiguredTemplate, RemoteRootfs, TicketKey, TlsSettings};
use agentrun_tls::IdentityFiles;

use super::*;
use crate::net::NetSettings;

/// A node under one directory: its configuration's files apart from its secrets.
struct Host {
    root: tempfile::TempDir,
    configuration: NodeConfiguration,
}

impl Host {
    fn new() -> Self {
        // Beneath no directory that a ruleset grants whole, as a temporary directory in /dev/shm is.
        let temporary = Some(std::env::temp_dir()).filter(|dir| !dir.starts_with("/dev"));
        let root = tempfile::tempdir_in(temporary.unwrap_or("/var/tmp".into())).unwrap();
        let at = |name: &str| root.path().join(name);
        for dir in [
            "etc/net/tickets",
            "etc/scrape-net",
            "secret",
            "run/net",
            "system",
            "data",
            "bin",
            "origin",
        ] {
            fs::create_dir_all(at(dir)).unwrap();
        }
        for file in [
            "etc/net/node.toml",
            "etc/net/tickets/a.pub",
            "etc/net/forwarding.key",
            "etc/scrape-net/scraper.token",
            "secret/control.token",
            "secret/remote-scraper.token",
            "secret/tls.key",
            "bin/agentrund",
        ] {
            fs::write(at(file), file).unwrap();
        }
        let mut configuration = NodeConfiguration::default();
        configuration.node.system_dir = at("system");
        configuration.node.data_dirs = vec![at("data")];
        configuration.node.run_dir = at("run");
        configuration.pool.ublk.mark_directory = at("run/marks");
        configuration.auth.control_token_file = Some(at("secret/control.token"));
        configuration.network.metrics_token_file = Some(at("etc/scrape-net/scraper.token"));
        configuration.remote.metrics_token_file = Some(at("secret/remote-scraper.token"));
        configuration.auth.ticket_keys = vec![TicketKey {
            kid: "a".to_owned(),
            public_key_file: at("etc/net/tickets/a.pub"),
        }];
        configuration.tls = Some(TlsSettings {
            cert_file: at("etc/net/tls.crt"),
            key_file: at("secret/tls.key"),
            ca_file: at("etc/net/ca.crt"),
        });
        configuration.network.ingress.forwarded_metadata_key_file = at("etc/net/forwarding.key");
        configuration.artifact_storage.origin = Some(Origin::Filesystem {
            id: "origin-a".to_owned(),
            root: at("origin"),
        });
        Host {
            root,
            configuration,
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn settings(&self) -> NetSettings {
        let mut settings = NetSettings::of(&self.configuration, None).unwrap();
        settings.data.set_port(7_443);
        settings.metrics.set_port(9_100);
        settings.identity = None::<IdentityFiles>;
        settings
    }

    fn network(&self) -> Grants {
        self.network_at(6)
    }

    fn network_at(&self, abi: u32) -> Grants {
        network(
            abi,
            &self.configuration,
            Some(&self.at("etc/net/node.toml")),
            &self.settings(),
            &self.at("bin/agentrund"),
        )
    }
}

#[test]
fn the_network_process_reads_its_keys_and_reaches_no_store_and_no_secret() {
    let host = Host::new();
    let Grants { plan, in_reach } = host.network();
    let may = |name: &str, rights: u64| plan.granted(&host.at(name)) & rights == rights;
    // What replaces a file beside the node file and the keys is read as they are.
    for file in [
        "etc/net/node.toml",
        "etc/net/forwarding.key",
        "etc/net/tickets/b.pub",
        "etc/scrape-net/scraper.token",
    ] {
        assert!(may(file, access::READ_FILE), "{file}");
        assert!(!may(file, access::WRITE_FILE), "{file}");
    }
    assert!(may(
        "run/net/net.sock",
        access::MAKE_SOCK | access::REMOVE_FILE
    ));
    // A desktop's framebuffer, of a guest that starts later.
    assert!(may("run/display/a", access::READ_FILE));
    assert!(!may("run/display/a", access::WRITE_FILE));
    // A hot upgrade runs what replaced the program.
    assert!(may("bin/agentrund", access::EXECUTE));
    for file in [
        "secret/control.token",
        "secret/remote-scraper.token",
        "secret/tls.key",
        "system/node.db",
        "data/x",
    ] {
        assert_eq!(plan.granted(&host.at(file)), 0, "{file}");
    }
    assert_eq!(plan.granted(Path::new("/etc/shadow")), 0);
    assert!(in_reach.is_empty(), "{in_reach:?}");
    // It listens on its two ports and dials nothing.
    assert_eq!(plan.handled_net, net::BIND_TCP | net::CONNECT_TCP);
    let ports: Vec<_> = plan
        .ports
        .iter()
        .map(|rule| (rule.port, rule.access))
        .collect();
    assert_eq!(ports, [(7_443, net::BIND_TCP), (9_100, net::BIND_TCP)]);
}

#[test]
fn a_secret_beneath_a_directory_the_network_process_reads_is_named() {
    let mut host = Host::new();
    let beside = host.at("etc/net/control.token");
    fs::write(&beside, "x").unwrap();
    host.configuration.auth.control_token_file = Some(beside.clone());
    assert_eq!(host.network().in_reach, std::slice::from_ref(&beside));
    // A unit that hides it leaves an empty file at its path.
    fs::write(&beside, "").unwrap();
    assert!(host.network().in_reach.is_empty());
}

#[test]
fn a_worker_keeps_its_own_directory_and_the_audit_file_s() {
    let host = Host::new();
    fs::create_dir_all(host.at("run/net/e/a")).unwrap();
    let Grants { plan, .. } = egress(
        6,
        &host.at("run/net/e/a/management.sock"),
        Some(&host.at("data/audit.log")),
    );
    assert_ne!(
        plan.granted(&host.at("run/net/e/a/management.sock")) & access::MAKE_SOCK,
        0
    );
    assert_ne!(
        plan.granted(&host.at("data/audit.log.1")) & access::MAKE_REG,
        0
    );
    for file in [
        "run/net/net.sock",
        "run/net/e/b/x",
        "etc/net/node.toml",
        "system/x",
    ] {
        assert_eq!(plan.granted(&host.at(file)), 0, "{file}");
    }
    assert_eq!(plan.handled_net, 0, "it dials what its guests dial");
}

#[test]
fn the_remote_process_keeps_the_node_s_directories_and_runs_nothing() {
    let mut host = Host::new();
    let declared = host.at("templates/base");
    fs::create_dir_all(&declared).unwrap();
    let template = ConfiguredTemplate {
        backend: Backend::Firecracker,
        remote_rootfs: Some(RemoteRootfs {
            manifest_path: declared.join("manifest.json"),
        }),
        mounts: Vec::new(),
        scratch_disks: Vec::new(),
        start: None,
    };
    let templates = &mut host.configuration.template.artifacts;
    templates.insert("base".to_owned(), template);
    let settings = crate::remote::settings(&host.configuration);
    let Grants { plan, .. } = remote(6, &host.configuration, &settings).unwrap();
    // The objects of a template that the node file declares are read where they lie.
    assert_eq!(plan.granted(&declared.join("an-object")), READ);
    for dir in [
        "system/sparse-chunks/a",
        "data/hydrated/a",
        "origin/objects/a",
        "run/marks/a",
    ] {
        let rights = access::MAKE_REG | access::WRITE_FILE | access::REMOVE_FILE;
        assert_eq!(plan.granted(&host.at(dir)) & rights, rights, "{dir}");
    }
    assert!(
        plan.rules
            .iter()
            .all(|rule| rule.access & access::EXECUTE == 0)
    );
    assert_eq!(
        plan.granted(&host.at("etc/net/node.toml")) & access::WRITE_FILE,
        0
    );

    // A program that answers the credentials would be held as the process is.
    host.configuration.artifact_storage.origin = Some(Origin::S3(agentrun_node_config::S3Origin {
        id: "a".to_owned(),
        endpoint: "https://s3.example.com".to_owned(),
        region: "r".to_owned(),
        bucket: "b".to_owned(),
        prefix: String::new(),
        addressing: Default::default(),
        credentials: Credentials::Process {
            command: vec!["/usr/bin/credentials".to_owned()],
        },
        conditional_create: None,
        part_bytes: 0,
        max_concurrent_parts: 0,
        request_timeout_secs: 0,
    }));
    let why = remote(6, &host.configuration, &settings).unwrap_err();
    assert!(why.contains("program"), "{why}");
}

#[test]
fn on_refuses_a_start_that_nothing_holds_and_auto_says_why() {
    let bar = |_| Err("a reason".to_owned());
    let refused = restrict("remote process", Choice::On, bar).unwrap_err();
    assert!(refused.to_string().contains("remote process"), "{refused}");
    for choice in [Choice::Auto, Choice::Off] {
        let answer = restrict("remote process", choice, bar).unwrap();
        assert!(matches!(answer, Restriction::Free { .. }), "{answer:?}");
    }
}

/// The kernel holds a thread to the network process's ruleset (Linux: Landlock is its own). The
/// ruleset is this thread's alone, and it ends with it.
#[cfg(target_os = "linux")]
#[test]
fn the_kernel_holds_a_thread_to_the_network_process_s_ruleset() {
    use agentrun_vmm_driver::jail::ruleset::negotiate;
    use agentrun_vmm_driver::jail::spawn::{landlock_abi, restrict_self};
    use std::io::ErrorKind::PermissionDenied;
    use std::net::{TcpListener, TcpStream};

    let Some(abi) = landlock_abi().ok().and_then(|abi| negotiate(abi).ok()) else {
        eprintln!("skipped: the kernel has no Landlock of ABI 4");
        return;
    };
    let host = Host::new();
    let outside = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let outside = outside.local_addr().unwrap();
    let mut plan = host.network_at(abi).plan;
    // A port the kernel chooses, for a test beside others.
    plan.ports[0].port = 0;
    let held = std::thread::spawn(move || {
        restrict_self(&plan).unwrap();
        fs::rename(host.at("etc/net/node.toml"), host.at("etc/net/old")).unwrap_err();
        fs::read(host.at("etc/net/tickets/a.pub")).unwrap();
        fs::write(host.at("run/net/x"), "x").unwrap();
        std::os::unix::net::UnixListener::bind(host.at("run/net/net.sock")).unwrap();
        TcpListener::bind(("127.0.0.1", 0)).unwrap();
        for denied in [
            fs::read(host.at("secret/control.token")).unwrap_err(),
            fs::read("/etc/passwd").unwrap_err(),
            fs::write(host.at("system/x"), "x").unwrap_err(),
            TcpStream::connect(outside).unwrap_err(),
            TcpListener::bind(("127.0.0.1", 47_111)).unwrap_err(),
        ] {
            assert_eq!(denied.kind(), PermissionDenied, "{denied}");
        }
        host
    });
    // The directory is removed by a thread that may.
    drop(held.join().unwrap());
}
