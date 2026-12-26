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
    // Never a second one: the first ends before the next starts, and has the time to.
    let pod = &deployment.1["spec"]["template"]["spec"];
    assert_eq!(pod["terminationGracePeriodSeconds"], 30);
    assert_eq!(probe(pod, "readinessProbe", "/readyz"), [2, 1, 2]);
    assert_eq!(probe(pod, "livenessProbe", "/livez"), [10, 5, 6]);
    let role = docs.iter().find(|(_, d)| d["kind"] == "Role").unwrap();
    let rules = role.1["rules"].to_string();
    for resource in [
        "sandboxes",
        "sandboxbatches",
        "sandboxes/status",
        "sandboxbatches/status",
        "events",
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
    crate::config::Settings::of(&operator).unwrap();
    assert!(operator.api_url.is_some() && operator.token_file.is_some());
    let admin = agentrun_cp_admin::config::Flags::try_parse_from(args("agentrun-admin")).unwrap();
    agentrun_cp_admin::config::Settings::from_flags(&admin).unwrap();
}

/// The deployments that a rollout replaces one pod at a time, each once it is ready.
const ROLLED: [&str; 5] = [
    "agentrun-ingress",
    "agentrun-api-server",
    "agentrun-store",
    "agentrun-admin",
    "agentrun-collector",
];

/// A probe of a pod's process: its period, its timeout and the failures it takes.
fn probe(pod: &Value, kind: &str, path: &str) -> [u64; 3] {
    let main = &pod["containers"][0];
    let probe = &main[kind];
    // What a probe leaves out is its own process's test to check.
    let asked = probe["httpGet"]["path"].as_str().unwrap();
    assert_eq!(asked.split('?').next(), Some(path));
    let port = probe["httpGet"]["port"].as_str().unwrap();
    assert!(named(&main["ports"], port).is_some(), "no port {port}");
    ["periodSeconds", "timeoutSeconds", "failureThreshold"]
        .map(|field| probe[field].as_u64().unwrap())
}

fn named<'a>(list: &'a Value, name: &str) -> Option<&'a Value> {
    list.as_array()?.iter().find(|item| item["name"] == name)
}

/// What is wrong with how a deployment holds its secrets.
fn secret_problems(name: &str, pod: &Value) -> Vec<String> {
    let mut bad = Vec::new();
    let mut check = |ok: bool, what: &str| {
        if !ok {
            bad.push(format!("{name}: {what}"));
        }
    };
    let (copy, main) = (&pod["initContainers"][0], &pod["containers"][0]);
    let into = format!("/run/{name}/secrets");
    check(copy["image"] == main["image"], "another image copies");
    check(
        copy["args"]
            == serde_json::json!([
                "--install-secrets=/run/secrets-in",
                format!("--into={into}")
            ]),
        "the copy's arguments",
    );
    let mounts = |container: &Value, volume: &str, at: &str, is_read_only: bool| {
        named(&container["volumeMounts"], volume).is_some_and(|mount| {
            mount["mountPath"] == at && (mount["readOnly"] == true) == is_read_only
        })
    };
    check(
        mounts(copy, "secrets-in", "/run/secrets-in", true),
        "the copy's source",
    );
    check(mounts(copy, "secrets", &into, false), "the copy's target");
    check(
        mounts(main, "secrets", &into, true),
        "the process's secrets",
    );
    check(
        named(&main["volumeMounts"], "secrets-in").is_none(),
        "the process mounts the Secret itself",
    );
    let volume = |name: &str| named(&pod["volumes"], name).unwrap_or(&Value::Null);
    let secret = &volume("secrets-in")["secret"];
    check(secret["secretName"] == name, "the Secret's name");
    // `0440` is octal to Kubernetes, and four hundred and forty to this parser.
    check(
        secret["defaultMode"].as_f64() == Some(440.0),
        "the Secret's mode",
    );
    check(
        pod["securityContext"]["fsGroup"] == 65532,
        "the pod's group",
    );
    let memory = &volume("secrets")["emptyDir"];
    check(
        memory["medium"] == "Memory" && memory["sizeLimit"] == "8Mi",
        "the copy is not in memory",
    );
    let sees_the_environment = main["env"].as_array().is_some_and(|env| {
        env.iter()
            .any(|v| v["valueFrom"]["secretKeyRef"].is_object())
    });
    check(
        main["envFrom"].is_null() && !sees_the_environment,
        "a secret in the environment",
    );
    bad
}

#[test]
fn a_secret_reaches_a_process_only_as_a_file_of_its_own_in_memory() {
    let pods = pod_specs();
    for name in ROLLED.into_iter().chain(["agentrun-operator"]) {
        let (_, pod) = pods.iter().find(|(n, _)| n == name).unwrap();
        assert_eq!(secret_problems(name, pod), Vec::<String>::new());

        // The check sees each way back to the old form.
        type Break = fn(&mut Value);
        let breaks: [Break; 5] = [
            |pod| pod["volumes"][0] = serde_json::json!({"name": "other"}),
            |pod| pod["securityContext"]["fsGroup"] = Value::Null,
            |pod| pod["initContainers"][0]["image"] = "busybox".into(),
            |pod| pod["containers"][0]["envFrom"] = serde_json::json!([{"secretRef": {}}]),
            |pod| {
                let copied = pod["initContainers"][0]["volumeMounts"].clone();
                pod["containers"][0]["volumeMounts"] = copied;
            },
        ];
        for (at, planted) in breaks.iter().enumerate() {
            let mut pod = pod.clone();
            // The volumes of a configuration come first: the Secret's stands at the front here.
            pod["volumes"]
                .as_array_mut()
                .unwrap()
                .sort_by_key(|v| v["name"] != "secrets-in");
            planted(&mut pod);
            assert!(!secret_problems(name, &pod).is_empty(), "{name}: {at}");
        }
    }
}

#[test]
fn a_rollout_waits_for_each_new_pod_and_loses_none() {
    let docs = all();
    let of = |kind: &str, name: &str| {
        docs.iter()
            .map(|(_, d)| d)
            .find(|d| d["kind"] == kind && d["metadata"]["name"] == name)
    };
    for name in ROLLED {
        let spec = &of("Deployment", name).unwrap()["spec"];
        assert_eq!(
            spec["strategy"]["rollingUpdate"]["maxUnavailable"], 0,
            "{name}"
        );
        assert_eq!(spec["strategy"]["rollingUpdate"]["maxSurge"], 1, "{name}");
        assert_eq!(
            of("PodDisruptionBudget", name).unwrap()["spec"]["minAvailable"],
            1
        );

        let pod = &spec["template"]["spec"];
        let main = &pod["containers"][0];
        assert_eq!(probe(pod, "readinessProbe", "/readyz"), [2, 1, 2], "{name}");
        let alive = match name {
            "agentrun-api-server" | "agentrun-store" => "/healthz",
            _ => "/livez",
        };
        assert_eq!(probe(pod, "livenessProbe", alive), [10, 5, 6], "{name}");
        // The longest stop of each is written beside it.
        let grace = pod["terminationGracePeriodSeconds"].as_u64().unwrap();
        assert!((30..=90).contains(&grace), "{name}");
        assert!(pod["topologySpreadConstraints"][0].is_object(), "{name}");
        // The metrics have no authentication.
        if named(&main["ports"], "metrics").is_none() {
            continue;
        }
        let policy = of("NetworkPolicy", name).unwrap()["spec"]["ingress"].clone();
        let to_metrics = policy
            .as_array()
            .unwrap()
            .iter()
            .filter(|rule| rule["ports"][0]["port"] == "metrics");
        for rule in to_metrics {
            let from = &rule["from"][0]["namespaceSelector"]["matchLabels"];
            assert_eq!(from["kubernetes.io/metadata.name"], "monitoring", "{name}");
        }
    }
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
    for name in [
        "agentrun-store",
        "agentrun-api-server",
        "agentrun-admin",
        "agentrun-collector",
        "agentrun-ingress",
    ] {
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

/// The containers of every pod that a manifest describes, a scheduled one's too, with its file.
fn containers() -> Vec<(PathBuf, Value)> {
    let mut out = Vec::new();
    for (path, doc) in all() {
        let pod = match doc["kind"].as_str() {
            Some("Deployment") => &doc["spec"]["template"]["spec"],
            Some("CronJob") => &doc["spec"]["jobTemplate"]["spec"]["template"]["spec"],
            _ => continue,
        };
        for list in ["initContainers", "containers"] {
            let list = pod[list].as_array().into_iter().flatten();
            out.extend(list.map(|c| (path.clone(), c.clone())));
        }
    }
    out
}

/// A pod that starts again tomorrow runs the build that its neighbour runs, and somebody can say
/// later which one that was.
#[test]
fn every_image_is_named_by_the_digest_its_kustomization_gives() {
    let containers = containers();
    assert!(containers.len() >= 14, "{}", containers.len());
    let mut used = std::collections::BTreeSet::new();
    for (path, container) in &containers {
        let image = container["image"].as_str().unwrap();
        let shown = path.display();
        assert!(
            !image.contains([':', '@']),
            "{shown}: {image} names a build"
        );
        let beside = path.with_file_name("kustomization.yaml");
        let kustomization = documents(&beside).remove(0);
        let pinned = named(&kustomization["images"], image);
        let pinned = pinned.unwrap_or_else(|| panic!("{} pins no {image}", beside.display()));
        assert!(pinned["newTag"].is_null(), "{image}");
        let digest = pinned["digest"].as_str().unwrap();
        let hex = digest.strip_prefix("sha256:").unwrap();
        let is_hex = hex.bytes().all(|b| b.is_ascii_hexdigit());
        assert!(hex.len() == 64 && is_hex, "{image}: {digest}");
        used.insert((beside, image.to_owned()));
    }
    // And none is pinned that no pod runs.
    let kustomizations = all()
        .into_iter()
        .filter(|(_, d)| d["kind"] == "Kustomization");
    for (path, doc) in kustomizations {
        for image in doc["images"].as_array().into_iter().flatten() {
            let name = image["name"].as_str().unwrap().to_owned();
            assert!(used.contains(&(path.clone(), name.clone())), "{name}");
        }
    }
}

/// Each image is a stage of the container file, with nothing in it but static binaries.
#[test]
fn the_container_file_builds_every_image_of_the_manifests() {
    let text = std::fs::read_to_string(deploy().join("container/Containerfile")).unwrap();
    let mut stages: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    let mut stage = "";
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        if let Some(from) = line.strip_prefix("FROM ") {
            let (base, name) = from.split_once(" AS ").unwrap();
            assert!(["scratch", "process"].contains(&base), "{from}");
            assert_eq!(base == "scratch", name == "process", "{from}");
            stage = name;
        }
        stages.entry(stage).or_default().push(line);
    }
    let process = stages.remove("process").unwrap();
    assert!(process.contains(&"USER 65532:65532"), "{process:?}");
    let ours = |image: &str| Some(image.strip_prefix("agentrun/")?.to_owned());
    for (path, container) in containers() {
        let Some(name) = ours(container["image"].as_str().unwrap()) else {
            continue;
        };
        let stage = &stages[&*name];
        let copied = stage.iter().filter_map(|l| l.strip_prefix("COPY "));
        let copied: Vec<&str> = copied.flat_map(|l| l.split(' ')).collect();
        let entry = format!("ENTRYPOINT [\"{name}\"]");
        assert!(
            copied.contains(&&*name) && stage.contains(&&*entry),
            "{name}"
        );
        // A container that runs another binary than the image's first.
        for command in container["command"].as_array().into_iter().flatten() {
            let command = command.as_str().unwrap();
            assert!(copied.contains(&command), "{}: {command}", path.display());
        }
        assert_eq!(container["securityContext"]["readOnlyRootFilesystem"], true);
    }
}

/// Whoever is not named is kept out: of the namespace by one policy, and of a Service by its own.
#[test]
fn every_service_has_a_policy_that_says_who_calls_it() {
    let docs: Vec<Value> = all().into_iter().map(|(_, d)| d).collect();
    let policies = |docs: &[Value]| -> Vec<Value> {
        let policies = docs.iter().filter(|d| d["kind"] == "NetworkPolicy");
        policies.map(|d| d["spec"].clone()).collect()
    };
    let policies = policies(&docs);
    assert!(policies.iter().all(|p| p["policyTypes"][0] == "Ingress"));
    let closes_all = |p: &&Value| {
        p["podSelector"].as_object().is_some_and(|s| s.is_empty()) && p["ingress"].is_null()
    };
    assert_eq!(policies.iter().filter(closes_all).count(), 1);
    let mut services = 0;
    for service in docs.iter().filter(|d| d["kind"] == "Service") {
        services += 1;
        let (name, selector) = (&service["metadata"]["name"], &service["spec"]["selector"]);
        let of_it = |p: &&Value| p["podSelector"]["matchLabels"] == *selector;
        let policy = policies.iter().find(of_it);
        let policy = policy.unwrap_or_else(|| panic!("{name} has no policy"));
        for port in service["spec"]["ports"].as_array().unwrap() {
            let mut rules = policy["ingress"].as_array().unwrap().iter();
            let mut admits = |target: &Value| {
                rules.any(|r| {
                    let mut ports = r["ports"].as_array().unwrap().iter();
                    ports.any(|p| p["port"] == *target)
                })
            };
            let target = &port["targetPort"];
            assert!(admits(target), "{name}: nobody may reach {target}");
        }
    }
    assert!(services >= 4, "{services}");
}
