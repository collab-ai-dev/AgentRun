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
