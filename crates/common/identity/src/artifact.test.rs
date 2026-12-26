use super::*;

#[test]
fn private_and_published_ids_round_trip() {
    for text in [
        "art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        "art1-pub-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
    ] {
        let id = ArtifactId::parse(text).unwrap();
        assert_eq!(id.to_string(), text);
        assert_eq!(id.is_published(), text.contains("-pub-"));
    }
    assert!(ArtifactId::parse("art2-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").is_err());
    assert!(ArtifactId::parse("art1-T0A1B2C3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").is_err());
    assert!(ArtifactId::parse("art1-pub-t0a1b2c3-0190f1e2").is_err());
}

#[test]
fn an_operation_artifact_is_the_same_on_a_retry() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let op = OperationId::parse("6f1d2c3b4a5948e7a6b5c4d3e2f10a9b").unwrap();
    let a = ArtifactId::of_operation(false, tenant, op, ArtifactPurpose::ForkSource);
    assert_eq!(
        a,
        ArtifactId::of_operation(false, tenant, op, ArtifactPurpose::ForkSource)
    );
    assert_ne!(
        a,
        ArtifactId::of_operation(false, tenant, op, ArtifactPurpose::Toolkit)
    );
}

#[test]
fn assigned_names_are_v7() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let name = AssignedName::new_v7(tenant);
    assert_eq!(AssignedName::parse(&name.to_string()).unwrap(), name);
    assert!(AssignedName::parse("uuid7:t0a1b2c3-6f1d2c3b4a5948e7a6b5c4d3e2f10a9b").is_err());
}

#[test]
fn every_other_spelling_of_an_artifact_id_is_refused() {
    const UUID: &str = "0190f1e2d3c47a5b8c6d7e8f90a1b2c3";
    for text in [
        String::new(),
        format!("t0a1b2c3-{UUID}"),
        format!("art1{UUID}"),
        "art1-t0a1b2c3".to_owned(),
        "art1-pub-t0a1b2c3".to_owned(),
        "art1-t0a1b2c3-0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3".to_owned(),
        format!("art1-t0a1b2c3-{}", UUID.to_uppercase()),
        format!("art1-T0A1B2C3-{UUID}"),
        format!("art1-t0a1-{UUID}"),
        format!("art1-pubt0a1b2c3-{UUID}"),
        format!("art1-pub-pub-t0a1b2c3-{UUID}"),
        format!("ART1-t0a1b2c3-{UUID}"),
        format!("art1-t0a1b2c3-{UUID}-"),
        format!(" art1-t0a1b2c3-{UUID}"),
    ] {
        assert!(ArtifactId::parse(&text).is_err(), "{text:?}");
    }
}

#[test]
fn a_private_and_a_published_id_never_look_alike() {
    let uuid = Uuid::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    for (tenant, published, text) in [
        (
            "t0a1b2c3",
            false,
            "art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        ),
        (
            "t0a1b2c3",
            true,
            "art1-pub-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        ),
        // Tenants whose own ID begins as the marker does.
        (
            "pubc0001",
            false,
            "art1-pubc0001-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        ),
        (
            "pubc0001",
            true,
            "art1-pub-pubc0001-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        ),
    ] {
        let id = ArtifactId::new(published, TenantId::parse(tenant).unwrap(), uuid);
        assert_eq!(id.to_string(), text);
        let read = ArtifactId::parse(text).unwrap();
        assert_eq!(read, id);
        assert_eq!(
            (read.is_published(), read.tenant().as_str(), read.uuid()),
            (published, tenant, uuid)
        );
    }
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    assert_ne!(
        ArtifactId::new(false, tenant, uuid),
        ArtifactId::new(true, tenant, uuid)
    );
}

#[test]
fn the_id_of_a_recovery_checkpoint_follows_its_sandbox_its_tenancy_and_its_pause() {
    let sandbox = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    let other = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w7").unwrap();
    let pause = OperationId::parse("6f1d2c3b4a5948e7a6b5c4d3e2f10a9b").unwrap();
    let later = OperationId::parse("6f1d2c3b4a5948e7a6b5c4d3e2f10a9c").unwrap();
    let id = ArtifactId::archive(sandbox, 0, pause);
    assert_eq!(id, ArtifactId::archive(sandbox, 0, pause));
    assert!(!id.is_published());
    assert_eq!(id.tenant(), sandbox.tenant());
    assert_eq!(id.uuid().version(), 8);
    let ids = std::collections::BTreeSet::from([
        id,
        ArtifactId::archive(sandbox, 1, pause),
        ArtifactId::archive(sandbox, 0, later),
        ArtifactId::archive(other, 0, pause),
    ]);
    assert_eq!(ids.len(), 4);
}

#[test]
fn an_assigned_name_states_its_tenant_and_a_uuid_of_version_7() {
    const V7: &str = "0190f1e2d3c47a5b8c6d7e8f90a1b2c3";
    let good = format!("uuid7:t0a1b2c3-{V7}");
    assert_eq!(AssignedName::parse(&good).unwrap().to_string(), good);
    for text in [
        format!("uuid7:{V7}"),
        format!("uuid7:-{V7}"),
        format!("uuid7:T0A1B2C3-{V7}"),
        format!("uuid7:t0a1b2c-{V7}"),
        format!("md5:t0a1b2c3-{V7}"),
        format!("sha256:t0a1b2c3-{V7}"),
        "uuid7:t0a1b2c3-0190f1e2d3c44a5b8c6d7e8f90a1b2c3".to_owned(),
        "uuid7:t0a1b2c3-0190f1e2d3c48a5b8c6d7e8f90a1b2c3".to_owned(),
    ] {
        assert!(AssignedName::parse(&text).is_err(), "{text}");
    }
    // The hex of a name is no content digest: it is half as long.
    assert!(crate::ObjectDigest::parse(&format!("sha256:{V7}")).is_err());
}

#[test]
fn each_assigned_name_is_a_new_one() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let names: std::collections::HashSet<_> =
        (0..1_000).map(|_| AssignedName::new_v7(tenant)).collect();
    assert_eq!(names.len(), 1_000);
}
