use agentrun_domain::{SandboxClass, SandboxLimits, Size, WarmScope};
use agentrun_internal_api::models as internal;

use super::{frozen_of, local_key, set_warm, stock_carries, stock_held};

fn spec(key: &str) -> internal::NodeWarmSpec {
    internal::NodeWarmSpec {
        key: key.to_owned(),
        frozen: Some(false),
        network_open: Some(false),
    }
}

#[test]
fn a_bare_template_is_keyed_as_a_standalone_node_keys_its_own_stock() {
    let scope = WarmScope::of_limits(&SandboxLimits::default());
    let key = local_key(
        "base",
        Size::new(2, 1024).unwrap(),
        SandboxClass::LatencySensitive,
        scope,
    );
    assert_eq!(key, format!("local:base:2x1024:latency_sensitive:{scope}"));
    assert_eq!(frozen_of(&key), format!("{key}:frozen"));
}

#[test]
fn a_domain_key_freezes_in_its_own_form() {
    let key = agentrun_domain::WarmKey::boot(
        agentrun_identity::ArtifactId::parse("art1-t0a1b2c3-0190f000aaaa7bbb8ccc000000000001")
            .unwrap(),
        None,
        Size::new(1, 512).unwrap(),
        agentrun_domain::GuestNetworkShape::parse("native.1").unwrap(),
        SandboxClass::BestEffort,
        WarmScope::of_limits(&SandboxLimits::default()),
    );
    let frozen = frozen_of(key.as_str());
    assert!(frozen.starts_with("frozen:"), "{frozen}");
    assert_eq!(frozen, key.frozen().unwrap().as_str());
}

#[test]
fn only_a_boot_builds_stock() {
    let mut boot = internal::NodeStart::NodeBootConfigured(internal::NodeBootConfigured {
        kind: internal::node_boot_configured::Kind::BootConfigured,
        template_ref: "base".to_owned(),
        application: None,
        mounts: None,
        live_fs: None,
        toolkit_mounts: None,
        export_path: None,
        warm: None,
        vcpus_max: None,
        mem_resize: None,
    });
    set_warm(&mut boot, spec("local:base")).unwrap();
    let internal::NodeStart::NodeBootConfigured(boot) = boot else {
        panic!("not a boot");
    };
    assert_eq!(boot.warm.unwrap().key, "local:base");
    let mut restore =
        internal::NodeStart::NodeRestoreStartupLocal(internal::NodeRestoreStartupLocal {
            kind: internal::node_restore_startup_local::Kind::RestoreStartupLocal,
            template_ref: "base".to_owned(),
            application: None,
            warm: None,
            mounts: None,
            live_fs: None,
            toolkit_mounts: None,
            export_path: None,
        });
    assert!(set_warm(&mut restore, spec("local:base")).is_err());
}

#[test]
fn only_a_no_warm_naming_stock_held_is_asked_again() {
    let answer = |outcome, code: Option<internal::InternalErrorCode>| internal::NodeTakeResponse {
        outcome,
        sandbox: None,
        error: code.map(|code| internal::InternalError {
            code,
            message: "held".to_owned(),
            retryable: true,
            request_id: agentrun_identity::Uuid::now_v7(),
        }),
    };
    assert!(stock_held(&answer(
        internal::NodeTakeOutcome::NoWarm,
        Some(internal::InternalErrorCode::StockHeld)
    )));
    assert!(!stock_held(&answer(
        internal::NodeTakeOutcome::NoWarm,
        None
    )));
    assert!(!stock_held(&answer(
        internal::NodeTakeOutcome::NoWarm,
        Some(internal::InternalErrorCode::NoWarm)
    )));
    assert!(!stock_held(&answer(
        internal::NodeTakeOutcome::Rejected,
        Some(internal::InternalErrorCode::StockHeld)
    )));
}

#[test]
fn a_create_of_providers_volumes_alone_takes_stock() {
    let mount = |kind: &str| -> agentrun_api::models::MountDeclaration {
        let source = match kind {
            "provider" => serde_json::json!({"kind": "provider", "provider": "fs", "volume": "v1",
                "access": "exclusive"}),
            _ => serde_json::json!({"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"}),
        };
        serde_json::from_value(serde_json::json!({
            "name": kind, "guest_path": format!("/{kind}"), "source": source,
            "snapshot_policy": "excluded"
        }))
        .unwrap()
    };
    assert!(stock_carries(None));
    assert!(stock_carries(Some(&[])));
    assert!(stock_carries(Some(&[mount("provider")])));
    // Stock is built with no mount, and a device mount joins a boot alone.
    assert!(!stock_carries(Some(&[mount("ephemeral")])));
    assert!(!stock_carries(Some(&[
        mount("provider"),
        mount("ephemeral")
    ])));
}
