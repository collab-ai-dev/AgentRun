use agentrun_scheduling::{MountDemand, PlacementConstraints, RestoreFormat, Subject};

use super::subjects_of;

/// Refusals and fault scores are kept by these: one left out would never match again.
#[test]
fn a_create_names_everything_a_node_may_lack_and_nothing_else() {
    assert!(subjects_of(&PlacementConstraints::default()).is_empty());
    let checkpoint = "art1-aaaaaaaa-0190f5a87c3e7d4a9b2c1234567890ab";
    let constraints = PlacementConstraints {
        template: Some("aaaaaaaa/base@1".parse().unwrap()),
        memory_image: Some(checkpoint.parse().unwrap()),
        origin: Some("s3-main".to_owned()),
        cpu_template: Some("t2".to_owned()),
        restore_format: Some(RestoreFormat {
            family: "firecracker".to_owned(),
            revision: 3,
        }),
        memory_backends: vec!["device".to_owned(), "map".to_owned()],
        root_realizations: vec!["served".to_owned()],
        mounts: vec![MountDemand {
            provider: "nfs".to_owned(),
            count: 2,
        }],
        required_capabilities: vec!["gpu".to_owned()],
        ..PlacementConstraints::default()
    };
    assert_eq!(
        subjects_of(&constraints),
        [
            Subject::Template("aaaaaaaa/base@1".to_owned()),
            Subject::Artifact(checkpoint.to_owned()),
            Subject::Origin("s3-main".to_owned()),
            Subject::CpuTemplate("t2".to_owned()),
            Subject::RestoreFormat("firecracker".to_owned()),
            Subject::MemoryBackend("device".to_owned()),
            Subject::MemoryBackend("map".to_owned()),
            Subject::RootRealization("served".to_owned()),
            Subject::MountProvider("nfs".to_owned()),
            Subject::Constraint("gpu".to_owned()),
        ]
    );
}
