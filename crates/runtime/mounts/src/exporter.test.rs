#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::time::{Duration, Instant};

use agentrun_domain::MountAccess;
use agentrun_identity::OperationId;
use agentrun_vmm_ir::HostPath;

use super::{Exporter, ExporterManifest, virtiofsd_args};
use crate::declaration::CachePreset;
use crate::domain::MountDomain;
use crate::provider::{AcquireDisposition, AcquireRequest, Health, Provider, Release};
#[cfg(target_os = "linux")]
use crate::session::Endpoint;
use crate::session::{SessionIdentity, SessionRecord};

fn host(path: &Path) -> HostPath {
    HostPath::from_path(path).unwrap()
}

fn session(shared: &Path, access: MountAccess, cache: CachePreset) -> SessionRecord {
    let tenant = agentrun_identity::TenantId::from_value(7).unwrap();
    let sandbox = agentrun_identity::SandboxId::from_uuid(
        tenant,
        agentrun_identity::Uuid::now_v7(),
        agentrun_identity::NodeTag::from_value(1).unwrap(),
    );
    let inner = SessionIdentity::Directory {
        path: host(shared),
        access,
        domain: MountDomain::of_sandbox(&sandbox),
    };
    SessionRecord::acquiring(
        SessionIdentity::Exporter {
            inner: inner.id(),
            access,
            cache,
            holder: crate::test_support::sandbox(),
        },
        OperationId::new_create(),
        1,
    )
}

#[test]
fn the_daemon_s_arguments_name_its_socket_its_directory_its_cache_and_a_read_only_export() {
    let socket = HostPath::new("/run/agentrun/virtiofsd/exp-1.sock").unwrap();
    let shared = HostPath::new("/srv/data").unwrap();
    assert_eq!(
        virtiofsd_args(
            &socket,
            &shared,
            MountAccess::ReadOnly,
            CachePreset::ImmutableLongTtl
        ),
        [
            "--socket-path=/run/agentrun/virtiofsd/exp-1.sock",
            "--shared-dir=/srv/data",
            "--cache=always",
            "--readonly",
        ]
    );
    assert_eq!(
        virtiofsd_args(
            &socket,
            &shared,
            MountAccess::Exclusive,
            CachePreset::ExclusiveWriteback
        )[2..],
        ["--cache=auto", "--writeback"]
    );
    assert_eq!(
        virtiofsd_args(
            &socket,
            &shared,
            MountAccess::SharedWrite,
            CachePreset::SharedConservative
        )[2..],
        ["--cache=auto"]
    );
}

#[test]
fn a_session_without_a_daemon_is_missing_not_applied_and_released() {
    let dir = tempfile::tempdir().unwrap();
    let exporter = Exporter::new("/nonexistent/virtiofsd".into(), dir.path().join("exp"));
    let record = session(
        dir.path(),
        MountAccess::ReadOnly,
        CachePreset::SharedConservative,
    );
    assert_eq!(exporter.probe(&record).unwrap(), Health::Missing);
    assert_eq!(
        exporter.disposition(&record).unwrap(),
        AcquireDisposition::NotApplied
    );
    assert_eq!(exporter.release(&record, soon()).unwrap(), Release::Done);
    assert!(exporter.manifest(&record.id).is_none());
}

#[test]
fn a_manifest_of_another_session_is_not_the_session_s() {
    let dir = tempfile::tempdir().unwrap();
    let exporter = Exporter::new("/nonexistent/virtiofsd".into(), dir.path().to_path_buf());
    let mine = session(
        dir.path(),
        MountAccess::ReadOnly,
        CachePreset::SharedConservative,
    );
    let other = session(
        dir.path(),
        MountAccess::Exclusive,
        CachePreset::ExclusiveWriteback,
    );
    let manifest = ExporterManifest {
        session: other.id.clone(),
        pid: 1,
        start_ticks: 1,
        socket: exporter.socket(&other.id).unwrap(),
        shared_dir: host(dir.path()),
    };
    // Two sessions whose names share their first digits: the files are the other's.
    std::fs::write(
        exporter.file(&mine.id, "json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    assert!(exporter.manifest(&mine.id).is_none());
    // A stop leaves them, and an acquire is refused.
    exporter.stop(&mine.id).unwrap();
    assert!(exporter.file(&mine.id, "json").exists());
    let error = exporter
        .start(
            &mine.id,
            &host(dir.path()),
            MountAccess::ReadOnly,
            CachePreset::SharedConservative,
            Instant::now() + Duration::from_secs(1),
        )
        .unwrap_err();
    assert!(
        matches!(error, crate::error::MountError::Misplaced { .. }),
        "{error:?}"
    );
}

#[test]
fn a_daemon_s_files_are_named_by_the_first_digits_of_its_session() {
    let dir = tempfile::tempdir().unwrap();
    let exporter = Exporter::new("/nonexistent/virtiofsd".into(), dir.path().to_path_buf());
    let record = session(
        dir.path(),
        MountAccess::ReadOnly,
        CachePreset::SharedConservative,
    );
    let socket = exporter.socket(&record.id).unwrap();
    let name = socket
        .as_path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let full = record.id.to_string();
    let (kind, digits) = full.split_once('-').unwrap();
    assert_eq!(
        name,
        format!("{kind}-{}.sock", &digits[..super::NAME_DIGITS])
    );
    assert_eq!(name.len(), super::SOCKET_NAME_BYTES);
    assert_eq!(
        exporter
            .file(&record.id, "json")
            .file_name()
            .unwrap()
            .to_string_lossy(),
        format!("{kind}-{}.json", &digits[..super::NAME_DIGITS])
    );
    assert_eq!(
        exporter.socket_path_bytes(),
        socket.as_path().as_os_str().len()
    );
}

#[test]
fn a_socket_path_past_a_unix_socket_s_bound_is_refused_before_a_daemon_starts() {
    let dir = tempfile::tempdir().unwrap();
    let record = session(
        dir.path(),
        MountAccess::ReadOnly,
        CachePreset::SharedConservative,
    );
    let at = |bytes: usize| {
        // A directory whose daemon socket's path is `bytes` long.
        let base = dir.path().as_os_str().len() + 1;
        let pad = bytes - base - 1 - super::SOCKET_NAME_BYTES;
        Exporter::new(
            "/nonexistent/virtiofsd".into(),
            dir.path().join("d".repeat(pad)),
        )
    };
    let fits = at(107);
    assert_eq!(fits.socket_path_bytes(), 107);
    assert!(fits.socket(&record.id).is_ok());
    let past = at(108);
    let error = past.socket(&record.id).unwrap_err();
    assert!(
        matches!(
            error,
            crate::error::MountError::SocketPath {
                bytes: 108,
                most: 107,
                ..
            }
        ),
        "{error:?}"
    );
    assert!(
        agentrun_error::ErrorExt::status_code(&error)
            == agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::NodeInfeasible)
    );
    assert!(!past.dir().exists(), "nothing is created");
}

#[test]
fn an_acquire_needs_the_directory_session_s_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let exporter = Exporter::new("/nonexistent/virtiofsd".into(), dir.path().to_path_buf());
    let record = session(
        dir.path(),
        MountAccess::ReadOnly,
        CachePreset::SharedConservative,
    );
    let refused = exporter
        .acquire(&AcquireRequest {
            session: &record,
            operation: record.operation,
            credential: None,
            inner: None,
            deadline: Instant::now() + Duration::from_secs(1),
        })
        .unwrap_err();
    assert!(
        refused.to_string().contains("directory session"),
        "{refused}"
    );
}

/// A stand-in daemon: it binds the socket its `--socket-path` names and waits.
#[cfg(target_os = "linux")]
fn fake_daemon(dir: &Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("fake-virtiofsd");
    std::fs::write(
        &path,
        "#!/bin/sh\n\
         for arg; do case \"$arg\" in --socket-path=*) sock=\"${arg#--socket-path=}\";; esac; done\n\
         exec python3 -c 'import socket, sys, time\n\
s = socket.socket(socket.AF_UNIX)\n\
s.bind(sys.argv[1])\n\
s.listen(1)\n\
time.sleep(600)' \"$sock\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

// Linux alone: the exporter identifies its daemon by `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
#[test]
fn a_daemon_is_started_adopted_by_its_manifest_probed_and_stopped() {
    let dir = tempfile::Builder::new()
        .prefix("ex")
        .tempdir_in("/tmp")
        .unwrap();
    let shared = dir.path().join("shared");
    std::fs::create_dir(&shared).unwrap();
    let exporter = Exporter::new(fake_daemon(dir.path()), dir.path().join("exp"));
    let mut record = session(
        &shared,
        MountAccess::ReadOnly,
        CachePreset::ImmutableLongTtl,
    );
    let inner = Endpoint::Directory {
        path: host(&shared),
    };
    let request = |record: &SessionRecord| {
        exporter.acquire(&AcquireRequest {
            session: record,
            operation: record.operation,
            credential: None,
            inner: Some(&inner),
            deadline: Instant::now() + Duration::from_secs(10),
        })
    };
    let endpoint = request(&record).unwrap();
    assert_eq!(
        endpoint,
        Endpoint::Socket {
            path: exporter.socket(&record.id).unwrap()
        }
    );
    let manifest = exporter.manifest(&record.id).unwrap();
    assert_eq!(manifest.shared_dir, host(&shared));

    // A replay, or a restarted node, adopts the daemon that runs: no second one starts.
    assert_eq!(request(&record).unwrap(), endpoint);
    assert_eq!(exporter.manifest(&record.id).unwrap().pid, manifest.pid);
    assert_eq!(
        exporter.disposition(&record).unwrap(),
        AcquireDisposition::Applied(endpoint.clone())
    );
    record = record.ready(endpoint.clone());
    assert_eq!(exporter.probe(&record).unwrap(), Health::Healthy);

    // The release stops it and removes its files.
    assert_eq!(exporter.release(&record, soon()).unwrap(), Release::Done);
    assert!(!super::runs(manifest.pid, manifest.start_ticks));
    assert!(exporter.manifest(&record.id).is_none());
    assert!(!manifest.socket.as_path().exists());
    assert_eq!(exporter.probe(&record).unwrap(), Health::Missing);
}

// Linux alone: the exporter identifies its daemon by `/proc/<pid>/stat`.
#[cfg(target_os = "linux")]
#[test]
fn a_daemon_that_dies_is_missing_and_one_that_never_binds_fails_the_acquire() {
    let dir = tempfile::Builder::new()
        .prefix("ex")
        .tempdir_in("/tmp")
        .unwrap();
    let shared = dir.path().join("shared");
    std::fs::create_dir(&shared).unwrap();
    let exporter = Exporter::new(fake_daemon(dir.path()), dir.path().join("exp"));
    let record = session(
        &shared,
        MountAccess::Exclusive,
        CachePreset::ExclusiveWriteback,
    );
    let inner = Endpoint::Directory {
        path: host(&shared),
    };
    let endpoint = exporter
        .acquire(&AcquireRequest {
            session: &record,
            operation: record.operation,
            credential: None,
            inner: Some(&inner),
            deadline: Instant::now() + Duration::from_secs(10),
        })
        .unwrap();
    let manifest = exporter.manifest(&record.id).unwrap();
    super::signal(manifest.pid, rustix::process::Signal::KILL);
    let until = Instant::now() + Duration::from_secs(5);
    while super::runs(manifest.pid, manifest.start_ticks) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    let ready = record.ready(endpoint);
    assert_eq!(exporter.probe(&ready).unwrap(), Health::Missing);
    assert_eq!(
        exporter.disposition(&record).unwrap(),
        AcquireDisposition::NotApplied
    );

    let silent = Exporter::new("/bin/true".into(), dir.path().join("silent"));
    let failed = silent
        .acquire(&AcquireRequest {
            session: &record,
            operation: record.operation,
            credential: None,
            inner: Some(&inner),
            deadline: Instant::now() + Duration::from_secs(10),
        })
        .unwrap_err();
    assert!(
        failed.to_string().contains("binding its socket"),
        "{failed}"
    );
    assert!(
        silent.manifest(&record.id).is_none(),
        "its files are removed"
    );
}

// Linux alone, and root alone: the shipped virtiofsd sandboxes itself in namespaces.
#[cfg(target_os = "linux")]
#[test]
fn the_shipped_virtiofsd_serves_a_directory_where_the_host_has_it() {
    let binary = Path::new("/usr/libexec/virtiofsd");
    if !binary.exists() || !rustix::process::geteuid().is_root() {
        eprintln!("skipped: no /usr/libexec/virtiofsd, or not root");
        return;
    }
    let dir = tempfile::Builder::new()
        .prefix("ex")
        .tempdir_in("/tmp")
        .unwrap();
    let shared = dir.path().join("shared");
    std::fs::create_dir(&shared).unwrap();
    let exporter = Exporter::new(binary.to_path_buf(), dir.path().join("exp"));
    let record = session(
        &shared,
        MountAccess::ReadOnly,
        CachePreset::SharedConservative,
    );
    let inner = Endpoint::Directory {
        path: host(&shared),
    };
    let endpoint = exporter
        .acquire(&AcquireRequest {
            session: &record,
            operation: record.operation,
            credential: None,
            inner: Some(&inner),
            deadline: Instant::now() + Duration::from_secs(10),
        })
        .unwrap();
    assert_eq!(
        exporter.probe(&record.ready(endpoint)).unwrap(),
        Health::Healthy
    );
    assert_eq!(exporter.release(&record, soon()).unwrap(), Release::Done);
    assert!(exporter.manifest(&record.id).is_none());
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}
