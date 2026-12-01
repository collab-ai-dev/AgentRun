use super::{
    Fate, FlattenEnd, FlattenOutcome, HydrationJob, HydratorOutcome, JobKind, ObjectFate, valid_key,
};
use crate::records::RecordVersion;
use crate::testkit::content;

#[test]
fn a_key_is_printable_with_no_separator() {
    assert!(valid_key("memory-abc"));
    assert!(valid_key("rootfs-sha256:00"));
    assert!(!valid_key(""));
    assert!(!valid_key("a/b"));
    assert!(!valid_key("a b"));
    assert!(!valid_key(".."));
    assert!(!valid_key(&"k".repeat(257)));
}

#[test]
fn a_job_reads_with_an_unknown_kind() {
    let job: HydrationJob = serde_json::from_str(
        r#"{"version":{"major":1,"minor":0},"key":"k","kind":"later","tenant_id":"t0a1b2c3","objects":[]}"#,
    )
    .unwrap();
    assert_eq!(job.kind, JobKind::Unknown);
}

#[test]
fn an_outcome_tags_each_fate() {
    let agentrun_artifact_format::ObjectName::Content(digest) = content(b"x") else {
        unreachable!()
    };
    let outcome = HydratorOutcome {
        version: RecordVersion::CURRENT,
        objects: vec![
            ObjectFate {
                digest,
                fate: Fate::Warmed { fetched_bytes: 9 },
            },
            ObjectFate {
                digest,
                fate: Fate::Failed {
                    reason: "no".into(),
                },
            },
        ],
        hot: None,
    };
    let json = serde_json::to_value(&outcome).unwrap();
    assert_eq!(json["objects"][0]["fate"], "warmed");
    assert_eq!(json["objects"][0]["fetched_bytes"], 9);
    assert_eq!(json["objects"][1]["fate"], "failed");
    let back: HydratorOutcome = serde_json::from_value(json).unwrap();
    assert_eq!(back, outcome);
}

#[test]
fn a_flatten_outcome_tags_its_end() {
    let outcome = FlattenOutcome {
        version: RecordVersion::CURRENT,
        key: "k".into(),
        end: FlattenEnd::Failed {
            reason: "digest".into(),
            retryable: false,
            out_of_space: false,
        },
    };
    let json = serde_json::to_value(&outcome).unwrap();
    assert_eq!(json["end"], "failed");
    assert_eq!(json["retryable"], false);
    assert_eq!(
        serde_json::from_value::<FlattenOutcome>(json).unwrap(),
        outcome
    );
}
