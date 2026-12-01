#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Every identity both documents spell has the one spelling of `agentrun-identity`: a text its
//! parser takes, each schema takes, and a text its parser refuses, each schema refuses. A pattern
//! does not count, so a value past an identity's range is the parser's alone to refuse; the
//! samples here are spellings.

use agentrun_domain::ProviderName;
use agentrun_identity::{
    ArtifactId, AssignedName, ContentDigest, NodeId, NodeTag, ObjectDigest, SandboxId,
    TemplateName, TenantId, TenantName, ToolsRelease,
};
use serde_json::{Value, json};

type Schema = fn(&str) -> bool;

fn internal(name: &str, value: Value) -> bool {
    agentrun_internal_api::validate::validate(name, &value)
        .unwrap_or_else(|| panic!("the internal document has no schema {name}"))
        .is_ok()
}

fn public(name: &str, value: Value) -> bool {
    agentrun_api::validate::validate(name, &value)
        .unwrap_or_else(|| panic!("the public document has no schema {name}"))
        .is_ok()
}

/// Asserts that every schema agrees with the parser on every sample.
fn agree(what: &str, parser: impl Fn(&str) -> bool, schemas: &[(&str, Schema)], samples: &[&str]) {
    for sample in samples {
        let parsed = parser(sample);
        for (document, schema) in schemas {
            assert_eq!(
                schema(sample),
                parsed,
                "{what} {sample:?}: the {document} schema and the parser disagree"
            );
        }
    }
}

const LABELS: &[&str] = &[
    "node-a", "a", "0", "a-0", "a--b", "-a", "a-", "-", "A", "node_a", "a.b", "a b", "",
];

fn label_samples() -> Vec<String> {
    let mut samples: Vec<String> = LABELS.iter().map(|s| (*s).to_owned()).collect();
    samples.push("a".repeat(63));
    samples.push("a".repeat(64));
    samples.push(format!("{}-", "a".repeat(62)));
    samples
}

#[test]
fn node_ids_and_tenant_names_are_labels() {
    let samples = label_samples();
    let samples: Vec<&str> = samples.iter().map(String::as_str).collect();
    agree(
        "node ID",
        |t| NodeId::parse(t).is_ok(),
        &[("internal", |t| internal("NodeId", json!(t)))],
        &samples,
    );
    agree(
        "tenant name",
        |t| TenantName::parse(t).is_ok(),
        &[("internal", |t| internal("TenantName", json!(t)))],
        &samples,
    );
}

#[test]
fn tenant_ids_and_node_tags_are_eight_base36_characters() {
    let samples = [
        "t0a1b2c3",
        "00000000",
        "zzzzzzzz",
        "T0a1b2c3",
        "t0a1b2c",
        "t0a1b2c3d",
        "t0a1-2c3",
        "",
    ];
    agree(
        "tenant ID",
        |t| TenantId::parse(t).is_ok(),
        &[
            ("internal", |t| internal("TenantId", json!(t))),
            ("public", |t| public("TenantId", json!(t))),
        ],
        &samples,
    );
    agree(
        "node tag",
        |t| NodeTag::parse(t).is_ok(),
        &[("internal", |t| internal("NodeTag", json!(t)))],
        &samples,
    );
}

#[test]
fn sandbox_ids_have_one_spelling() {
    let valid = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
    let upper = valid.to_uppercase();
    let samples = [
        valid,
        upper.as_str(),
        "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w",
        "ar2-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
        "ar1_t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
        "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v-7n9x8y7w6",
        "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7W6",
    ];
    agree(
        "sandbox ID",
        |t| SandboxId::parse(t).is_ok(),
        &[
            ("internal", |t| internal("SandboxId", json!(t))),
            ("public", |t| public("SandboxId", json!(t))),
        ],
        &samples,
    );
}

#[test]
fn artifact_ids_take_any_uuid_text() {
    let samples = [
        "art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        "art1-pub-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        "art1-t0a1b2c3-d81ad76dac878987b263eacbb47292ec",
        "art1-t0a1b2c3-6f1d2c3b4a5948e7a6b5c4d3e2f10a9b",
        "art1-t0a1b2c3-0190F1E2D3C47A5B8C6D7E8F90A1B2C3",
        "art1-t0a1b2c3-0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3",
        "art1-T0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        "art1-pub-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        "art2-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        "art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c",
    ];
    agree(
        "artifact ID",
        |t| ArtifactId::parse(t).is_ok(),
        &[
            ("internal", |t| internal("ArtifactId", json!(t))),
            ("public", |t| public("ArtifactId", json!(t))),
        ],
        &samples,
    );
}

#[test]
fn template_names_and_tools_releases_are_named_alike() {
    let longest = format!("a{}", "b".repeat(127));
    let too_long = format!("{longest}c");
    let samples = [
        "python",
        "python-3.12",
        "py_3",
        "3py",
        ".python",
        "-python",
        "_python",
        "Python",
        "py/thon",
        "py@3",
        "",
        longest.as_str(),
        too_long.as_str(),
    ];
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    agree(
        "template name",
        |t| TemplateName::new(tenant, t).is_ok(),
        &[("public", |t| public("TemplateName", json!(t)))],
        &samples,
    );
    let release = format!("r{}", "1".repeat(63));
    let release_too_long = format!("{release}1");
    let samples = [
        "2026.11.0",
        "r1_b-2",
        "0",
        ".r",
        "R1",
        "r 1",
        "",
        release.as_str(),
        release_too_long.as_str(),
    ];
    agree(
        "tools release",
        |t| ToolsRelease::parse(t).is_ok(),
        &[
            ("internal", |t| internal("ToolsReleaseName", json!(t))),
            ("public", |t| public("ToolsReleaseName", json!(t))),
        ],
        &samples,
    );
}

#[test]
fn digests_and_object_names_have_one_spelling() {
    let hex = "ab".repeat(32);
    let digest = format!("sha256:{hex}");
    let upper = format!("sha256:{}", hex.to_uppercase());
    let short = format!("sha256:{}", &hex[..62]);
    let bare = hex.clone();
    let other = format!("sha512:{hex}");
    let samples = [
        digest.as_str(),
        upper.as_str(),
        short.as_str(),
        bare.as_str(),
        other.as_str(),
    ];
    agree(
        "content digest",
        |t| ContentDigest::parse(t).is_ok(),
        &[
            ("internal", |t| internal("ManifestDigest", json!(t))),
            ("internal", |t| internal("BlobDigest", json!(t))),
            ("public", |t| public("Digest", json!(t))),
            ("public", |t| public("ManifestDigest", json!(t))),
        ],
        &samples,
    );
    let names = [
        digest.as_str(),
        upper.as_str(),
        "uuid7:t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d",
        "uuid7:t0a1b2c3-01a22be779c04d9d9d9d9d9d9d9d9d9d",
        "uuid7:T0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d",
        "uuid7-t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d",
        "uuid7:t0a1b2c3-01a22be7-79c0-7d9d-9d9d-9d9d9d9d9d9d",
    ];
    agree(
        "object name",
        |t| ObjectDigest::parse(t).is_ok() || AssignedName::parse(t).is_ok(),
        &[("internal", |t| internal("OriginObjectName", json!(t)))],
        &names,
    );
    agree(
        "object key",
        |t| {
            t.strip_prefix("blobs/").is_some_and(|name| {
                ObjectDigest::parse(name).is_ok() || AssignedName::parse(name).is_ok()
            })
        },
        &[("internal", |t| internal("OriginObjectKey", json!(t)))],
        &names
            .iter()
            .map(|name| format!("blobs/{name}"))
            .collect::<Vec<_>>()
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
}

#[test]
fn a_provider_is_named_alike_wherever_a_mount_names_it() {
    let longest = format!("p{}", "0".repeat(63));
    let too_long = format!("{longest}0");
    let samples = [
        "s3-main",
        "s3.main-1",
        "s3-",
        "0",
        "s3_main",
        "-s3",
        ".s3",
        "S3",
        "",
        longest.as_str(),
        too_long.as_str(),
    ];
    agree(
        "provider name",
        |t| ProviderName::parse(t).is_ok(),
        &[
            ("internal", |t| {
                internal(
                    "TemplateMountSlot",
                    json!({"name": "data", "provider": t, "access": "read_only"}),
                )
            }),
            ("internal", |t| {
                internal(
                    "NodeMountSource",
                    json!({"kind": "provider", "provider": t}),
                )
            }),
            ("public", |t| {
                public(
                    "TemplateMountSlot",
                    json!({"name": "data", "provider": t, "access": "read_only"}),
                )
            }),
            ("public", |t| {
                public("MountSource", json!({"kind": "provider", "provider": t}))
            }),
        ],
        &samples,
    );
}

#[test]
fn uuids_have_one_spelling() {
    let samples = [
        "0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        "00000000000000000000000000000000",
        "0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3",
        "0190F1E2D3C47A5B8C6D7E8F90A1B2C3",
        "{0190f1e2d3c47a5b8c6d7e8f90a1b2c3}",
        "0190f1e2d3c47a5b8c6d7e8f90a1b2c",
        "0190f1e2d3c47a5b8c6d7e8f90a1b2c3a",
        "",
    ];
    agree(
        "UUID",
        |t| agentrun_identity::Uuid::parse(t).is_ok(),
        &[
            ("internal", |t| internal("OperationId", json!(t))),
            ("public", |t| public("OperationId", json!(t))),
            ("internal", |t| internal("ExecutionId", json!(t))),
            ("public", |t| public("ExecutionId", json!(t))),
        ],
        &samples,
    );
}
