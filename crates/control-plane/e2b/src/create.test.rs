use std::collections::HashMap;

use agentrun_api::models::{
    CreateSource, EgressMode, ExpiryAction, NetworkInput, NetworkInspectionProfile,
    NetworkPolicySelection, PauseKind, RestoreFrom,
};
use agentrun_domain::MountSlots;
use agentrun_identity::{TemplateVersion, TenantId};
use serde_json::json;

use super::{AskedSize, CreatePlan, Start, restore, source, start};
use crate::backend::{ResolvedTemplate, Startup};
use crate::egress::Egress;
use crate::wire::decode;
use crate::wire::models::NewSandbox;

fn caller() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

fn body(value: serde_json::Value) -> NewSandbox {
    decode(value.to_string().as_bytes()).unwrap()
}

fn plan(value: serde_json::Value) -> crate::error::Result<CreatePlan> {
    CreatePlan::new(body(value), caller())
}

#[test]
fn the_sdk_default_create_translates_to_a_kill_at_fifteen_seconds() {
    // What the SDK sends when the caller names nothing but the template.
    let plan = plan(json!({
        "templateID": "base",
        "autoPause": false,
        "autoResume": {"enabled": false},
        "metadata": {},
        "envVars": {},
        "secure": true,
        "allow_internet_access": true
    }))
    .unwrap();
    assert_eq!(plan.template.to_string(), "tenant01/base");
    assert_eq!(plan.alias, "base");
    assert_eq!(plan.lifecycle.ttl_secs, Some(15));
    assert_eq!(plan.lifecycle.on_expiry, Some(ExpiryAction::Kill));
    assert_eq!(plan.lifecycle.expiry_pause_kind, None);
    assert_eq!(plan.lifecycle.auto_resume, Some(false));
    // Empty maps are absent, so the template's defaults apply.
    assert_eq!(plan.labels, None);
    assert_eq!(plan.env, None);
    assert_eq!(plan.volumes, crate::mounts::Volumes::default());
    assert_eq!(plan.egress, Egress::Default);
}

#[test]
fn every_field_translates() {
    let plan = plan(json!({
        "templateID": "other001/py:4",
        "timeout": 600,
        "autoPause": true,
        "autoPauseMemory": false,
        "autoResume": {"enabled": true},
        "metadata": {"app": "web"},
        "envVars": {"MODE": "prod", "_X1": ""},
        "network": {"denyOut": ["0.0.0.0/0"], "allowOut": ["example.com"], "allowPublicTraffic": false},
        "volumeMounts": [{"name": "s3://data", "path": "/mnt/data"}]
    }))
    .unwrap();
    assert_eq!(plan.template.to_string(), "other001/py@4");
    assert_eq!(plan.alias, "other001/py:4");
    assert_eq!(plan.lifecycle.ttl_secs, Some(600));
    assert_eq!(plan.lifecycle.on_expiry, Some(ExpiryAction::Pause));
    assert_eq!(
        plan.lifecycle.expiry_pause_kind,
        Some(PauseKind::FilesystemOnly)
    );
    assert_eq!(plan.lifecycle.auto_resume, Some(true));
    assert_eq!(plan.labels.as_ref().unwrap()["app"], "web");
    assert_eq!(plan.env.as_ref().unwrap()["MODE"], "prod");
    assert!(matches!(plan.egress, Egress::Inline(_)));
    let network = NetworkInput::new(
        EgressMode::Native,
        1,
        NetworkInspectionProfile::HttpTlsSni,
        NetworkPolicySelection::new(Vec::new()),
    );
    let template = resolved(Startup::Restorable);
    let request = plan
        .request(&template, Start::Restore, network.clone())
        .unwrap();
    assert_eq!(request.source, restore("tenant01/base@2".to_owned()));
    assert_eq!(request.lifecycle.unwrap().ttl_secs, Some(600));
    assert!(request.labels.is_some());
    assert!(request.env.is_some());
    assert_eq!(request.mounts.unwrap()[0].name, "vol0");
    assert!(request.live_fs.is_some());
    assert_eq!(request.network, Some(network));
    assert!(request.timeout_secs.is_none());
}

#[test]
fn auto_pause_memory_matters_only_with_auto_pause() {
    let plan = plan(json!({"templateID": "base", "autoPauseMemory": false})).unwrap();
    assert_eq!(plan.lifecycle.on_expiry, Some(ExpiryAction::Kill));
    assert_eq!(plan.lifecycle.expiry_pause_kind, None);
    let plan = super::CreatePlan::new(
        body(json!({"templateID": "base", "autoPause": true, "autoPauseMemory": true})),
        caller(),
    )
    .unwrap();
    assert_eq!(plan.lifecycle.expiry_pause_kind, None);
}

#[test]
fn refused_fields_name_themselves() {
    for (value, field) in [
        (json!({"templateID": "base", "mcp": {"servers": {}}}), "mcp"),
        (
            json!({"templateID": "base", "network": {"maskRequestHost": "${PORT}.example"}}),
            "network.maskRequestHost",
        ),
        (
            json!({"templateID": "base", "network": {"rules": {"example.com": []}}}),
            "network.rules",
        ),
    ] {
        let error = plan(value).unwrap_err();
        let answer = error.answer();
        assert_eq!(answer.status, 400);
        assert!(answer.message.starts_with(field), "{}", answer.message);
    }
}

#[test]
fn environment_names_values_and_totals_follow_the_native_rules() {
    // The schema refuses some of these before the translation does; either way it is a 400.
    let check_env_vars = |env: &HashMap<String, String>| -> crate::error::Result<()> {
        let create = json!({"templateID": "base", "envVars": env}).to_string();
        CreatePlan::new(decode(create.as_bytes())?, caller()).map(|_| ())
    };
    let ok: HashMap<String, String> = [("A".to_owned(), "x".repeat(32_768))].into();
    assert!(check_env_vars(&ok).is_ok());
    for name in ["", "1A", "A-B", "A B", "\u{e9}", &"A".repeat(257)] {
        let env: HashMap<String, String> = [(name.to_owned(), String::new())].into();
        assert_eq!(
            check_env_vars(&env).unwrap_err().answer().status,
            400,
            "{name:?}"
        );
    }
    let reserved: HashMap<String, String> =
        [("AGENTRUN_INTERNAL_TOKEN".to_owned(), String::new())].into();
    assert!(
        check_env_vars(&reserved)
            .unwrap_err()
            .to_string()
            .contains("reserved")
    );
    let long: HashMap<String, String> = [("A".to_owned(), "x".repeat(32_769))].into();
    assert_eq!(check_env_vars(&long).unwrap_err().answer().status, 400);
    // Five values of 32 KiB pass each value's bound but not the 128 KiB total.
    let total: HashMap<String, String> = (0..5)
        .map(|i| (format!("V{i}"), "x".repeat(32_000)))
        .collect();
    assert_eq!(check_env_vars(&total).unwrap_err().answer().status, 400);
    let many: HashMap<String, String> =
        (0..129).map(|i| (format!("V{i}"), String::new())).collect();
    assert_eq!(check_env_vars(&many).unwrap_err().answer().status, 400);
}

fn resolved(startup: Startup) -> ResolvedTemplate {
    ResolvedTemplate {
        version: TemplateVersion::parse("tenant01/base@2").unwrap(),
        artifact_id: "art1-tenant01-0123456789ab7123a123456789abcdef0".to_owned(),
        envd: true,
        envd_version: Some("0.8.0".to_owned()),
        startup,
        size: None,
        boots: true,
        mount_slots: MountSlots::default(),
    }
}

#[test]
fn a_startup_checkpoint_a_live_node_restores_makes_the_start_a_restore() {
    let begin = |startup, reference: &str| {
        let (from, start) = start(&resolved(startup), AskedSize::default()).unwrap();
        assert_eq!(from, startup);
        source(start, reference.to_owned())
    };
    match begin(Startup::Restorable, "tenant01/base@2") {
        CreateSource::RestoreSource(restore) => {
            assert_eq!(restore.template, "tenant01/base@2");
            assert!(matches!(restore.from, RestoreFrom::StartupRestore(_)));
        }
        other => panic!("expected a restore, got {other:?}"),
    }
    for startup in [Startup::Unprepared, Startup::OtherNetwork, Startup::NoNode] {
        match begin(startup, "tenant01/base") {
            CreateSource::BootSource(boot) => {
                assert_eq!(boot.template, "tenant01/base");
                assert!(boot.vcpus.is_none());
            }
            other => panic!("expected a boot of {startup:?}, got {other:?}"),
        }
    }
}

/// A size that the version's start does not state is not the one that a create names.
#[test]
fn a_size_nothing_states_is_booted_as_it_is_named() {
    let four = AskedSize::new(Some(4), None).unwrap();
    let mut template = resolved(Startup::Restorable);
    assert_eq!(
        start(&template, four).unwrap(),
        (Startup::OtherSize, Start::Boot(four))
    );
    template.boots = false;
    let refused = start(&template, four).unwrap_err().answer();
    assert_eq!(refused.status, 400);
    assert!(refused.message.starts_with("cpuCount"), "{refused:?}");
    assert!(AskedSize::new(Some(u64::MAX), None).is_err());
}
