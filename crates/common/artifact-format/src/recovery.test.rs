use agentrun_identity::{ArtifactId, OperationId, SandboxId, Tenancy};

use super::RecoveryBinding;

#[test]
fn the_binding_derives_the_recovery_checkpoints_id() {
    let binding = RecoveryBinding {
        sandbox: SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap(),
        tenancy: Tenancy(7),
        operation: OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap(),
    };
    let expected = ArtifactId::parse("art1-t0a1b2c3-ecd9f8ab3546847b803c9cfcd8ad1b93").unwrap();
    assert_eq!(binding.artifact_id(), expected);
    binding.check(expected).unwrap();
    let other = RecoveryBinding {
        tenancy: Tenancy(8),
        ..binding
    };
    assert!(other.check(expected).is_err());
}
