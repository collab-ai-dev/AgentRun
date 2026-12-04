use std::path::{Path, PathBuf};

use clap::Parser;
use serde_json::Value;

use super::*;

fn deploy() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy")
}

fn yaml_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            yaml_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "yaml" || e == "yml") {
            out.push(path);
        }
    }
}

fn documents(path: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap();
    serde_saphyr::from_multiple::<Value>(&text)
        .unwrap_or_else(|e| panic!("{} does not parse: {e}", path.display()))
        .into_iter()
        .filter(|d| !d.is_null())
        .collect()
}

fn all() -> Vec<(PathBuf, Value)> {
    let mut files = Vec::new();
    yaml_files(&deploy(), &mut files);
    files.sort();
    assert!(!files.is_empty());
    files
        .into_iter()
        .flat_map(|p| documents(&p).into_iter().map(move |d| (p.clone(), d)))
        .collect()
}

#[test]
fn every_deployment_configuration_parses_as_kubernetes_objects() {
    for (path, doc) in all() {
        assert!(
            doc["apiVersion"].is_string(),
            "{}: no apiVersion",
            path.display()
        );
        assert!(doc["kind"].is_string(), "{}: no kind", path.display());
    }
}

#[test]
fn every_kustomization_names_files_that_exist() {
    for (path, doc) in all() {
        if doc["kind"] != "Kustomization" {
            continue;
        }
        let dir = path.parent().unwrap();
        for resource in doc["resources"].as_array().unwrap() {
            let target = dir.join(resource.as_str().unwrap());
            assert!(
                target.exists(),
                "{} names {}",
                path.display(),
                target.display()
            );
        }
    }
}

#[test]
fn the_shipped_resource_definitions_are_the_derived_ones() {
    let shipped = std::fs::read_to_string(deploy().join("kubernetes/operator/crds.yaml")).unwrap();
    assert_eq!(
        shipped,
        crds_yaml().unwrap(),
        "regenerate with `agentrun-operator --print-crds`"
    );
    let docs = serde_saphyr::from_multiple::<Value>(&shipped).unwrap();
    let names: Vec<&str> = docs
        .iter()
        .filter_map(|d| d["metadata"]["name"].as_str())
        .collect();
    assert_eq!(
        names,
        vec!["sandboxes.agentrun.io", "sandboxbatches.agentrun.io"]
    );
}

fn pod_specs() -> Vec<(String, Value)> {
    all()
        .into_iter()
        .filter(|(_, d)| d["kind"] == "Deployment")
        .map(|(_, d)| {
            (
                d["metadata"]["name"].as_str().unwrap().to_owned(),
                d["spec"]["template"]["spec"].clone(),
            )
        })
        .collect()
}

#[test]
fn only_the_operator_mounts_a_service_account_token() {
    let pods = pod_specs();
    assert!(pods.len() >= 6);
    for (name, spec) in pods {
        let mounts = spec["automountServiceAccountToken"].as_bool();
        if name == "agentrun-operator" {
            assert_eq!(mounts, Some(true));
            assert_eq!(spec["serviceAccountName"], "agentrun-operator");
        } else {
            assert_eq!(mounts, Some(false), "{name} mounts a service account token");
        }
    }
}

#[test]
fn the_operator_runs_one_replica_recreated_with_a_role_on_its_resources() {
    let docs = all();
    let deployment = docs
        .iter()
        .find(|(_, d)| d["kind"] == "Deployment" && d["metadata"]["name"] == "agentrun-operator")
        .unwrap();
    assert_eq!(deployment.1["spec"]["replicas"], 1);
    assert_eq!(deployment.1["spec"]["strategy"]["type"], "Recreate");
    let role = docs.iter().find(|(_, d)| d["kind"] == "Role").unwrap();
    let rules = role.1["rules"].to_string();
    for resource in [
        "sandboxes",
        "sandboxbatches",
        "sandboxes/status",
        "sandboxbatches/status",
    ] {
        assert!(rules.contains(&format!("\"{resource}\"")), "{resource}");
    }
    assert!(
        !rules.contains("delete"),
        "the operator deletes nothing in Kubernetes"
    );
}

fn args(name: &str) -> Vec<String> {
    let (_, spec) = pod_specs().into_iter().find(|(n, _)| n == name).unwrap();
    let mut out = vec![name.to_owned()];
    out.extend(
        spec["containers"][0]["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().replace("$(POD_NAME)", "pod-0")),
    );
    out
}

#[test]
fn every_flag_the_operator_and_admin_manifests_pass_is_accepted() {
    let operator = crate::config::Flags::try_parse_from(args("agentrun-operator")).unwrap();
    assert!(operator.api_url.is_some() && operator.token_file.is_some());
    let admin = agentrun_cp_admin::config::Flags::try_parse_from(args("agentrun-admin")).unwrap();
    agentrun_cp_admin::config::Settings::from_flags(&admin).unwrap();
}

#[test]
fn the_control_plane_runs_its_replicas_with_disruption_budgets() {
    let docs = all();
    let replicas = |name: &str| {
        docs.iter()
            .find(|(_, d)| d["kind"] == "Deployment" && d["metadata"]["name"] == name)
            .map(|(_, d)| d["spec"]["replicas"].as_u64().unwrap())
            .unwrap()
    };
    assert_eq!(replicas("agentrun-store"), 2);
    assert_eq!(replicas("agentrun-api-server"), 2);
    assert_eq!(replicas("agentrun-admin"), 2);
    assert_eq!(replicas("agentrun-collector"), 2);
    assert_eq!(replicas("agentrun-ingress"), 2);
    let budgets: Vec<&str> = docs
        .iter()
        .filter(|(_, d)| d["kind"] == "PodDisruptionBudget")
        .map(|(_, d)| d["metadata"]["name"].as_str().unwrap())
        .collect();
    for name in ["agentrun-store", "agentrun-api-server", "agentrun-ingress"] {
        assert!(budgets.contains(&name), "{name}");
    }
    let collector = docs
        .iter()
        .find(|(_, d)| d["kind"] == "ConfigMap" && d["metadata"]["name"] == "agentrun-collector")
        .unwrap();
    assert!(
        collector.1["data"]["collector.toml"]
            .as_str()
            .unwrap()
            .contains("mode = \"dry_run\"")
    );
}
