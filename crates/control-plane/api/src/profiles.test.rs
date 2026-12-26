use agentrun_api::models as public;
use agentrun_identity::TenantId;
use agentrun_internal_api::models as internal;
use serde_json::json;

use super::{SourceText, WarmProfiles};

const TENANT: &str = "tenant01";
const OTHER: &str = "tenant02";

fn boot(template: &str, size: Option<(u32, u64)>) -> serde_json::Value {
    let mut source = json!({"kind": "boot", "template": template});
    if let Some((vcpus, mem_mib)) = size {
        source["vcpus"] = json!(vcpus);
        source["mem_mib"] = json!(mem_mib);
    }
    source
}

fn restore(template: &str) -> serde_json::Value {
    json!({"kind": "restore", "template": template})
}

fn network(inspection: &str) -> serde_json::Value {
    json!({"egress_mode": "native", "adapter_profile_version": 1, "inspection": inspection,
        "policy": {"restrictions": []}})
}

fn profile(
    tenant: &str,
    id: &str,
    source: serde_json::Value,
    network: Option<serde_json::Value>,
) -> internal::StoreWarmProfile {
    let mut profile = json!({"tenant_id": tenant, "id": id, "source": source, "count": 1,
        "last_failure": null, "created_at": 1, "updated_at": 1});
    if let Some(network) = network {
        profile["network"] = network;
    }
    serde_json::from_value(profile).unwrap()
}

fn index(profiles: Vec<internal::StoreWarmProfile>) -> WarmProfiles {
    WarmProfiles::of(&internal::TenantPolicySnapshot {
        warm_profiles: profiles,
        ..crate::testkit::snapshot(1, Vec::new())
    })
}

fn create(source: serde_json::Value) -> SourceText {
    let source: public::CreateSource = serde_json::from_value(source).unwrap();
    SourceText::of_create(&source).unwrap()
}

#[test]
fn a_create_finds_the_profile_written_as_it_is() {
    let profiles = index(vec![
        profile(TENANT, "latest", boot("team/base", None), None),
        profile(TENANT, "sized", boot("team/base", Some((4, 4_096))), None),
        profile(TENANT, "pinned", boot("team/base@3", None), None),
        profile(TENANT, "ready", restore("team/base"), None),
        profile(OTHER, "theirs", boot("team/other", None), None),
    ]);
    let tenant = TenantId::parse(TENANT).unwrap();
    let found = |source| {
        profiles
            .written(tenant, &create(source))
            .map(|profile| profile.profile.id.clone())
    };
    let startup = |template: &str| json!({"kind": "restore", "template": template, "from": {"kind": "startup"}});
    for (source, id) in [
        (boot("team/base", None), Some("latest")),
        (boot("team/base", Some((4, 4_096))), Some("sized")),
        (boot("team/base@3", None), Some("pinned")),
        (startup("team/base"), Some("ready")),
        // Another text is another source, also where it names the same version or size.
        (boot("team/base", Some((2, 2_048))), None),
        (boot("team/base@4", None), None),
        (startup("team/base@3"), None),
        (boot("team/other", None), None),
    ] {
        assert_eq!(found(source.clone()).as_deref(), id, "{source}");
    }
}

#[test]
fn a_resize_does_not_change_which_profile_is_written_the_same() {
    let mut source = boot("team/base", None);
    source["vcpus_resize"] = json!({"max_vcpus": 8});
    assert_eq!(create(source), create(boot("team/base", None)));
}

#[test]
fn a_restore_of_a_named_snapshot_is_written_as_no_profile() {
    let source = json!({"kind": "restore", "template": "team/base",
        "from": {"kind": "snapshot", "snapshot": "art1-tenant01-0190f000aaaa7bbb8ccc000000000001"}});
    let source: public::CreateSource = serde_json::from_value(source).unwrap();
    assert_eq!(SourceText::of_create(&source), None);
}

#[test]
fn a_network_that_does_not_decode_is_an_error_and_not_the_default() {
    let named = profile(
        TENANT,
        "named",
        boot("team/base", None),
        Some(network("packet")),
    );
    let readable = super::ResolvedProfile::of(&named, None);
    assert_eq!(
        readable.network().unwrap().unwrap().inspection,
        public::NetworkInspectionProfile::Packet
    );
    // As a newer store might hold it.
    let broken = super::ResolvedProfile {
        network: None,
        ..readable
    };
    assert!(broken.network().is_err());
    let none = super::ResolvedProfile::of(
        &profile(TENANT, "none", boot("team/base", None), None),
        None,
    );
    assert!(none.network().unwrap().is_none());
}
