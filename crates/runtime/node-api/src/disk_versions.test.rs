use agentrun_identity::Uuid;

use super::*;

fn section(copy: Option<String>) -> (TenantId, internal::NodeDiskVersions) {
    let tenant = TenantId::from_value(1_234_567).unwrap();
    let tag = agentrun_identity::NodeTag::from_value(42).unwrap();
    let sandbox = SandboxId::from_uuid(tenant, Uuid::now_v7(), tag);
    let document = format!("sha256:{}", "ab".repeat(32));
    let section = internal::NodeDiskVersions {
        durable: Some(internal::NodeDurableVersion {
            version_id: DiskVersionId::new(sandbox, Uuid::now_v7()).to_string(),
            size_bytes: 1 << 30,
            origin_id: "origin-a".to_owned(),
            document: document.clone(),
            objects: vec![internal::DiskVersionObject {
                name: document,
                bytes: 512,
                copy,
                new: None,
            }],
        }),
        ..internal::NodeDiskVersions::default()
    };
    (tenant, section)
}

#[test]
fn the_record_of_a_durable_version_is_read_for_its_tenant_alone() {
    let copy = CopyId::new_v7();
    let (tenant, section) = section(Some(copy.to_string()));
    let durable = durable_of(&tenant, Some(&section)).unwrap().unwrap();
    assert_eq!(durable.origin, "origin-a");
    assert_eq!(durable.size_bytes, 1 << 30);
    assert_eq!(durable.objects[0].name, durable.document);
    assert_eq!(durable.objects[0].copy, Some(copy));
    assert_eq!(durable_of(&tenant, None).unwrap(), None);
    // Another tenant's version is refused before the node reads a byte of it.
    let other = TenantId::from_value(7_654_321).unwrap();
    assert!(durable_of(&other, Some(&section)).is_err());
}

#[test]
fn an_object_without_a_copy_is_lost_and_one_with_a_wrong_name_is_no_record() {
    let (tenant, lost) = section(None);
    let durable = durable_of(&tenant, Some(&lost)).unwrap().unwrap();
    assert_eq!(durable.objects[0].copy, None);
    let (tenant, wrong) = section(Some("../secrets".to_owned()));
    let error = durable_of(&tenant, Some(&wrong)).unwrap_err();
    assert!(
        error.to_string().contains("disk_versions.durable"),
        "{error}"
    );
}
