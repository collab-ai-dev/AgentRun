#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::unix::net::UnixDatagram;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_launch::Charge;
use agentrun_node::{EngineSettings, Phase};
use agentrun_node_config::{DevProfile, MemoryProtection, NodeConfiguration, PlacementSettings};
use agentrun_vmm_driver::PageReporting;
use agentrun_vmm_simulated::SimBackend;

use super::{
    ControlProcess, confined_work, cpu_catalog, descriptor_need, host_boot, load, memory_settings,
    protection_mismatches, read_protection, settle_mappings, spawn_threads,
};
use crate::backend::BackendKind;
use crate::systemd::{Manager, Notifier, NotifyAddress};
use crate::testkit::{node_file, short_dir};

#[test]
fn the_publication_s_families_are_served_beside_the_node_s() {
    let mut names = std::collections::BTreeSet::new();
    super::control_metrics::<SimBackend>().visit(&mut |family| {
        names.insert(family.descriptor().name().to_owned());
    });
    for name in [
        "agentrun_publication_steps_failed_total",
        "agentrun_memory_encode_repairs_total",
        "agentrun_sandbox_host_bytes_largest",
    ] {
        assert!(names.contains(name), "{name} is not among {names:?}");
    }
}

#[test]
fn a_node_file_is_loaded_and_checked() {
    let dir = short_dir("cf");
    let path = dir.path().join("config.toml");
    std::fs::write(&path, node_file(dir.path())).unwrap();
    let configuration = load(&path).unwrap();
    assert_eq!(configuration.node.system_dir, dir.path().join("system"));
    std::fs::write(&path, "[node]\nunknown = 1\n").unwrap();
    assert!(load(&path).is_err(), "an unknown key is refused");
    std::fs::write(&path, "[vmm]\nbackend = \"simulated\"\n").unwrap();
    assert!(load(&path).is_err(), "a file without a listener is refused");
    assert!(load(&dir.path().join("absent.toml")).is_err());
}

#[test]
fn the_cpu_catalog_is_read_from_its_files_and_a_bad_one_is_named() {
    let dir = short_dir("cc");
    let path = dir.path().join("config.toml");
    std::fs::write(&path, node_file(dir.path())).unwrap();
    let mut configuration = load(&path).unwrap();
    // A node that names no catalog reads none.
    assert!(cpu_catalog(&configuration).unwrap().is_none());

    let baseline = dir.path().join("baseline.json");
    let body = format!(
        r#"{{"cpuid_modifiers": [{{"leaf": "0x1", "subleaf": "0x0", "flags": 0,
            "modifiers": [{{"register": "ecx", "bitmap": "0b{}1"}}]}}]}}"#,
        "x".repeat(31)
    );
    std::fs::write(&baseline, &body).unwrap();
    configuration.cpu.templates = vec![baseline.clone()];
    let catalog = cpu_catalog(&configuration).unwrap().unwrap();
    assert_eq!(catalog.entries().len(), 1);
    let digest = catalog.entries()[0].digest();
    let name = baseline.display().to_string();
    assert_eq!(catalog.name(&digest), Some(name.as_str()));
    assert_eq!(
        catalog.body(&digest),
        Some(&serde_json::from_str::<serde_json::Value>(&body).unwrap())
    );

    // A file that cannot be read refuses the start, named.
    let absent = dir.path().join("absent.json");
    configuration.cpu.templates = vec![baseline.clone(), absent.clone()];
    let error = cpu_catalog(&configuration).unwrap_err().to_string();
    assert!(
        error.contains("read the CPU template") && error.contains(&absent.display().to_string()),
        "{error}"
    );

    // A file that holds no valid template refuses the start, named.
    let bad = dir.path().join("bad.json");
    std::fs::write(&bad, r#"{"vcpu_features": []}"#).unwrap();
    configuration.cpu.templates = vec![baseline, bad.clone()];
    let error = cpu_catalog(&configuration).unwrap_err();
    let crate::error::DaemonError::Component { what, source, .. } = &error else {
        panic!("not the catalog's refusal: {error:?}");
    };
    assert_eq!(what, "read cpu.templates");
    let reason = source.to_string();
    assert!(
        reason.contains(&format!("{}: an unknown template member", bad.display())),
        "{reason}"
    );
}

#[test]
fn the_doctor_reports_one_line_per_feature() {
    let (text, _passed) = super::doctor(None, false);
    assert!(text.lines().count() > 3, "{text}");
    let (json, _) = super::doctor(None, true);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(
        value["capabilities"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    );
}

#[test]
fn the_incarnation_is_kept_for_the_host_s_boot() {
    let dir = tempfile::tempdir().unwrap();
    let first = host_boot(dir.path(), None).unwrap();
    let again = host_boot(dir.path(), None).unwrap();
    assert_eq!(first.instance, again.instance, "one boot, one incarnation");
    // A host reset clears the run directory: a new incarnation.
    std::fs::remove_dir_all(dir.path()).unwrap();
    let after_reset = host_boot(dir.path(), None).unwrap();
    assert_ne!(first.instance, after_reset.instance);
}

#[test]
fn starts_that_race_serve_the_one_incarnation_kept() {
    for _ in 0..20 {
        let dir = tempfile::tempdir().unwrap();
        let barrier = std::sync::Barrier::new(4);
        let drawn: Vec<_> = std::thread::scope(|scope| {
            let starts: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        host_boot(dir.path(), None).unwrap().instance
                    })
                })
                .collect();
            starts
                .into_iter()
                .map(|start| start.join().unwrap())
                .collect()
        });
        assert!(drawn.windows(2).all(|pair| pair[0] == pair[1]), "{drawn:?}");
        assert_eq!(host_boot(dir.path(), None).unwrap().instance, drawn[0]);
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(left.len(), 1, "only the kept incarnation stays");
    }
}

#[test]
fn the_descriptor_need_grows_with_the_sandboxes_and_the_threads() {
    let mut configuration = NodeConfiguration::default();
    // The default requests leave a host of 4 CPUs or fewer none to sell.
    let components = &mut configuration.capacity.components;
    components.control.cpu_millicores = 0;
    components.remote.cpu_millicores = 0;
    components.network.cpu_millicores = 0;
    let dir = tempfile::tempdir().unwrap();
    let ceiling = super::sellable(&configuration, BackendKind::Simulated, dir.path()).unwrap();
    let settings =
        agentrun_node::EngineSettings::from_control(&configuration.control(), 8, ceiling).unwrap();
    let base = descriptor_need(&configuration, &settings.lanes);
    configuration.node.max_sandboxes += 10;
    assert_eq!(descriptor_need(&configuration, &settings.lanes), base + 80);
    assert!(base > 4_096);
    // A pooled VMM holds three, a stocked slot and a ready leaf one each.
    let pool = &mut configuration.pool;
    pool.process.high_watermark = 10_000;
    pool.slot.high_watermark += 5;
    pool.process.ready_leaves += 7;
    let full = descriptor_need(&configuration, &settings.lanes);
    configuration.pool.process.high_watermark += 1;
    assert_eq!(descriptor_need(&configuration, &settings.lanes), full + 3);
    // Pools whose floors are more than their high watermark hold their floors.
    configuration.pool.process.high_watermark = 1;
    configuration.pool.process.low_watermark = 100;
    configuration.pool.process.resizable_percent = 10;
    let floors = descriptor_need(&configuration, &settings.lanes);
    configuration.pool.process.high_watermark = 220;
    assert_eq!(descriptor_need(&configuration, &settings.lanes), floors);
}

#[test]
fn the_spawn_block_serves_every_thread_that_may_spawn_and_the_need_counts_its_slots() {
    let mut configuration = NodeConfiguration::default();
    // The lanes resolved as the engine resolves them: the starts lane is one place a CPU.
    let lanes = agentrun_node::LaneBounds::of(&configuration.node, 64);
    assert_eq!(lanes.starts, 64);
    let threads = spawn_threads(&configuration, &lanes);
    let refill = configuration.pool.refill_concurrency as usize;
    assert_eq!(threads, lanes.total() + 52 + refill);
    // Far more than the one thread `starts.max(1)` gave a default node.
    assert!(threads > 100, "{threads}");
    let base = descriptor_need(&configuration, &lanes);
    configuration.pool.refill_concurrency += 4;
    assert_eq!(spawn_threads(&configuration, &lanes), threads + 4);
    assert_eq!(descriptor_need(&configuration, &lanes), base + 8);
}

#[test]
fn a_unit_s_memory_protection_must_equal_its_request() {
    assert_eq!(read_protection("268435456\n"), Some(256));
    assert_eq!(read_protection("max"), Some(u64::MAX));
    assert_eq!(read_protection("lots"), None);
    let configuration = NodeConfiguration::default();
    let requested = |unit: &str, protection: MemoryProtection| match (unit, protection) {
        (_, MemoryProtection::Low(mib) | MemoryProtection::Min(mib)) => Some(mib),
    };
    assert!(protection_mismatches(&configuration, requested).is_empty());
    let none = |_: &str, _: MemoryProtection| None;
    assert!(
        protection_mismatches(&configuration, none).is_empty(),
        "a unit that does not run is not judged"
    );
    let low = |unit: &str, _: MemoryProtection| (unit == "agentrund-remote.service").then_some(1);
    let mismatches = protection_mismatches(&configuration, low);
    assert_eq!(mismatches.len(), 1);
    assert_eq!(mismatches[0].0, "agentrund-remote.service");
}

fn get(addr: std::net::SocketAddr, path: &str) -> String {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: node\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

fn messages(socket: &UnixDatagram) -> Vec<String> {
    socket.set_nonblocking(true).unwrap();
    let mut buffer = [0u8; 4096];
    let mut seen = Vec::new();
    while let Ok(n) = socket.recv(&mut buffer) {
        seen.push(String::from_utf8_lossy(&buffer[..n]).into_owned());
    }
    seen
}

#[test]
fn the_development_profile_starts_is_ready_serves_health_and_stops() {
    // A short root: the per-VM socket paths under it fit `sun_path`.
    let dir = tempfile::Builder::new()
        .prefix("ad")
        .tempdir_in("/tmp")
        .unwrap();
    let notify = dir.path().join("notify");
    let socket = UnixDatagram::bind(&notify).unwrap();
    let manager = Arc::new(Manager::with(
        Some(Notifier::new(NotifyAddress::Path(notify))),
        None,
    ));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let profile = DevProfile {
            root: dir.path().to_path_buf(),
            listen: "127.0.0.1:0".parse().unwrap(),
        };
        let configuration = profile.configuration();
        super::mint_dev_ticket_key(&configuration).unwrap();
        let mut process = ControlProcess::<SimBackend>::start(configuration, Arc::clone(&manager))
            .await
            .unwrap();
        process.recovered().await;
        let until = Instant::now() + Duration::from_secs(10);
        while process.engine().phase() != Phase::Serving && Instant::now() < until {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(process.engine().phase(), Phase::Serving);
        let addr = process.control_addr();
        let answer = tokio::task::spawn_blocking(move || get(addr, "/livez"))
            .await
            .unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(dir.path().join("system").exists());
        assert!(dir.path().join("run").join("incarnation").exists());
        let exit = dir.path().join("run").join("metrics").join("exit.prom");
        assert!(!exit.exists(), "the exit snapshot is written at the stop");
        process.stop().await;
        let text = std::fs::read_to_string(&exit).unwrap();
        assert!(text.contains("# TYPE agentrun_lane_limit gauge"), "{text}");
    });
    let seen = messages(&socket);
    let ready = seen
        .iter()
        .position(|message| message.starts_with("READY=1"))
        .expect("READY=1 was sent");
    let stopping = seen
        .iter()
        .position(|message| message.starts_with("STOPPING=1"))
        .expect("STOPPING=1 was sent");
    assert!(ready < stopping);
    assert!(
        seen[..ready]
            .iter()
            .any(|message| message.contains("STATUS=control 7/28")),
        "{seen:?}"
    );
    assert!(
        seen[..ready]
            .iter()
            .any(|message| message.contains("prepare the first egress worker group")),
        "the node is ready once a networked create finds a group: {seen:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_recovery_that_fails_for_good_ends_the_process_with_its_error() {
    for fails in [true, false] {
        // A short root: the per-VM socket paths under it fit `sun_path`.
        let dir = short_dir("rf");
        let profile = DevProfile {
            root: dir.path().to_path_buf(),
            listen: "127.0.0.1:0".parse().unwrap(),
        };
        let configuration = profile.configuration();
        super::mint_dev_ticket_key(&configuration).unwrap();
        let mut process =
            ControlProcess::<SimBackend>::start(configuration, Arc::new(Manager::with(None, None)))
                .await
                .unwrap();
        process.recovered().await;
        let exit = dir.path().join("run").join("metrics").join("exit.prom");
        let ended = match fails {
            true => Err(crate::DaemonError::refused("the store is gone")),
            false => Ok(()),
        };
        process.recovery = Some(tokio::spawn(async move { ended }));
        let stop = tokio_util::sync::CancellationToken::new();
        let running = tokio::spawn(super::run(process, stop.clone()));
        if fails {
            let error = running.await.unwrap().unwrap_err();
            assert!(error.to_string().contains("the store is gone"), "{error}");
        } else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(!running.is_finished(), "a node that recovered runs on");
            stop.cancel();
            running.await.unwrap().unwrap();
        }
        assert!(exit.exists(), "it stopped in order");
    }
}

#[tokio::test]
async fn a_fresh_control_listener_goes_to_the_descriptor_store_and_a_kept_one_is_served() {
    let dir = short_dir("cl");
    let (socket, manager) = crate::testkit::notified(dir.path());
    let listen: std::net::SocketAddr = "127.0.0.1:0".parse().unwrap();
    let fresh = super::control_listener(
        None,
        listen,
        agentrun_node_config::Transport::LoopbackCleartext,
        None,
        &manager,
    )
    .unwrap();
    let seen = crate::testkit::wait_for(&socket, "FDSTORE=1");
    assert!(
        seen.iter().any(|m| m.contains("FDNAME=control")),
        "{seen:?}"
    );
    drop(fresh);

    // A kept listener is served as it is: a dial waiting in its backlog is answered.
    let kept = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = kept.local_addr().unwrap();
    let mut early = TcpStream::connect(address).unwrap();
    let listener = super::control_listener(
        Some(kept),
        address,
        agentrun_node_config::Transport::LoopbackCleartext,
        None,
        &manager,
    )
    .unwrap();
    assert_eq!(listener.local_addr(), address);
    let router = axum::Router::new().route("/livez", axum::routing::get(|| async { "ok" }));
    tokio::spawn(async move { axum::serve(listener, router).await });
    let answer = tokio::task::spawn_blocking(move || {
        early
            .write_all(b"GET /livez HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n")
            .unwrap();
        let mut text = String::new();
        early.read_to_string(&mut text).unwrap();
        text
    })
    .await
    .unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

    // A kept listener of another address is let go and the configured one bound. The port is
    // chosen by binding it and letting it go: a test beside this one may take it in between,
    // so another freed port is tried then, eight times at most.
    let store = std::thread::spawn(move || crate::testkit::wait_for(&socket, "BARRIER=1"));
    let mut tries = 0;
    let (bound, wanted_address) = loop {
        tries += 1;
        let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let wanted = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let wanted_address = wanted.local_addr().unwrap();
        drop(wanted);
        match super::control_listener(
            Some(other),
            wanted_address,
            agentrun_node_config::Transport::LoopbackCleartext,
            None,
            &manager,
        ) {
            Ok(bound) => break (bound, wanted_address),
            Err(error) if tries < 8 => {
                eprintln!("the freed port {wanted_address} was taken: {error}");
            }
            Err(error) => panic!("no freed port could be bound in {tries} tries: {error}"),
        }
    };
    assert_eq!(bound.local_addr(), wanted_address);
    // The unit's store closes the old one: kept on, it would come back at every start.
    let told = store.join().unwrap();
    let forgotten = "FDSTOREREMOVE=1\nFDNAME=control";
    assert!(told.iter().any(|message| message == forgotten), "{told:?}");
}

#[test]
fn the_node_file_gives_the_disks_their_writers_folds_and_memory_opens() {
    use agentrun_node_channel::records::backing::Playback;
    let mut configuration = NodeConfiguration::default();
    let local = |configuration: &NodeConfiguration| {
        let mut local = agentrun_node::subsystems::LocalSettings::new("/d", "/t", "m");
        super::apply_disk_settings(&mut local, configuration).map(|()| local)
    };
    // The defaults of the file are those of the crates that use them.
    let plain = agentrun_node::subsystems::LocalSettings::new("/d", "/t", "m");
    let told = local(&configuration).unwrap();
    assert_eq!((told.writer, told.fold), (plain.writer, plain.fold));
    let open = super::memory_open(&configuration);
    assert_eq!(open, agentrun_node::subsystems::MemoryOpen::default());

    configuration.local_cow.allocate_ahead_kib = 0;
    configuration.local_cow.fold_fanin = 6;
    configuration.local_cow.hold_most = 20;
    let told = local(&configuration).unwrap();
    assert_eq!(told.writer.allocate_ahead, 0);
    assert_eq!((told.fold.fanin, told.fold.hold_most), (6, 20));
    configuration.local_cow.allocate_ahead_kib = 64;
    assert_eq!(local(&configuration).unwrap().writer.allocate_ahead, 4);
    configuration.local_cow.hold_most = 31;
    assert!(local(&configuration).is_err());

    configuration.remote_memory.device_queues = 2;
    configuration.remote_memory.playback = agentrun_node_config::Playback::Off;
    configuration.remote_memory.playback_budget_mib = 64;
    configuration.remote_block.device.queue_depth = 32;
    configuration.remote_block.device.max_io_bytes = 128 << 10;
    configuration.remote_read.guest_read_deadline_secs = 12;
    let open = super::memory_open(&configuration);
    assert_eq!(
        (open.queues, open.queue_depth, open.max_io_bytes),
        (2, 32, 128 << 10)
    );
    assert_eq!(open.fault_deadline_ms, 12_000);
    assert_eq!(
        (open.playback, open.playback_budget_pages),
        (Playback::Off, 64 * 256)
    );
}

#[test]
fn a_standalone_node_signs_with_the_seed_its_keys_list() {
    let dir = short_dir("ticket");
    let profile = DevProfile {
        root: dir.path().to_path_buf(),
        listen: "127.0.0.1:0".parse().unwrap(),
    };
    let configuration = profile.configuration();
    // Nothing named yet: the node refuses to start.
    assert!(super::ticket_issuer(&configuration).is_err());
    super::mint_dev_ticket_key(&configuration).unwrap();
    let seed = configuration.auth.ticket_seed_file.clone().unwrap();
    let mode =
        std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&seed).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
    let issuer = super::ticket_issuer(&configuration).unwrap().unwrap();
    assert_eq!(issuer.kid().as_str(), "dev");
    assert_eq!(issuer.connect_ttl_secs(), 300);
    let mut longer = configuration.clone();
    longer.auth.ticket_ttl_secs = 900;
    let issuer = super::ticket_issuer(&longer).unwrap().unwrap();
    assert_eq!(issuer.connect_ttl_secs(), 900);
    // Minting again keeps the seed.
    let before = std::fs::read(&seed).unwrap();
    super::mint_dev_ticket_key(&configuration).unwrap();
    assert_eq!(std::fs::read(&seed).unwrap(), before);

    // A listed key that is not the seed's public half refuses the start.
    let other =
        agentrun_ticket::TicketIssuer::new(agentrun_ticket::KeyId::parse("dev").unwrap(), &[3; 32]);
    std::fs::write(
        &configuration.auth.ticket_keys[0].public_key_file,
        other.issuer_key().public_key_text(),
    )
    .unwrap();
    assert!(super::ticket_issuer(&configuration).is_err());
}

#[test]
fn each_placement_setting_bounds_what_it_names() {
    let set = PlacementSettings {
        worker_queue_capacity: 11,
        event_capacity: 12,
        tickets: 13,
        tickets_per_scheduler: 14,
        tickets_per_tenant: 15,
        live_offers: 16,
        scheduling_classes: 17,
    };
    let bounds = super::placement_bounds(10, &set);
    assert_eq!(
        (
            bounds.workers,
            bounds.worker_queue_capacity,
            bounds.event_capacity,
            bounds.creates(),
            bounds.frames(),
        ),
        (10, 11, 12, 21, 33)
    );
    let queue = &bounds.queue;
    assert_eq!(
        (
            queue.tickets,
            queue.tickets_per_scheduler,
            queue.tickets_per_tenant,
            queue.live_offers,
            queue.scheduling_classes,
        ),
        (13, 14, 15, 16, 17)
    );
}

#[test]
fn the_data_plane_address_names_the_advertised_listener_and_its_scheme() {
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    configuration.network.ingress.listen =
        agentrun_node_config::Listen::Tcp("127.0.0.1:8443".parse().unwrap());
    assert_eq!(
        super::data_plane_address(&configuration),
        "http://127.0.0.1:8443"
    );
    configuration.network.ingress.advertise = Some("node1.example:7443".to_owned());
    configuration.network.ingress.transport = agentrun_node_config::Transport::Tls;
    assert_eq!(
        super::data_plane_address(&configuration),
        "https://node1.example:7443"
    );
    configuration.network.ingress.advertise = None;
    configuration.network.ingress.listen =
        agentrun_node_config::Listen::Unix("/run/agentrun/ingress.sock".into());
    assert_eq!(super::data_plane_address(&configuration), "");
}

#[test]
fn an_egress_worker_runs_the_configured_binary_else_an_absolute_argv0() {
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    let absolute = std::path::PathBuf::from("/usr/bin/agentrund");
    assert_eq!(
        super::worker_executable(&configuration, Some(absolute.clone())).unwrap(),
        absolute
    );
    let error = super::worker_executable(&configuration, Some("agentrund".into())).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("network.native.workers.binary is required when agentrund is not launched by absolute path"),
        "{error}"
    );
    assert!(super::worker_executable(&configuration, None).is_err());
    configuration.network.native.workers.binary = Some("/opt/agentrun/agentrund".into());
    assert_eq!(
        super::worker_executable(&configuration, Some("agentrund".into())).unwrap(),
        std::path::PathBuf::from("/opt/agentrun/agentrund")
    );
}

#[test]
fn the_guest_kit_reads_the_tools_drive_its_attestation_names() {
    use sha2::Digest as _;
    let dir = tempfile::tempdir().unwrap();
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    assert!(
        super::guest_kit(&configuration, crate::backend::BackendKind::Simulated)
            .unwrap()
            .is_none(),
        "a node file that names no drive has no kit"
    );
    let drive = dir.path().join("tools.erofs");
    let bytes = vec![3u8; 4096];
    std::fs::write(&drive, &bytes).unwrap();
    let digest: String = sha2::Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let other = "a".repeat(64);
    std::fs::write(
        dir.path().join("tools.erofs.manifest"),
        format!(
            "format=tools-erofs\nschema_version=1\nguest_roots=overlay-layers\nguest_init=/agentrun/init\n\
             guest_tools=/run/agentrun-tools\ntools_version=2.6.0\nagent_wire_version=1.3\n\
             tools_sha256={digest}\nbusybox_sha256={other}\nagent_sha256={other}\n\
             guest_init_sha256={other}\nenvd_sha256=none\n"
        ),
    )
    .unwrap();
    configuration.vmm.tools_drive = Some(drive.clone());
    let kit = super::guest_kit(&configuration, crate::backend::BackendKind::Simulated)
        .unwrap()
        .unwrap();
    assert_eq!(kit.tools.image.size_bytes, 4096);
    assert_eq!(kit.tools.agent_wire.major, 1);
    assert!(kit.serves_sentry().is_err(), "the drive carries no sentry");
    assert!(kit.sdk.is_none());
    // The same drive in the place of the SDK one holds no daemon: the node does not start.
    configuration.vmm.tools_drive_envd = Some(drive.clone());
    let error = super::guest_kit(&configuration, crate::backend::BackendKind::Simulated)
        .unwrap_err()
        .to_string();
    assert!(error.contains("vmm.tools_drive_envd"), "{error}");
    configuration.vmm.tools_drive_envd = None;
    // A drive whose bytes are not its attestation's fails the start.
    std::fs::write(&drive, b"other bytes").unwrap();
    assert!(super::guest_kit(&configuration, crate::backend::BackendKind::Simulated).is_err());
}

#[test]
fn publications_and_toolkit_builds_run_where_the_node_was_launched_by_absolute_path() {
    let dir = short_dir("cw");
    let path = dir.path().join("config.toml");
    std::fs::write(&path, node_file(dir.path())).unwrap();
    let mut configuration = load(&path).unwrap();
    let program = std::path::PathBuf::from("/usr/bin/agentrun");

    // The default artifact root.
    let (binary, toolkits) = confined_work(&configuration, Some(program.clone())).unwrap();
    assert_eq!(binary, program);
    assert_eq!(toolkits, configuration.artifact_root().join("toolkits"));

    // A configured one.
    let root = dir.path().join("artifacts-root");
    configuration.artifact_storage.root = Some(root.clone());
    let (_, toolkits) = confined_work(&configuration, Some(program)).unwrap();
    assert_eq!(toolkits, root.join("toolkits"));

    // A relative program, or none: no confined work.
    assert!(confined_work(&configuration, Some("agentrun".into())).is_none());
    assert!(confined_work(&configuration, None).is_none());
}

/// Three directories on two disks: `a` and `c` on one filesystem, `b` on another.
fn three_disks(dir: &std::path::Path) -> Option<super::Filesystem> {
    let name = dir.file_name()?.to_str()?;
    match name {
        "a" | "c" => Some(super::Filesystem {
            device: 0x0801,
            size_mib: 3_604_225,
        }),
        "b" => Some(super::Filesystem {
            device: 0x0811,
            size_mib: 3_604_225,
        }),
        _ => None,
    }
}

#[test]
fn a_node_of_two_data_disks_sells_the_disk_of_both() {
    use std::path::PathBuf;
    let mut configuration = NodeConfiguration::default();
    // No CPU is reserved or requested, so a host of any size sells.
    configuration.capacity.cpu.reserved = 0;
    let components = &mut configuration.capacity.components;
    components.control.cpu_millicores = 0;
    components.remote.cpu_millicores = 0;
    components.network.cpu_millicores = 0;
    let one = [PathBuf::from("/data/a")];
    let two = [PathBuf::from("/data/a"), PathBuf::from("/data/b")];
    // The third directory lies on the first's filesystem: counted once.
    let three = [
        PathBuf::from("/data/a"),
        PathBuf::from("/data/b"),
        PathBuf::from("/data/c"),
    ];
    let volumes = super::guest_volumes(&configuration, &three, &three_disks);
    assert_eq!(
        volumes,
        vec![agentrun_launch::GuestVolume::default_mixed(3_604_225); 2]
    );
    let disk = |dirs: &[PathBuf]| {
        super::derive_sellable_over(&configuration, BackendKind::Simulated, dirs, &three_disks)
            .unwrap()
            .ceiling()
            .disk_mib()
    };
    assert!(disk(&one) > 0);
    assert_eq!(disk(&two), disk(&three), "a filesystem is sold once");
    // Twice the disk, less the one node reserve counted once.
    assert!(
        disk(&two) > disk(&one) * 2 - disk(&one) / 100,
        "{} {}",
        disk(&two),
        disk(&one)
    );
}

/// Mounts and directories on four filesystems: `/data` (the host's), and `/data/a`, `/data/b`
/// and `/data/nvme1` each a disk of its own mounted under it; anything else is not measured.
fn mounted(path: &std::path::Path) -> Option<super::Filesystem> {
    let device = match path.to_str()? {
        "/data" => 0x0800,
        "/data/a" => 0x0801,
        "/data/b" => 0x0811,
        "/data/nvme1" => 0x0821,
        _ => return None,
    };
    Some(super::Filesystem {
        device,
        size_mib: 1_000_000,
    })
}

#[test]
fn a_guest_volume_takes_the_role_of_the_volume_on_its_device() {
    use agentrun_node_config::{VolumeRole, VolumeSettings};
    use std::path::PathBuf;
    let volume = |mount: &str, role, reserve_mib| VolumeSettings {
        mount: PathBuf::from(mount),
        role,
        reserve_mib,
    };
    let mut configuration = NodeConfiguration::default();
    configuration.capacity.disk.volumes = vec![
        volume("/data", VolumeRole::Mixed, Some(1_024)),
        volume("/data/b", VolumeRole::Sellable, None),
    ];
    let dirs = [PathBuf::from("/data/a"), PathBuf::from("/data/b")];
    let volumes = super::guest_volumes(&configuration, &dirs, &mounted);
    // `/data/a` is a disk of its own: the volume named at the parent mount is another device
    // and gives it no role, so it is `mixed` with a tenth kept.
    assert_eq!(
        volumes.iter().map(|volume| volume.role).collect::<Vec<_>>(),
        [
            agentrun_launch::VolumeRole::Mixed {
                reserve_mib: 100_000
            },
            agentrun_launch::VolumeRole::Sellable,
        ]
    );
    // A directory whose filesystem cannot be read is left out.
    assert!(super::guest_volumes(&configuration, &[PathBuf::from("/data/x")], &mounted).is_empty());

    // At start the volume at `/data`, which holds guests, holds no data directory: refused.
    configuration.node.data_dirs = dirs.to_vec();
    let refused = super::resolve_filesystems(&configuration, &mounted).unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("/data holds guests and holds no data directory"),
        "{refused}"
    );
    // An internal volume there is the host's own, and a data directory on its own disk under
    // it is not on it.
    configuration.capacity.disk.volumes[0].role = VolumeRole::Internal;
    configuration.node.data_dirs = vec![PathBuf::from("/data/b"), PathBuf::from("/data/a")];
    super::resolve_filesystems(&configuration, &mounted).unwrap();
    // An internal volume on a data directory's device is refused.
    configuration.capacity.disk.volumes[1].role = VolumeRole::Internal;
    let refused = super::resolve_filesystems(&configuration, &mounted).unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("/data/b is on the internal volume /data/b"),
        "{refused}"
    );
    // A data directory's filesystem no named volume covers is `mixed`, the first's as any
    // other's: the node starts, and sells it with a tenth kept.
    for dirs in [dirs.to_vec(), vec![dirs[1].clone(), dirs[0].clone()]] {
        configuration.node.data_dirs = dirs.clone();
        configuration.capacity.disk.volumes = vec![
            volume("/data", VolumeRole::Internal, None),
            volume("/data/b", VolumeRole::Sellable, None),
        ];
        super::resolve_filesystems(&configuration, &mounted).unwrap();
        let unnamed = super::guest_volumes(&configuration, &dirs, &mounted)
            .into_iter()
            .zip(&dirs)
            .find(|(_, dir)| dir.as_path() == std::path::Path::new("/data/a"))
            .map(|(volume, _)| volume.role);
        assert_eq!(
            unnamed,
            Some(agentrun_launch::VolumeRole::Mixed {
                reserve_mib: 100_000
            })
        );
    }
    // Two volumes on one filesystem, and a mount that cannot be measured, are refused.
    configuration.capacity.disk.volumes = vec![
        volume("/data/a", VolumeRole::Sellable, None),
        volume("/data/a", VolumeRole::Mixed, None),
    ];
    assert!(super::resolve_filesystems(&configuration, &mounted).is_err());
    configuration.capacity.disk.volumes = vec![volume("/elsewhere", VolumeRole::Internal, None)];
    let refused = super::resolve_filesystems(&configuration, &mounted).unwrap_err();
    assert!(
        refused.to_string().contains("cannot be measured"),
        "{refused}"
    );
}

#[test]
fn two_data_directories_on_one_filesystem_are_refused_at_start() {
    use std::path::PathBuf;
    let mut configuration = NodeConfiguration::default();
    configuration.node.data_dirs = vec![
        PathBuf::from("/data/a"),
        PathBuf::from("/data/b"),
        PathBuf::from("/data/c"),
    ];
    let refused = super::resolve_filesystems(&configuration, &three_disks).unwrap_err();
    let message = refused.to_string();
    assert!(
        message.contains("node.data_dirs names /data/a and /data/c, which are one filesystem"),
        "{message}"
    );
    configuration.node.data_dirs.pop();
    super::resolve_filesystems(&configuration, &three_disks).unwrap();
    // A data directory that cannot be measured is refused, not left unsold.
    configuration.node.data_dirs.push(PathBuf::from("/data/x"));
    let refused = super::resolve_filesystems(&configuration, &three_disks).unwrap_err();
    assert!(
        refused.to_string().contains("/data/x cannot be measured"),
        "{refused}"
    );
}

#[test]
fn two_hydration_directories_on_one_filesystem_are_refused_at_start() {
    use std::path::PathBuf;
    let mut configuration = NodeConfiguration::default();
    configuration.node.data_dirs = vec![PathBuf::from("/data/a"), PathBuf::from("/data/b")];
    configuration.hydration.dirs = vec![PathBuf::from("/fast/a"), PathBuf::from("/fast/c")];
    let refused = super::resolve_filesystems(&configuration, &three_disks).unwrap_err();
    let message = refused.to_string();
    assert!(
        message.contains("hydration.dirs names /fast/a and /fast/c, which are one filesystem"),
        "{message}"
    );
    // One on each filesystem; one not made yet is judged by where it will be made.
    configuration.hydration.dirs = vec![PathBuf::from("/fast/a"), PathBuf::from("/b/hydrated")];
    super::resolve_filesystems(&configuration, &three_disks).unwrap();
}

#[test]
fn a_uefi_node_s_kit_boots_its_system_s_agent_disk_and_reads_no_kernel() {
    use sha2::Digest as _;
    // The Windows agent disk's GUIDs, as the wire fixes them.
    const DISK_GUID: &str = "4e5b0495-0000-4000-8000-000000000101";
    const PARTITION_GUID: &str = "4e5b0495-0000-4000-8000-000000000102";
    let dir = tempfile::tempdir().unwrap();
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    configuration.vmm.backend = Some(agentrun_node_config::Backend::CloudHv);
    configuration.vmm.cloud_hv.runtime.platform.os = agentrun_node_config::GuestOs::Windows;
    configuration.vmm.cloud_hv.runtime.platform.architecture = Some("x86_64".into());
    configuration.vmm.cloud_hv.runtime.boot = agentrun_node_config::BootSettings {
        kind: "uefi".into(),
        firmware: Some(agentrun_node_config::FirmwareSettings {
            sha256: "1".repeat(64),
            size_bytes: 4 << 20,
        }),
        firmware_state: None,
        disk: Some(agentrun_node_config::SectorSettings {
            logical_sector_bytes: 512,
            physical_sector_bytes: 512,
        }),
        vm_shape: None,
    };
    // A kernel whose attestation would fail is never read.
    let kernel = dir.path().join("vmlinux");
    std::fs::write(&kernel, b"kernel").unwrap();
    std::fs::write(dir.path().join("vmlinux.manifest"), "schema_version=9\n").unwrap();
    configuration.vmm.cloud_hv.kernel = Some(kernel);
    let disk = dir.path().join("agent.img");
    let bytes = vec![4u8; 4096];
    std::fs::write(&disk, &bytes).unwrap();
    let digest: String = sha2::Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let other = "a".repeat(64);
    std::fs::write(
        dir.path().join("agent.img.manifest"),
        format!(
            "format=agent-disk-fat32\nguest_os=windows\nvolume_label=ARAGENT\ndisk_guid={}\n\
             partition_guid={}\ndisk_sha256={digest}\nagent_sha256={other}\n\
             helper_sha256={other}\nagent_wire_version=1.3\n",
            DISK_GUID, PARTITION_GUID
        ),
    )
    .unwrap();
    configuration.vmm.tools_drive = Some(disk);
    let kit = super::guest_kit(&configuration, crate::backend::BackendKind::CloudHypervisor)
        .unwrap()
        .unwrap();
    assert_eq!(kit.runtime.os, agentrun_vmm_ir::GuestOs::Windows);
    assert_eq!(kit.runtime.boot, agentrun_vmm_ir::GuestBoot::Uefi);
    assert_eq!(kit.kernel, None);
    assert_eq!(kit.switcher_revision, None);
    assert_eq!(kit.tools.image.size_bytes, 4096);
}

#[test]
fn a_node_with_real_guests_sells_only_what_it_measured() {
    use std::path::PathBuf;
    let mut configuration = NodeConfiguration::default();
    let facts = |configuration: &NodeConfiguration, kind, dir: &str| {
        super::launch_facts_over(configuration, kind, &[PathBuf::from(dir)], &mounted)
    };
    let volumes = |kind, dir| {
        let facts = facts(&configuration, kind, dir);
        facts.map(|facts| facts.guest_volumes.len())
    };
    // The simulated backend goes on with a volume that stands in for one.
    assert_eq!(volumes(BackendKind::Simulated, "/data/x").unwrap(), 1);
    let unmeasured = volumes(BackendKind::Firecracker, "/data/x").unwrap_err();
    if cfg!(target_os = "linux") {
        assert!(unmeasured.to_string().contains("/data/x"), "{unmeasured}");
        assert_eq!(volumes(BackendKind::Firecracker, "/data/a").unwrap(), 1);
    }
    // A volume the operator keeps for the host is not sold in the shape of another.
    configuration.capacity.disk.volumes = vec![agentrun_node_config::VolumeSettings {
        mount: PathBuf::from("/data/a"),
        role: agentrun_node_config::VolumeRole::Internal,
        reserve_mib: None,
    }];
    assert!(facts(&configuration, BackendKind::Firecracker, "/data/a").is_err());
}

#[test]
fn the_threads_of_the_process_are_counted_and_the_lanes_never_wait_for_one() {
    let mut configuration = NodeConfiguration::default();
    let lanes = agentrun_node::LaneBounds::of(&configuration.node, 32);
    let total = super::thread_bound(&configuration, &lanes, 32).total();
    assert!((300..800).contains(&total), "{total}");
    assert_eq!(super::runtime_blocking_threads(&lanes), 512);
    configuration.node.lanes.starts = 2_000;
    let raised = agentrun_node::LaneBounds::of(&configuration.node, 32);
    assert!(super::runtime_blocking_threads(&raised) > 2_000);
    let bound = super::thread_bound(&configuration, &raised, 32);
    let error = bound.check(&[("pids.max".to_owned(), 1_000)]).unwrap_err();
    assert!(error.to_string().contains("pids.max is 1000"), "{error}");
}

#[test]
fn the_map_count_settles_the_largest_guest_and_the_blocks_guests_report() {
    let settled = |configuration: &NodeConfiguration, kind| {
        let control = configuration.control();
        let mut settings = EngineSettings::from_control(&control, 4, Charge::ZERO).unwrap();
        settle_mappings(&mut settings, configuration, kind, 65_530);
        (settings.page_reporting, settings.mapping_bound_mib / 1024)
    };
    let mut configuration = NodeConfiguration::default();
    let counted = PageReporting::BySize(Some(65_530));
    assert_eq!(
        settled(&configuration, BackendKind::Firecracker),
        (counted, 13)
    );
    // Cloud Hypervisor drops a block in place, and so does a Firecracker that is given none.
    let (_, cloud_hypervisor) = settled(&configuration, BackendKind::CloudHypervisor);
    assert!(cloud_hypervisor > 100, "{cloud_hypervisor}");
    configuration.machine.page_reporting_order = Some(9);
    let (order, bound) = settled(&configuration, BackendKind::Firecracker);
    assert_eq!(order, PageReporting::Fixed(9));
    assert!(bound > 13, "{bound}");
    configuration.machine.balloon_free_page_reporting = false;
    let (_, bound) = settled(&configuration, BackendKind::Firecracker);
    assert_eq!(bound, cloud_hypervisor);
}

#[test]
fn the_settings_that_a_guest_s_memory_depends_on_are_said_in_one_line() {
    let mut configuration = NodeConfiguration::default();
    assert_eq!(
        memory_settings(&configuration, true),
        "what a guest's memory depends on: machine.page_reporting_order=by_size \
         machine.trim_free_lists_secs=10 machine.given_back_huge_pages=false \
         remote_block.lower_dax=true"
    );
    configuration.machine.page_reporting_order = Some(6);
    configuration.machine.trim_free_lists_secs = 0;
    configuration.machine.given_back_huge_pages = true;
    let said = memory_settings(&configuration, false);
    for part in [
        "order=6 ",
        "lists_secs=0 ",
        "huge_pages=true ",
        "lower_dax=false",
    ] {
        assert!(said.contains(part), "{said}");
    }
}
