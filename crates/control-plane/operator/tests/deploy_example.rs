//! The manifest an operator starts `agentrun-operator` from: its pod's first container copies the
//! Secret, and the binary reads every file that the second one names.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};

use agentrun_secret_file::test_support::refuses_each_spoiled_secret;
use serde_json::Value;

const MANIFEST: &str = include_str!("../../../../deploy/kubernetes/operator/deployment.yaml");
const POD_SECRETS: &str = "/run/agentrun-operator/secrets";
const TOKEN: &str = "tenant-token-0123456789";

fn operator(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_agentrun-operator"))
        .args(args)
        .output()
        .unwrap()
}

fn args(container: &Value) -> Vec<String> {
    let args = container["args"].as_array().unwrap();
    args.iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_pod_of_the_manifest_starts_with_the_secret_that_it_asks_for() {
    let objects = serde_saphyr::from_multiple::<Value>(MANIFEST).unwrap();
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    let pod = &deployment["spec"]["template"]["spec"];
    let dir = tempfile::tempdir().unwrap();
    let (mounted, copied) = (dir.path().join("mounted"), dir.path().join("copied"));
    std::fs::create_dir(&mounted).unwrap();
    std::fs::create_dir(&copied).unwrap();
    let key = rcgen::KeyPair::generate().unwrap();
    let authority = rcgen::CertificateParams::new(Vec::new())
        .unwrap()
        .self_signed(&key)
        .unwrap()
        .pem();
    for (name, text) in [
        ("tenant.token", TOKEN),
        ("metrics-scraper.token", "scraper-token-0123456789"),
        ("ca.crt", &authority),
    ] {
        let path = mounted.join(name);
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o440)).unwrap();
    }
    let copy: Vec<String> = args(&pod["initContainers"][0])
        .into_iter()
        .map(|a| a.replace("/run/secrets-in", &mounted.display().to_string()))
        .map(|a| a.replace(POD_SECRETS, &copied.display().to_string()))
        .collect();
    let output = operator(&copy);
    assert!(output.status.success(), "{output:?}");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("0123456789"));

    let check = |secrets: &std::path::Path| {
        let args = args(&pod["containers"][0]).into_iter();
        let args = args.map(|a| a.replace(POD_SECRETS, &secrets.display().to_string()));
        operator(&args.chain(["--check=full".to_owned()]).collect::<Vec<_>>())
    };
    let output = check(&copied);
    assert!(output.status.success(), "{output:?}");
    let start = || check(&copied);
    assert_eq!(refuses_each_spoiled_secret(&copied, &["ca.crt"], start), 2);
    // The mounted Secret itself is no secret file, and one that is missing is named.
    assert!(!check(&mounted).status.success());
    for name in ["ca.crt", "tenant.token"] {
        std::fs::remove_file(copied.join(name)).unwrap();
        let output = check(&copied);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains(name));
    }
}
