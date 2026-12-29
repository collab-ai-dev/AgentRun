use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{SandboxId, Uuid};
use serde_json::{Value, json};

use super::*;
use crate::testkit::{TENANT, policy};

const GIB: u64 = 1 << 30;

fn tenant() -> TenantId {
    TenantId::parse(TENANT).unwrap()
}

/// A version of a sandbox of `tenant`.
fn version(tenant: &str) -> String {
    numbered_version(tenant, 7)
}

/// The version `number` of a sandbox of `tenant`: two numbers are two versions.
fn numbered_version(tenant: &str, number: u128) -> String {
    let sandbox =
        SandboxId::parse(&format!("ar1-{tenant}-0123456789abcdefghijklmno-nodeaaaa")).unwrap();
    DiskVersionId::new(sandbox, Uuid::from_bytes(number.to_be_bytes())).to_string()
}

fn request(more: Value) -> public::CreateSandboxRequest {
    let mut body = json!({"source": {"kind": "boot", "template": "base"}});
    for (name, value) in more.as_object().unwrap() {
        body[name] = value.clone();
    }
    serde_json::from_value(body).unwrap()
}

fn disk(more: Value) -> Result<Option<DataDisk>> {
    of_request(tenant(), &policy(TENANT, 1, false), &request(more))
}

fn refused(more: Value) -> (PublicCode, String) {
    let error = disk(more).unwrap_err();
    (error.public_code(OperationKind::Create), error.to_string())
}

#[test]
fn a_create_that_names_no_disk_has_none() {
    assert!(disk(json!({})).unwrap().is_none());
    let (code, message) = refused(json!({"disk_versions": {}}));
    assert_eq!(code, PublicCode::InvalidRequest);
    assert!(
        message.contains("neither data_disk nor the root"),
        "{message}"
    );
    // Versions of the root alone: no mount, and the rules of the create.
    let root = disk(json!({"disk_versions": {"root": true, "rules": {"keep_last_count": 4}}}))
        .unwrap()
        .unwrap();
    assert!(root.mount.is_none() && root.space_bytes == 0);
    assert_eq!(root.versions.root, Some(true));
    assert_eq!(
        root.versions
            .rules
            .as_ref()
            .and_then(|rules| rules.keep_last_count),
        Some(4)
    );
    // A root that begins as a version: the create goes to that version's node.
    let begins = disk(json!({"disk_versions": {"root_from_version": version(TENANT)}}))
        .unwrap()
        .unwrap();
    assert!(begins.origin().is_some() && begins.versions.root.is_none());
}

#[test]
fn the_disk_is_a_mount_of_its_own_name_and_the_space_is_written_down() {
    let asked =
        json!({"data_disk": {"path": "/work", "size_gib": 2, "owner": "1000", "mode": 493}});
    let disk = disk(asked).unwrap().unwrap();
    let mount = serde_json::to_value(&disk.mount).unwrap();
    assert_eq!(
        mount,
        json!({
            "name": "data-disk", "guest_path": "/work", "snapshot_policy": "excluded",
            "source": {
                "kind": "ephemeral", "size_bytes": 2 * GIB, "fs": "ext4", "owner": "1000",
                "mode": 493, "keeps_versions": true,
            },
        })
    );
    // The tenant named no rule: the policy's count holds the newest, and the space is the
    // size of the disk.
    assert_eq!(
        serde_json::to_value(&disk.versions).unwrap(),
        json!({"rules": {"keep_last_count": 100, "max_bytes": 2 * GIB}})
    );
    assert_eq!(disk.space_bytes, 2 * GIB);
    assert!(disk.from_version.is_none());
}

#[test]
fn rules_that_the_tenant_names_stay_and_a_time_takes_no_count() {
    let asked = json!({
        "data_disk": {"path": "/work", "size_gib": 1},
        "disk_versions": {"rules": {"keep_last_secs": 3600, "max_bytes": 5 << 20}},
    });
    let disk = disk(asked).unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(&disk.versions).unwrap(),
        json!({"rules": {"keep_last_secs": 3600, "max_bytes": 5 << 20}})
    );
    assert_eq!(disk.space_bytes, 5 << 20);
}

#[test]
fn the_policy_bounds_the_disk_and_the_space_together_and_fills_the_count() {
    let asked = || request(json!({"data_disk": {"path": "/work", "size_gib": 4}}));
    let mut tenant_policy = policy(TENANT, 1, false);
    // 4 GiB and as much for its versions.
    tenant_policy.data_disk_gib_max = Some(8);
    assert!(
        of_request(tenant(), &tenant_policy, &asked())
            .unwrap()
            .is_some()
    );
    tenant_policy.data_disk_gib_max = Some(7);
    let error = of_request(tenant(), &tenant_policy, &asked()).unwrap_err();
    assert_eq!(
        error.public_code(OperationKind::Create),
        PublicCode::InvalidRequest
    );
    assert!(
        error.to_string().contains("above the tenant's 7 GiB"),
        "{error}"
    );
    // A smaller space makes room.
    let smaller = request(json!({
        "data_disk": {"path": "/work", "size_gib": 4},
        "disk_versions": {"rules": {"max_bytes": GIB}},
    }));
    assert!(
        of_request(tenant(), &tenant_policy, &smaller)
            .unwrap()
            .is_some()
    );
    tenant_policy.data_disk_gib_max = Some(0);
    let error = of_request(tenant(), &tenant_policy, &asked()).unwrap_err();
    assert!(error.to_string().contains("allows no data disk"), "{error}");

    let mut tenant_policy = policy(TENANT, 1, false);
    tenant_policy.disk_version_keep_last_count = Some(0);
    let disk = of_request(tenant(), &tenant_policy, &asked())
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::to_value(&disk.versions).unwrap(),
        json!({"rules": {"max_bytes": 4 * GIB}})
    );
    tenant_policy.disk_version_keep_last_count = Some(7);
    let disk = of_request(tenant(), &tenant_policy, &asked())
        .unwrap()
        .unwrap();
    assert_eq!(disk.versions.rules.unwrap().keep_last_count, Some(7));
}

#[test]
fn what_a_cell_cannot_keep_is_refused_by_name() {
    let own = version(TENANT);
    for (more, code, says) in [
        (
            json!({"data_disk": {"path": "/work", "size_gib": 1},
                   "disk_versions": {"rules": {"keep_last_count": 4294967296u64}}}),
            PublicCode::InvalidRequest,
            "keep_last_count",
        ),
        (
            json!({"data_disk": {"path": "/work", "size_gib": 1, "from_version": own, "mode": 448}}),
            PublicCode::InvalidRequest,
            "fresh disk alone",
        ),
        (
            json!({"data_disk": {"path": "/work", "size_gib": 1, "from_version": version("tenant02")}}),
            PublicCode::NotFound,
            "no such disk version",
        ),
        (
            json!({"data_disk": {"path": "/work", "size_gib": 1, "from_version": "dv1-nothing"}}),
            PublicCode::NotFound,
            "no such disk version",
        ),
        (
            json!({"data_disk": {"path": "/work", "size_gib": 1},
                   "mounts": [{"name": "data-disk", "guest_path": "/other", "snapshot_policy": "excluded",
                               "source": {"kind": "ephemeral", "size_bytes": GIB, "fs": "ext4"}}]}),
            PublicCode::InvalidRequest,
            "mounts[0].name",
        ),
    ] {
        let (was, message) = refused(more.clone());
        assert_eq!(was, code, "{more}: {message}");
        assert!(message.contains(says), "{more}: {message}");
    }
    let restore = json!({
        "source": {"kind": "restore", "from": {"kind": "startup"}, "template": "base"},
        "data_disk": {"path": "/work", "size_gib": 1},
    });
    let restore: public::CreateSandboxRequest = serde_json::from_value(restore).unwrap();
    let error = of_request(tenant(), &policy(TENANT, 1, false), &restore).unwrap_err();
    assert!(error.to_string().contains("only a boot"), "{error}");
}

#[test]
fn a_disk_that_begins_as_a_version_names_it_and_a_replicated_tenant_has_none() {
    let own = version(TENANT);
    let asked = json!({"data_disk": {"path": "/work", "size_gib": 1, "from_version": own}});
    let disk = disk(asked.clone()).unwrap().unwrap();
    assert_eq!(
        disk.from_version.map(|version| version.to_string()),
        Some(own.clone())
    );
    assert_eq!(
        serde_json::to_value(&disk.mount).unwrap()["source"]["from_version"],
        own
    );
    let mut replicated = policy(TENANT, 1, false);
    replicated.replica_period_secs = Some(30);
    let error = of_request(tenant(), &replicated, &request(asked)).unwrap_err();
    assert_eq!(
        error.public_code(OperationKind::Create),
        PublicCode::UnsupportedCombination
    );
    assert!(error.to_string().contains("replica"), "{error}");
}

#[test]
fn the_root_s_version_says_the_node_and_the_data_disk_s_alone_may_be_elsewhere() {
    let id = |text: &str| Some(DiskVersionId::parse(text).unwrap());
    let (data, root) = (version(TENANT), numbered_version(TENANT, 8));
    let begins = |data: Option<&str>, root: Option<&str>| {
        let mut more = json!({
            "data_disk": {"path": "/work", "size_gib": 1}, "disk_versions": {},
        });
        if let Some(data) = data {
            more["data_disk"]["from_version"] = json!(data);
        }
        if let Some(root) = root {
            more["disk_versions"]["root_from_version"] = json!(root);
        }
        let disk = disk(more).unwrap().unwrap();
        assert_eq!(disk.size_bytes, GIB);
        (disk.origin(), disk.may_be_elsewhere())
    };
    assert_eq!(begins(None, None), (None, None));
    assert_eq!(begins(Some(&data), None), (id(&data), id(&data)));
    assert_eq!(begins(None, Some(&root)), (id(&root), None));
    assert_eq!(begins(Some(&data), Some(&root)), (id(&root), id(&data)));
    // One version of both disks was never uploaded.
    assert_eq!(begins(Some(&root), Some(&root)), (id(&root), None));
}
