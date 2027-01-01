use std::collections::HashMap;

use agentrun_sdk::data_plane::FileKind;
use agentrun_sdk::models::{
    self, DataPlane, OperationKind, OperationState, SandboxState, StartupCheckpoint, data_plane,
};

use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";

fn sandbox() -> Sandbox {
    Sandbox {
        sandbox_id: SANDBOX.to_string(),
        template: "t0a1b2c3/base@1".to_string(),
        state: SandboxState::Running,
        vcpus: 2,
        mem_mib: 1024,
        disk_mib: 4096,
        labels: HashMap::from([
            ("team".to_string(), "a".to_string()),
            ("app".to_string(), "x".to_string()),
        ]),
        served_from: Some(models::ServedFrom::Warm),
        data_plane: Some(DataPlane::new(
            data_plane::Mode::Redirect,
            "http://10.0.0.7:8443".to_string(),
            data_plane::Protocol::SandboxVsockHttpUpgradeV1,
        )),
        connect_ticket: Some("atk1.secret.ticket".to_string()),
        created_at_ms: 1_700_000_000_000,
        ..Sandbox::default()
    }
}

fn version() -> TemplateVersion {
    TemplateVersion {
        owner: "t0a1b2c3".to_string(),
        name: "base".to_string(),
        version: 3,
        manifest_digest: format!("sha256:{}", "a".repeat(64)),
        origin: "local".to_string(),
        startups: vec![StartupCheckpoint {
            artifact_id: "artifact-s".to_string(),
            vcpus: 2,
            mem_mib: 1024,
            built_at_ms: 5,
            ready: true,
            ..StartupCheckpoint::default()
        }],
        layers: vec![models::TemplateLayer {
            digest: format!("sha256:{}", "b".repeat(64)),
            size_bytes: 4096,
        }],
        ..TemplateVersion::default()
    }
}

fn operation() -> Operation {
    Operation {
        operation_id: "0190a5b2c3d47e8f9a0b1c2d3e4f5a6b".to_owned(),
        kind: OperationKind::TemplatePrepare,
        state: OperationState::Succeeded,
        revision: 4,
        result: Some(json!({"artifact_id": "artifact-s"})),
        ..Operation::default()
    }
}

#[test]
fn a_sandbox_prints_as_aligned_pairs() {
    let text = Output::Sandbox(Box::new(sandbox())).render(Format::Text);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], format!("sandbox_id     {SANDBOX}"));
    assert_eq!(lines[1], "state          running");
    assert!(text.contains("labels         app=x,team=a\n"), "{text}");
    assert!(text.contains("served_from    warm\n"), "{text}");
    assert!(
        text.contains("data_plane     http://10.0.0.7:8443\n"),
        "{text}"
    );
    assert!(text.contains("expires_at_ms  -\n"), "{text}");
    assert!(
        !text.contains("atk1"),
        "text output keeps the ticket out: {text}"
    );
    assert!(text.ends_with('\n'));
}

#[test]
fn an_archived_sandbox_says_so() {
    let archived = Sandbox {
        state: SandboxState::Paused,
        archived: true,
        pause_kind: Some(models::PauseKind::Memory),
        checkpoint_artifact_id: Some("artifact-p".to_string()),
        data_plane: None,
        ..sandbox()
    };
    let text = Output::Sandbox(Box::new(archived)).render(Format::Text);
    assert!(text.contains("paused (archived)"), "{text}");
    assert!(text.contains("pause_kind"), "{text}");
    assert!(text.contains("checkpoint"), "{text}");
    assert!(!text.contains("data_plane"), "{text}");
}

#[test]
fn json_is_the_api_s_own_model() {
    let text = Output::Sandbox(Box::new(sandbox())).render(Format::Json);
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value, serde_json::to_value(sandbox()).unwrap());
    let back: Sandbox = serde_json::from_value(value).unwrap();
    assert_eq!(back, sandbox());
    assert!(text.ends_with("}\n"));
}

#[test]
fn a_sandbox_list_is_a_table_with_its_partial_marks() {
    let output = Output::Sandboxes {
        sandboxes: vec![
            sandbox(),
            Sandbox {
                sandbox_id: "short".to_string(),
                state: SandboxState::Paused,
                archived: true,
                labels: HashMap::new(),
                ..sandbox()
            },
        ],
        next_cursor: Some("cursor-2".to_string()),
        unreached_nodes: 1,
        anchors_unread: true,
    };
    let text = output.render(Format::Text);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        format!(
            "SANDBOX_ID{}  STATE              TEMPLATE         VCPUS  MEM_MIB  LABELS",
            " ".repeat(SANDBOX.len() - "SANDBOX_ID".len())
        )
    );
    assert!(lines[1].starts_with(SANDBOX), "{text}");
    assert!(lines[2].starts_with("short "), "{text}");
    assert!(lines[2].contains("paused (archived)"), "{text}");
    assert!(lines[2].ends_with('-'), "{text}");
    assert_eq!(lines[3], "next cursor: cursor-2");
    assert_eq!(lines[4], "partial: nodes not reached: 1");
    assert_eq!(lines[5], "partial: archived sandboxes could not be read");
    let value = output.json();
    assert_eq!(value["next_cursor"], "cursor-2");
    assert_eq!(value["sandboxes"].as_array().unwrap().len(), 2);
    assert_eq!(value["unreached_nodes"], 1);
}

#[test]
fn an_empty_list_prints_its_header() {
    let text = Output::Snapshots {
        snapshots: vec![],
        next_cursor: None,
    }
    .render(Format::Text);
    assert_eq!(text, "ARTIFACT_ID  STATE  SANDBOX_ID  CREATED_AT_MS\n");
}

#[test]
fn table_aligns_every_column_but_the_last() {
    let text = table(
        &["A", "BB", "C"],
        &[
            vec!["xxx".to_string(), "y".to_string(), "z".to_string()],
            vec!["é".to_string(), "".to_string(), "".to_string()],
        ],
    );
    assert_eq!(text, "A    BB  C\nxxx  y   z\né\n");
}

#[test]
fn a_registration_says_whether_it_made_a_version() {
    let text = Output::TemplateVersion {
        version: Box::new(version()),
        created: Some(false),
    }
    .render(Format::Text);
    assert!(
        text.starts_with("template         t0a1b2c3/base@3\n"),
        "{text}"
    );
    assert!(
        text.contains("registered       content already held\n"),
        "{text}"
    );
    assert!(text.contains("artifact-s (2 vCPU, 1024 MiB)"), "{text}");
    assert!(text.contains("bb (4096 bytes)\n"), "{text}");
    let value = Output::TemplateVersion {
        version: Box::new(version()),
        created: Some(true),
    }
    .json();
    assert_eq!(value["created"], true);
    assert_eq!(value["version"], 3);
    let value = Output::TemplateVersion {
        version: Box::new(version()),
        created: None,
    }
    .json();
    assert!(value.get("created").is_none());
}

#[test]
fn a_build_prints_its_version_and_its_startup() {
    let output = Output::Build {
        version: Box::new(version()),
        created: true,
        startup: Some(Box::new(operation())),
    };
    let text = output.render(Format::Text);
    assert!(text.contains("registered       new version\n"), "{text}");
    assert!(
        text.ends_with("startup operation 0190a5b2c3d47e8f9a0b1c2d3e4f5a6b succeeded\n"),
        "{text}"
    );
    let value = output.json();
    assert_eq!(value["created"], true);
    assert_eq!(value["startup"]["state"], "succeeded");
    let value = Output::Build {
        version: Box::new(version()),
        created: false,
        startup: None,
    }
    .json();
    assert_eq!(value["startup"], Value::Null);
}

#[test]
fn template_lists() {
    let output = Output::Templates {
        templates: vec![Template::new(
            "t0a1b2c3".to_string(),
            "base".to_string(),
            version(),
        )],
        next_cursor: None,
    };
    assert_eq!(
        output.render(Format::Text),
        "TEMPLATE       LATEST  BACKEND      STARTUPS\nt0a1b2c3/base  3       firecracker  1\n"
    );
    let output = Output::TemplateVersions {
        versions: vec![version()],
        next_cursor: Some("n".to_string()),
    };
    let text = output.render(Format::Text);
    assert!(text.starts_with("VERSION"), "{text}");
    assert!(text.contains("t0a1b2c3/base@3"), "{text}");
    assert!(text.ends_with("next cursor: n\n"), "{text}");
}

#[test]
fn an_operation_prints_its_state_and_result() {
    let text = Output::Operation(Box::new(operation())).render(Format::Text);
    assert!(text.contains("kind           template_prepare\n"), "{text}");
    assert!(text.contains("state          succeeded\n"), "{text}");
    assert!(
        text.contains("result         {\"artifact_id\":\"artifact-s\"}\n"),
        "{text}"
    );
    let failed = Operation {
        state: OperationState::Failed,
        result: None,
        error: Some(models::ErrorBody {
            code: models::ErrorCode::ArtifactUnavailable,
            message: "origin down".to_string(),
            ..models::ErrorBody::default()
        }),
        ..operation()
    };
    let text = Output::Operation(Box::new(failed)).render(Format::Text);
    assert!(
        text.contains("error          artifact_unavailable: origin down\n"),
        "{text}"
    );
}

#[test]
fn toolkits_with_and_without_the_build_that_was_started() {
    let toolkit = Toolkit {
        toolkit_id: "ar1a-tools".to_string(),
        state: models::ToolkitState::Failed,
        error: Some("the source answered 404".to_string()),
        ..Toolkit::default()
    };
    let one = |operation| Output::Toolkit {
        toolkit: Box::new(toolkit.clone()),
        operation,
    };
    let text = one(None).render(Format::Text);
    assert!(text.contains("size_bytes     -\n"), "{text}");
    assert!(!text.contains("operation"), "{text}");
    assert!(text.contains("the source answered 404\n"), "{text}");
    assert_eq!(one(None).json()["toolkit_id"], "ar1a-tools");
    let build = Operation {
        state: OperationState::Failed,
        error: Some(models::ErrorBody {
            message: "the archive has no end".to_string(),
            ..models::ErrorBody::default()
        }),
        ..operation()
    };
    let started = one(Some(Box::new(build)));
    let text = started.render(Format::Text);
    assert!(text.contains("the archive has no end\n"), "{text}");
    assert_eq!(text.matches("error  ").count(), 1, "{text}");
    assert_eq!(started.json()["operation"]["state"], "failed");
    assert_eq!(started.json()["toolkit"]["state"], "failed");
    let list = Output::Toolkits {
        toolkits: vec![toolkit.clone()],
        next_cursor: Some("c2".to_string()),
    };
    let text = list.render(Format::Text);
    assert!(text.contains("ar1a-tools  failed  -"), "{text}");
    assert!(text.ends_with("next cursor: c2\n"), "{text}");
}

#[test]
fn snapshots_and_policies() {
    let snapshot = Snapshot {
        artifact_id: "artifact-1".to_string(),
        state: models::ArtifactState::Ready,
        sandbox_id: Some(SANDBOX.to_string()),
        vcpus: Some(2),
        ..Snapshot::default()
    };
    let text = Output::Snapshot(Box::new(snapshot.clone())).render(Format::Text);
    assert!(text.contains("state          ready\n"), "{text}");
    assert!(text.contains("mem_mib        -\n"), "{text}");
    let version = NetworkPolicyVersion {
        policy_id: "egress".to_string(),
        version: "v1".to_string(),
        state: models::NetworkPolicyVersionState::Revoked,
        digest: format!("sha256:{}", "b".repeat(64)),
        revoked_at_ms: Some(9),
        ..NetworkPolicyVersion::default()
    };
    let text = Output::PolicyVersion {
        version: Box::new(version.clone()),
        created: Some(true),
    }
    .render(Format::Text);
    assert!(
        text.starts_with("policy         egress@v1\npublished      new version\n"),
        "{text}"
    );
    assert!(text.contains("state          revoked\n"), "{text}");
    assert!(text.contains("revoked_at_ms  9\n"), "{text}");
    let text = Output::PolicyVersions {
        versions: vec![version],
        next_cursor: None,
    }
    .render(Format::Text);
    assert!(
        text.starts_with(
            "POLICY_ID  VERSION  STATE    DIGEST\negress     v1       revoked  sha256:"
        ),
        "{text}"
    );
}

#[test]
fn a_compiled_policy_prints_its_digest() {
    let output = Output::Compiled {
        digest: "sha256:00".to_string(),
        canonical_bytes: 31,
        document: json!({"allow": {"mode": "none"}}),
    };
    assert_eq!(
        output.render(Format::Text),
        "digest           sha256:00\ncanonical_bytes  31\n"
    );
    assert_eq!(output.json()["document"]["allow"]["mode"], "none");
}

#[test]
fn data_plane_results() {
    let ticket = ConnectTicket::new(SANDBOX.to_string(), "atk1.a.b".to_string(), 77);
    let text = Output::Ticket(ticket).render(Format::Text);
    assert!(text.contains("ticket         atk1.a.b\n"), "{text}");
    let stat = FileStat {
        path: "/etc/hosts".to_string(),
        kind: FileKind::Regular,
        size: 12,
        mode: Some(0o644),
        modified_unix_nanos: 1,
        windows_attributes: None,
    };
    let text = Output::Stat(stat).render(Format::Text);
    assert!(text.contains("mode                 0644\n"), "{text}");
    assert!(text.contains("kind                 regular\n"), "{text}");
    let output = Output::Transfer {
        path: "/tmp/x".to_string(),
        result: TransferResult {
            bytes: 5,
            sha256: Some("c".repeat(64)),
        },
    };
    assert!(output.render(Format::Text).contains("sha256  "));
    assert_eq!(output.json()["bytes"], 5);
    let output = Output::Exec(ExecOutput {
        execution_id: 1,
        exit_code: 3,
        setup_error: None,
        oom_killed: false,
        cpu_time: Some(std::time::Duration::from_micros(1250)),
        stdout: b"out\n".to_vec(),
        stderr: b"err\n".to_vec(),
        ..ExecOutput::default()
    });
    assert_eq!(output.json()["stdout"], "out\n");
    assert_eq!(output.json()["exit_code"], 3);
    assert_eq!(output.json()["cpu_time_us"], 1250);
    assert_eq!(output.render(Format::Text), "out\nerr\n");
    let binding = NetworkBindingStatus {
        phase: models::NetworkBindingPhase::Applied,
        desired_revision: 2,
        ..NetworkBindingStatus::default()
    };
    let text = Output::Binding(Box::new(binding)).render(Format::Text);
    assert!(text.contains("phase                  applied\n"), "{text}");
}

#[test]
fn a_desktop_shows_its_certificate_and_where_its_login_is() {
    let descriptor = CertificateDescriptor {
        grant_id: "0".repeat(32).parse().unwrap(),
        username: "agentrun-d1".to_string(),
        state: agentrun_sdk::DesktopState::Ready,
        port: std::num::NonZeroU16::new(3389).unwrap(),
        certificate_sha256: Some([0xab; 32].into()),
    };
    let output = Output::Desktop {
        descriptor: Box::new(descriptor),
        grant_file: "desk.json".to_string(),
    };
    let pin = "ab".repeat(32);
    let text = output.render(Format::Text);
    for part in ["ready", "agentrun-d1", "3389", &pin, "desk.json"] {
        assert!(text.contains(part), "{text}");
    }
    let json: Value = serde_json::from_str(&output.render(Format::Json)).unwrap();
    assert_eq!(json["certificate_sha256"], pin);
    assert_eq!(json["grant_file"], "desk.json");

    let link = Output::DesktopLink {
        link_file: "link".to_string(),
        expires_at: 1_800_028_800,
    };
    let text = link.render(Format::Text);
    assert!(
        text.contains("link") && text.contains("1800028800"),
        "{text}"
    );
    let json: Value = serde_json::from_str(&link.render(Format::Json)).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"link_file": "link", "expires_at": 1_800_028_800})
    );
}

#[test]
fn a_finished_build_prints_the_version_it_made() {
    let made = serde_json::json!({
        "template": {"owner": "acme", "name": "python", "version": 4, "artifact_id": "art1-x"}
    });
    let build = Operation {
        result: Some(made),
        ..operation()
    };
    let text = Output::Operation(Box::new(build)).render(Format::Text);
    let named = text.lines().find(|line| line.starts_with("template"));
    assert!(
        named.is_some_and(|line| line.ends_with("acme/python@4")),
        "{text}"
    );
}

#[test]
fn a_page_of_disk_versions_shows_the_rules_and_what_they_hold() {
    let version: DiskVersion = serde_json::from_value(serde_json::json!({
        "id": "dv1-a", "sequence": 4, "taken_at_ms": 7, "data_disk_bytes": 1_073_741_824u64,
        "labels": {"b": "2", "a": "1"}, "keep": true, "durability": "local",
    }))
    .unwrap();
    let one = Output::DiskVersion(Box::new(version.clone()));
    let text = one.render(Format::Text);
    assert!(text.contains("durability       local\n"), "{text}");
    assert!(text.contains("labels           a=1,b=2\n"), "{text}");
    assert!(text.contains("root_disk_bytes  -\n"), "{text}");
    assert_eq!(one.json()["sequence"], 4);

    let page: DiskVersionPage = serde_json::from_value(serde_json::json!({
        "versions": [version], "next_cursor": "4", "rules": {"keep_last_count": 3},
        "versions_bytes": 4096, "layers": 2,
    }))
    .unwrap();
    let listed = Output::DiskVersions {
        next_cursor: page.next_cursor.clone(),
        page: Box::new(page),
    };
    let text = listed.render(Format::Text);
    assert!(text.contains("dv1-a"), "{text}");
    assert!(
        text.contains("rules: keep_last_count 3, keep_last_secs -, max_bytes -\n"),
        "{text}"
    );
    assert!(text.contains("versions_bytes: 4096, layers: 2\n"), "{text}");
    assert!(text.contains("next cursor: 4\n"), "{text}");
    assert_eq!(listed.json()["rules"]["keep_last_count"], 3);
    assert_eq!(listed.json()["next_cursor"], "4");
}

#[test]
fn the_disk_versions_of_a_tenant_show_their_state_and_the_usage_its_bounds() {
    let version = serde_json::json!({
        "id": "dv1-a", "sequence": 4, "taken_at_ms": 7, "labels": {"b": "2"}, "keep": false,
        "durability": "local",
    });
    let found = serde_json::json!({
        "version": version, "sandbox_id": "ar1-x", "state": "ended", "ended_at_ms": 9,
    });
    let one = Output::TenantDiskVersion(Box::new(serde_json::from_value(found.clone()).unwrap()));
    let text = one.render(Format::Text);
    assert!(text.contains("state            ended\n"), "{text}");
    assert!(text.contains("sandbox_id       ar1-x\n"), "{text}");
    assert_eq!(one.json(), found);

    let list = serde_json::json!({"versions": [found], "next_cursor": "7.dv1-a"});
    let list = Output::TenantDiskVersions(serde_json::from_value(list).unwrap());
    let text = list.render(Format::Text);
    let row: Vec<&str> = text.lines().nth(1).unwrap().split_whitespace().collect();
    assert_eq!(row, ["dv1-a", "7", "ended", "9", "b=2"]);
    assert!(text.contains("next cursor: 7.dv1-a\n"), "{text}");

    let usage = serde_json::json!({
        "disks": [{"sandbox_id": "ar1-x", "size_bytes": 10, "held_bytes": 3,
                   "held_mib_seconds": 60, "dropped_versions": 2}],
        "durable": {"versions": 1, "stored_bytes": 5, "versions_max": 100, "bytes_max": 1000},
        "next_cursor": null,
    });
    let usage = Output::DiskVersionUsage(serde_json::from_value(usage).unwrap());
    let text = usage.render(Format::Text);
    let row: Vec<&str> = text.lines().nth(1).unwrap().split_whitespace().collect();
    assert_eq!(row, ["ar1-x", "10", "3", "60", "2", "-"]);
    assert!(
        text.contains("durable: 1 of 100 versions, 5 of 1000 bytes\n"),
        "{text}"
    );
    assert_eq!(usage.json()["next_cursor"], serde_json::Value::Null);
}

#[test]
fn an_accessibility_tree_is_a_line_for_each_element_and_obeys_no_guest() {
    let element = |indexes: Vec<u32>, title: &str| agentrun_sdk::Element {
        path: agentrun_sdk::ElementPath {
            application: 412,
            indexes,
            role: "AXButton".to_string(),
        },
        identifier: (title == "Top").then(|| "main\u{1b}[1m".to_string()),
        subrole: None,
        title: Some(title.to_string()),
        description: None,
        value: Some(String::new()),
        frame: Some(agentrun_sdk::Frame {
            x: 10.0,
            y: 20.5,
            width: 100.0,
            height: 30.0,
        }),
        enabled: true,
        focused: false,
        actions: vec!["AXPress".to_string()],
        children: 0,
    };
    let tree = Output::Accessibility(Box::new(AccessibilityAnswer::Tree {
        application: agentrun_sdk::Application {
            pid: 412,
            name: Some("Finder".to_string()),
        },
        elements: vec![element(vec![], "Top"), element(vec![0, 3], "a\u{1b}[2J")],
        truncated: true,
    }));
    assert_eq!(
        tree.render(Format::Text),
        "process 412 Finder\n\
         / AXButton id=\"main [1m\" title=\"Top\" at 10,20.5 100x30\n    \
         /0/3 AXButton title=\"a [2J\" at 10,20.5 100x30\n\
         (there is more)"
    );
    let json: Value = serde_json::from_str(&tree.render(Format::Json)).unwrap();
    assert_eq!(json["answer"], "tree");
    let done = Output::Accessibility(Box::new(AccessibilityAnswer::Done {}));
    assert_eq!(done.render(Format::Text), "done");
}
