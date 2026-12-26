use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::testkit::{node_record, policy, snapshot};

fn boot() -> BootSnapshot {
    BootSnapshot {
        tenants: vec![internal::TenantRecord {
            tenant_id: "tenant01".into(),
            name: "acme".into(),
            created_at: 1,
        }],
        policies: snapshot(3, vec![policy("tenant01", 2, false)]),
        nodes: internal::NodeRegistrySnapshot {
            epoch: "e".to_owned(),
            revision: 2,
            nodes: vec![node_record(
                "nodea",
                agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
                "node0001",
                "http://nodea",
            )],
        },
        nodes_read: ReadStart {
            monotonic_ns: None,
            unix_ms: 77,
        },
        tools: Some(internal::ToolsReleases {
            releases: Vec::new(),
        }),
        ceilings: vec![internal::NetworkPolicyMetadata {
            tenant_id: "tenant01".into(),
            reference: internal::NetworkPolicyReference {
                policy_id: "ceiling".into(),
                version: "1".into(),
            },
            content_digest: format!("sha256:{}", "a".repeat(64)),
            state: internal::NetworkPolicyVersionState::Active,
            revision: 4,
            catalog_epoch: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        }],
    }
}

fn refusal(path: &Path) -> String {
    BootSnapshot::read(path).unwrap_err().to_string()
}

#[test]
fn a_snapshot_round_trips_and_only_its_owner_reads_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boot.json");
    assert!(BootSnapshot::read(&path).unwrap().is_none());
    boot().write(&path, "api-0", 1_000).unwrap();
    let kept = BootSnapshot::read(&path).unwrap().unwrap();
    assert_eq!(kept.snapshot, boot());
    assert_eq!(kept.age(61_000), Duration::from_secs(60));
    assert_eq!(kept.age(0), Duration::ZERO, "a clock that went back");
    let mut newer = boot();
    newer.policies.revision += 1;
    newer.tenants.clear();
    newer.write(&path, "api-0", 2_000).unwrap();
    assert_eq!(BootSnapshot::read(&path).unwrap().unwrap().snapshot, newer);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        1,
        "no temporary file is left"
    );
}

#[test]
fn a_missing_directory_is_made_for_its_owner_alone() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("a/b");
    let path = parent.join("boot.json");
    boot().write(&path, "api-0", 1_000).unwrap();
    assert!(BootSnapshot::read(&path).unwrap().is_some());
    let mode = std::fs::metadata(&parent).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn a_file_that_was_cut_changed_or_written_by_another_build_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boot.json");
    boot().write(&path, "api-0", 1_000).unwrap();
    let whole = std::fs::read(&path).unwrap();

    std::fs::write(&path, &whole[..whole.len() / 2]).unwrap();
    assert!(refusal(&path).contains("cut or changed"));

    let mut changed = whole.clone();
    let at = changed.len() - 10;
    changed[at] ^= 1;
    std::fs::write(&path, &changed).unwrap();
    assert!(refusal(&path).contains("cut or changed"));

    let text = String::from_utf8(whole.clone()).unwrap();
    std::fs::write(&path, text.replacen("\"format\":2", "\"format\":3", 1)).unwrap();
    assert!(refusal(&path).contains("format 3"));

    // The file of a build before the format line.
    std::fs::write(&path, b"{\"tenants\": []}\n").unwrap();
    assert!(refusal(&path).contains("header"));
    std::fs::write(&path, b"{\"tenants\": []}").unwrap();
    assert!(refusal(&path).contains("no header line"));

    std::fs::write(&path, &whole).unwrap();
    assert!(BootSnapshot::read(&path).unwrap().is_some());
}

#[test]
fn a_file_another_may_write_and_a_link_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boot.json");
    boot().write(&path, "api-0", 1_000).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
    assert!(refusal(&path).contains("may write it"));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let link = dir.path().join("link.json");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(BootSnapshot::read(&link).is_err());
}

#[test]
fn a_write_that_fails_leaves_the_old_file_and_no_other() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boot.json");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("held"), b"x").unwrap();
    boot().write(&path, "api-0", 1_000).unwrap_err();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn two_writers_leave_one_whole_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boot.json");
    std::thread::scope(|scope| {
        for writer in 0..4_u64 {
            let path = &path;
            scope.spawn(move || {
                for round in 0..20 {
                    boot().write(path, &format!("api-{writer}"), round).unwrap();
                    assert!(BootSnapshot::read(path).unwrap().is_some());
                }
            });
        }
    });
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}
