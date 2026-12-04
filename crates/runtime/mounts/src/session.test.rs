use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;

use agentrun_domain::MountAccess;
use agentrun_identity::OperationId;

use super::*;
use crate::declaration::ScratchFs;
use crate::scratch::ScratchShape;
use crate::test_support::{foreign, host, provider, sandbox, sibling, volume};

fn domain() -> MountDomain {
    MountDomain::of_sandbox(&sandbox())
}

fn provider_identity(access: MountAccess, holder: Option<SandboxId>) -> SessionIdentity {
    provider_identity_of(access, holder, domain(), None, None)
}

fn provider_identity_of(
    access: MountAccess,
    holder: Option<SandboxId>,
    domain: MountDomain,
    subpath: Option<crate::declaration::Subpath>,
    credential: Option<crate::declaration::SecretRef>,
) -> SessionIdentity {
    SessionIdentity::Provider {
        provider: provider("s3"),
        driver: "s3".to_string(),
        volume: volume("bucket"),
        subpath,
        access,
        credential,
        domain,
        holder,
    }
}

#[test]
fn an_id_is_its_kinds_prefix_and_a_digest() {
    let dir = SessionIdentity::Directory {
        path: host("/srv/data"),
        access: MountAccess::ReadOnly,
        domain: domain(),
    };
    let id = dir.id();
    assert!(id.as_str().starts_with("dir-"), "{id}");
    assert_eq!(id.as_str().len(), 4 + 64);
    assert_eq!(id.kind(), MountSessionKind::Directory);
    assert_eq!(MountSessionId::parse(id.as_str()).unwrap(), id);
    assert_eq!(dir.id(), id, "the derivation is stable");

    let exporter = SessionIdentity::Exporter {
        inner: id.clone(),
        access: MountAccess::ReadOnly,
        cache: CachePreset::SharedConservative,
        holder: crate::test_support::sandbox(),
    };
    assert!(exporter.id().as_str().starts_with("exp-"));
    assert_eq!(exporter.inner(), Some(&id));
    assert!(
        provider_identity(MountAccess::ReadOnly, None)
            .id()
            .as_str()
            .starts_with("prov-")
    );
    let base = SessionIdentity::ScratchBase {
        shape: ScratchShape::new(ScratchFs::Ext4, 4).unwrap(),
    };
    assert!(base.id().as_str().starts_with("base-"));
    assert_eq!(base.domain(), None);
}

#[test]
fn the_id_is_the_identity_crates_derivation() {
    let dir = SessionIdentity::Directory {
        path: host("/srv/data"),
        access: MountAccess::ReadOnly,
        domain: domain(),
    };
    assert_eq!(
        dir.id(),
        MountSessionId::directory("/srv/data", "read_only", sandbox().tenant())
    );
    let holder = sandbox();
    let provider = provider_identity(MountAccess::Exclusive, Some(holder));
    assert_eq!(
        provider.id(),
        MountSessionId::provider(&ProviderSession {
            provider: "s3",
            driver: "s3",
            volume: "bucket",
            subpath: None,
            access: "exclusive",
            credential: None,
            tenant: sandbox().tenant(),
            holder: Some(holder),
        })
    );
    let text = serde_json::to_string(&provider.id()).unwrap();
    assert_eq!(
        serde_json::from_str::<MountSessionId>(&text).unwrap(),
        provider.id()
    );
}

#[test]
fn two_mounts_share_a_session_only_when_their_identities_are_equal() {
    let a = provider_identity(MountAccess::ReadOnly, None);
    assert_eq!(a.id(), provider_identity(MountAccess::ReadOnly, None).id());
    assert_ne!(
        a.id(),
        provider_identity(MountAccess::SharedWrite, None).id()
    );
    let other_domain = provider_identity_of(
        MountAccess::ReadOnly,
        None,
        MountDomain::of_sandbox(&foreign()),
        None,
        None,
    );
    assert_ne!(
        a.id(),
        other_domain.id(),
        "the domain is part of the identity"
    );
    let with_subpath = provider_identity_of(
        MountAccess::ReadOnly,
        None,
        domain(),
        Some(crate::declaration::Subpath::parse("u/1").unwrap()),
        None,
    );
    assert_ne!(a.id(), with_subpath.id());
    let with_credential = provider_identity_of(
        MountAccess::ReadOnly,
        None,
        domain(),
        None,
        Some(crate::declaration::SecretRef::parse("key").unwrap()),
    );
    assert_ne!(a.id(), with_credential.id());
}

#[test]
fn an_exclusive_session_names_its_holder() {
    let one = provider_identity(MountAccess::Exclusive, Some(sandbox()));
    let two = provider_identity(MountAccess::Exclusive, Some(sibling()));
    assert_ne!(one.id(), two.id());
}

#[test]
fn phase_changes_follow_the_table() {
    use SessionPhase::{Acquiring, Quarantined, Ready, Releasing};
    let allowed = [
        (Acquiring, Ready),
        (Acquiring, Releasing),
        (Acquiring, Quarantined),
        (Ready, Releasing),
        (Ready, Quarantined),
        (Releasing, Quarantined),
        (Quarantined, Releasing),
        (Quarantined, Ready),
    ];
    for from in SessionPhase::ALL {
        for to in SessionPhase::ALL {
            assert_eq!(
                from.can_become(to),
                allowed.contains(&(from, to)),
                "{from:?} -> {to:?}"
            );
        }
    }
}

#[test]
fn a_record_round_trips() {
    let record = SessionRecord::acquiring(
        provider_identity(MountAccess::Exclusive, Some(sandbox())),
        OperationId::new_create(),
        1_700_000_000_000,
    )
    .ready(Endpoint::NfsServer { port: 20049 });
    let text = serde_json::to_string(&record).unwrap();
    let back: SessionRecord = serde_json::from_str(&text).unwrap();
    assert_eq!(back, record);
    assert_eq!(back.phase, SessionPhase::Ready);
}

#[test]
fn a_directory_is_proved_without_following_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    std::fs::create_dir(&real).unwrap();
    let path = HostPath::from_path(&real).unwrap();
    assert_eq!(
        prove_directory(&path).unwrap(),
        Endpoint::Directory { path: path.clone() }
    );

    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert!(prove_directory(&HostPath::from_path(&link).unwrap()).is_err());

    let file = dir.path().join("file");
    std::fs::write(&file, b"x").unwrap();
    assert!(prove_directory(&HostPath::from_path(&file).unwrap()).is_err());
    assert!(prove_directory(&HostPath::from_path(&dir.path().join("gone")).unwrap()).is_err());
}

#[test]
fn a_socket_is_proved_by_kind_owner_and_mode() {
    // A short directory: a socket address holds at most 107 bytes.
    let dir = tempfile::Builder::new().prefix("m").tempdir().unwrap();
    let path = dir.path().join("fs.sock");
    let _listener = UnixListener::bind(&path).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    let host_path = HostPath::from_path(&path).unwrap();
    assert_eq!(
        prove_socket(&host_path).unwrap(),
        Endpoint::Socket {
            path: host_path.clone()
        }
    );
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o722)).unwrap();
    assert!(prove_socket(&host_path).is_err(), "writable by others");

    let file = dir.path().join("plain");
    std::fs::write(&file, b"").unwrap();
    assert!(prove_socket(&HostPath::from_path(&file).unwrap()).is_err());
    assert!(prove_socket(&host(&format!("/{}", "s".repeat(107)))).is_err());
}

#[test]
fn a_scratch_base_is_a_plain_read_only_file_of_its_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("base.img");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(4096).unwrap();
    let host_path = HostPath::from_path(&path).unwrap();
    assert!(prove_scratch_base(&host_path, 4096).is_err(), "writable");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    assert!(prove_scratch_base(&host_path, 4096).is_ok());
    assert!(
        prove_scratch_base(&host_path, 8192).is_err(),
        "another size"
    );
}

#[test]
fn an_nfs_server_is_a_port() {
    assert_eq!(
        prove_nfs_server(20049).unwrap(),
        Endpoint::NfsServer { port: 20049 }
    );
    assert!(prove_nfs_server(0).is_err());
}

#[test]
fn each_source_takes_its_kind_of_session() {
    assert_eq!(
        session_kind(SourceKind::HostDirectory),
        Some(MountSessionKind::Exporter)
    );
    assert_eq!(
        session_kind(SourceKind::ExternalSocket),
        Some(MountSessionKind::Socket)
    );
    assert_eq!(
        session_kind(SourceKind::Ephemeral),
        Some(MountSessionKind::ScratchBase)
    );
    assert_eq!(
        session_kind(SourceKind::Provider),
        Some(MountSessionKind::Provider)
    );
    assert_eq!(session_kind(SourceKind::InBand), None);
}

#[test]
fn the_encoding_of_an_id_is_pinned() {
    // A ledger row outlives the process: the same identity names the same session after an
    // upgrade. The value is the shared hash over `agentrun-mount-session`, the kind and the
    // shape's filesystem and size, computed apart.
    let base = SessionIdentity::ScratchBase {
        shape: ScratchShape::new(ScratchFs::Ext4, 4).unwrap(),
    };
    assert_eq!(
        base.id().as_str(),
        "base-2b21fa75cb3fa675218876f19cb84a33cc1a5673c7e78db42c1d2b09d674c22c"
    );
}
