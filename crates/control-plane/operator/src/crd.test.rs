use kube::CustomResourceExt;

use super::*;

#[test]
fn the_sandbox_definition_is_namespaced_with_status_and_a_short_name() {
    let crd = Sandbox::crd();
    assert_eq!(crd.metadata.name.as_deref(), Some("sandboxes.agentrun.io"));
    assert_eq!(crd.spec.group, "agentrun.io");
    assert_eq!(crd.spec.scope, "Namespaced");
    assert_eq!(crd.spec.names.short_names, Some(vec!["sbx".to_owned()]));
    let version = &crd.spec.versions[0];
    assert_eq!(version.name, "v1alpha1");
    assert!(version.served && version.storage);
    assert!(
        version
            .subresources
            .as_ref()
            .and_then(|s| s.status.as_ref())
            .is_some()
    );
    let schema = serde_json::to_value(version.schema.as_ref().unwrap()).unwrap();
    let spec = &schema["openAPIV3Schema"]["properties"]["spec"];
    assert_eq!(spec["required"], serde_json::json!(["template"]));
    for field in [
        "template",
        "fromSnapshot",
        "pause",
        "vcpus",
        "memMib",
        "labels",
    ] {
        assert!(spec["properties"][field].is_object(), "{field}");
    }
    let status = &schema["openAPIV3Schema"]["properties"]["status"]["properties"];
    for field in [
        "observedGeneration",
        "phase",
        "sandboxId",
        "endpoint",
        "operationId",
        "appliedSpec",
        "appliedPause",
        "createStartedAt",
        "conditions",
    ] {
        assert!(status[field].is_object(), "{field}");
    }
}

#[test]
fn the_batch_definition_has_its_fields() {
    let crd = SandboxBatch::crd();
    assert_eq!(
        crd.metadata.name.as_deref(),
        Some("sandboxbatches.agentrun.io")
    );
    assert_eq!(crd.spec.names.short_names, Some(vec!["sbatch".to_owned()]));
    let schema = serde_json::to_value(crd.spec.versions[0].schema.as_ref().unwrap()).unwrap();
    let spec = &schema["openAPIV3Schema"]["properties"]["spec"]["properties"];
    for field in [
        "template",
        "replicas",
        "vcpus",
        "memMib",
        "shardSize",
        "labels",
    ] {
        assert!(spec[field].is_object(), "{field}");
    }
    let status = &schema["openAPIV3Schema"]["properties"]["status"]["properties"];
    for field in [
        "observedGeneration",
        "sandboxIds",
        "ready",
        "failed",
        "appliedSpec",
        "sentThrough",
        "unsettled",
        "createStartedAt",
        "conditions",
    ] {
        assert!(status[field].is_object(), "{field}");
    }
}

#[test]
fn a_spec_refuses_unknown_fields_and_defaults_its_shard() {
    let bad = serde_json::json!({"template": "o/t", "lifecycle": {}});
    assert!(serde_json::from_value::<SandboxSpec>(bad).is_err());
    let batch: SandboxBatchSpec =
        serde_json::from_value(serde_json::json!({"template": "o/t", "replicas": 3})).unwrap();
    assert_eq!(batch.shard_size, MAX_SHARD);
}

#[test]
fn a_label_names_the_resource_and_a_call_what_it_changes() {
    assert_eq!(sandbox_key("u1"), "k8s:u1:1");
    assert_eq!(replica_key("u1", 7), "k8s:u1:1:7");
    assert_eq!(change_key("u1", 3, "pause", "e-9"), "k8s:u1:3:pause:e-9");
    assert_eq!(kill_key("u1", "s-1"), "k8s:u1:kill:s-1");
}
