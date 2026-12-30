//! Identities against the `identity/` vectors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_identity::{
    ArtifactId, ArtifactPurpose, DigestRoute, DiskVersionId, ExecutionId, InstanceId, NodeTag,
    OperationId, OwnPauseCause, SandboxId, TenantId, Uuid, request_digest,
};
use serde_json::Value;

fn load(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors")
        .join(name);
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_else(|| panic!("{key} in {v}"))
}

fn n(v: &Value, key: &str) -> u64 {
    v[key].as_u64().unwrap_or_else(|| panic!("{key} in {v}"))
}

fn op(v: &Value, key: &str) -> OperationId {
    OperationId::parse(s(v, key)).unwrap()
}

fn instance(v: &Value, key: &str) -> InstanceId {
    InstanceId::parse(s(v, key)).unwrap()
}

fn tenant(v: &Value) -> TenantId {
    TenantId::parse(s(v, "tenant")).unwrap()
}

fn tag(v: &Value) -> NodeTag {
    NodeTag::parse(s(v, "tag")).unwrap()
}

fn sandbox(v: &Value) -> SandboxId {
    SandboxId::parse(s(v, "sandbox")).unwrap()
}

#[test]
fn sandbox_ids_parse_into_their_parts() {
    for item in load("identity/sandbox-id.valid.json").as_array().unwrap() {
        let text = s(item, "text");
        let id = SandboxId::parse(text).unwrap();
        let expect = &item["expect"];
        assert_eq!(id.tenant().as_str(), s(expect, "tenant"));
        assert_eq!(hex::encode(id.id_bytes()), s(expect, "id_hex"));
        assert_eq!(id.tag().as_str(), s(expect, "tag"));
        assert_eq!(id.to_string(), text, "one spelling");
    }
}

#[test]
fn sandbox_ids_are_refused_in_order() {
    for item in load("identity/sandbox-id.invalid.json").as_array().unwrap() {
        let text = s(item, "text");
        let refusal = SandboxId::parse(text).unwrap_err().refusal().unwrap();
        assert_eq!(refusal.as_str(), s(&item["expect"], "refused"), "{text}");
    }
}

#[test]
fn disk_version_ids_parse_into_their_parts() {
    for item in load("identity/disk-version-id.valid.json")
        .as_array()
        .unwrap()
    {
        let text = s(item, "text");
        let id = DiskVersionId::parse(text).unwrap();
        let expect = &item["expect"];
        assert_eq!(id.sandbox().to_string(), s(expect, "sandbox"));
        assert_eq!(id.tenant().as_str(), s(expect, "tenant"));
        assert_eq!(id.tag().as_str(), s(expect, "tag"));
        assert_eq!(id.uuid().to_string(), s(expect, "uuid"));
        assert_eq!(id.to_string(), text, "one spelling");
    }
}

#[test]
fn disk_version_ids_are_refused_in_order() {
    for item in load("identity/disk-version-id.invalid.json")
        .as_array()
        .unwrap()
    {
        let text = s(item, "text");
        let refusal = DiskVersionId::parse(text).unwrap_err().refusal().unwrap();
        assert_eq!(refusal.as_str(), s(&item["expect"], "refused"), "{text}");
    }
}

#[test]
fn every_derivation_matches_its_vector() {
    let items = load("identity/derived.valid.json");
    let items = items.as_array().unwrap();
    assert_eq!(items.len(), 23);
    for item in items {
        let name = s(item, "name");
        let i = &item["inputs"];
        let got = match name {
            _ if name.starts_with("attempt_id") => SandboxId::create_attempt(
                tenant(i),
                op(i, "operation"),
                instance(i, "target_instance"),
                tag(i),
            )
            .to_string(),
            "fork child" => SandboxId::fork_child(
                tenant(i),
                op(i, "operation"),
                n(i, "accepted_at_ms"),
                u32::try_from(n(i, "slot")).unwrap(),
                instance(i, "target_instance"),
                tag(i),
            )
            .to_string(),
            "build recorder" => SandboxId::build_recorder(
                tenant(i),
                op(i, "operation"),
                instance(i, "target_instance"),
                tag(i),
            )
            .to_string(),
            "local fork child" => SandboxId::local_fork_child(
                tenant(i),
                op(i, "operation"),
                u32::try_from(n(i, "slot")).unwrap(),
                instance(i, "node_instance"),
                tag(i),
            )
            .to_string(),
            _ if name.starts_with("mutation") => {
                OperationId::mutation(tenant(i), s(i, "resource"), s(i, "key")).to_string()
            }
            "resume attempt" => {
                OperationId::resume_attempt(op(i, "request_operation"), n(i, "tenancy")).to_string()
            }
            "resume execution" => {
                ExecutionId::resume_execution(op(i, "attempt_operation")).to_string()
            }
            "archive artifact" => {
                ArtifactId::archive(sandbox(i), n(i, "tenancy"), op(i, "pause_operation"))
                    .to_string()
            }
            "disk version artifact" => {
                ArtifactId::disk_version(DiskVersionId::parse(s(i, "version")).unwrap()).to_string()
            }
            "traffic resume" => OperationId::traffic_resume(
                sandbox(i),
                n(i, "tenancy"),
                ExecutionId::parse(s(i, "execution")).unwrap(),
            )
            .to_string(),
            "own pause" => {
                let cause = match s(i, "cause") {
                    "expiry-pause" => OwnPauseCause::ExpiryPause,
                    "auto-pause" => OwnPauseCause::AutoPause,
                    "expiry-disk-pause" => OwnPauseCause::ExpiryDiskPause,
                    other => panic!("cause {other}"),
                };
                OperationId::own_pause(
                    sandbox(i),
                    cause,
                    i["anchor"].as_i64().unwrap(),
                    u32::try_from(n(i, "attempt")).unwrap(),
                )
                .to_string()
            }
            "replica round" => {
                OperationId::replica_round(sandbox(i), n(i, "tenancy"), n(i, "round")).to_string()
            }
            "handoff pause" => OperationId::handoff_pause(op(i, "migration_operation")).to_string(),
            _ if name.starts_with("operation artifact") => {
                let purpose = match s(i, "purpose") {
                    "fork-source" => ArtifactPurpose::ForkSource,
                    "startup-checkpoint" => ArtifactPurpose::StartupCheckpoint,
                    "template-publish" => ArtifactPurpose::TemplatePublish,
                    "template-publish-startup" => ArtifactPurpose::TemplatePublishStartup,
                    "toolkit" => ArtifactPurpose::Toolkit,
                    other => panic!("purpose {other}"),
                };
                let t = TenantId::parse("t0a1b2c3").unwrap();
                ArtifactId::of_operation(false, t, op(i, "operation"), purpose)
                    .uuid()
                    .to_string()
            }
            _ if name.starts_with("warm refill") => {
                OperationId::warm_refill(op(i, "source"), n(i, "fallback_ms")).to_string()
            }
            other => panic!("no derivation for vector {other:?}"),
        };
        assert_eq!(got, s(item, "expect"), "{name}");
    }
}

#[test]
fn request_digests_ignore_field_order_and_nulls() {
    let items = load("identity/request-digest.valid.json");
    let items = items.as_array().unwrap();
    for item in items {
        let route = DigestRoute::parse(s(item, "route")).unwrap();
        let digest = request_digest(route, &item["body"]).unwrap();
        assert_eq!(digest.to_string(), s(item, "expect"));
    }
    assert_eq!(items[0]["expect"], items[1]["expect"]);
}

/// The M0 slice: parse a sandbox ID, derive an attempt's sandbox ID from an operation and an
/// instance.
#[test]
fn the_foundations_slice() {
    let parsed = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    let operation = OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    assert_eq!(
        u128::from_be_bytes(*operation.as_bytes()),
        parsed.id(),
        "the parsed ID's 128 bits are the operation's"
    );
    let instance = InstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let attempt = SandboxId::create_attempt(parsed.tenant(), operation, instance, parsed.tag());
    assert_eq!(
        attempt.to_string(),
        "ar1-t0a1b2c3-03c61udfy6ro45jtbq61g27uw-n9x8y7w6"
    );
    // A derivation from a v7 operation keeps its time hint.
    assert_eq!(
        Uuid::from_bytes(attempt.id_bytes()).time_hint_ms(),
        operation.uuid().time_hint_ms()
    );
}
