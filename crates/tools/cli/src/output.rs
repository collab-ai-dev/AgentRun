//! What a command prints: text for a person, or JSON for a program.

use std::fmt::Write as _;

use agentrun_sdk::data_plane::{ExecOutput, FileStat, TransferResult, WorkspaceCommit};
use agentrun_sdk::models::{
    ConnectTicket, DiskVersion, DiskVersionList, DiskVersionPage, DiskVersionUsage,
    DiskVersionUsageList, NetworkBindingStatus, NetworkPolicyVersion, Operation, Sandbox, Snapshot,
    Template, TemplateVersion, TenantDiskVersion, Toolkit,
};
use agentrun_sdk::{AccessibilityAnswer, CertificateDescriptor};
use clap::ValueEnum;
use serde::Serialize;
use serde_json::{Value, json};

/// How results are printed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// Aligned text.
    Text,
    /// Pretty JSON: the API's own models.
    Json,
}

/// One command's result.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Sandbox(Box<Sandbox>),
    Sandboxes {
        sandboxes: Vec<Sandbox>,
        next_cursor: Option<String>,
        unreached_nodes: u32,
        anchors_unread: bool,
    },
    TemplateVersion {
        version: Box<TemplateVersion>,
        /// For a registration: whether it made a new version.
        created: Option<bool>,
    },
    /// A registration and the startup it asked for.
    Build {
        version: Box<TemplateVersion>,
        created: bool,
        startup: Option<Box<Operation>>,
    },
    Templates {
        templates: Vec<Template>,
        next_cursor: Option<String>,
    },
    TemplateVersions {
        versions: Vec<TemplateVersion>,
        next_cursor: Option<String>,
    },
    Operation(Box<Operation>),
    Snapshot(Box<Snapshot>),
    Snapshots {
        snapshots: Vec<Snapshot>,
        next_cursor: Option<String>,
    },
    /// A toolkit, with the operation that builds it where this command started one.
    Toolkit {
        toolkit: Box<Toolkit>,
        operation: Option<Box<Operation>>,
    },
    Toolkits {
        toolkits: Vec<Toolkit>,
        next_cursor: Option<String>,
    },
    DiskVersion(Box<DiskVersion>),
    /// A page of a sandbox's disk versions, with the rules in force and what they hold.
    DiskVersions {
        page: Box<DiskVersionPage>,
        next_cursor: Option<String>,
    },
    TenantDiskVersion(Box<TenantDiskVersion>),
    TenantDiskVersions(DiskVersionList),
    DiskVersionUsage(DiskVersionUsageList),
    PolicyVersion {
        version: Box<NetworkPolicyVersion>,
        created: Option<bool>,
    },
    PolicyVersions {
        versions: Vec<NetworkPolicyVersion>,
        next_cursor: Option<String>,
    },
    /// An offline compilation: the digest, the size of the canonical bytes, the normalized
    /// document.
    Compiled {
        digest: String,
        canonical_bytes: usize,
        document: Value,
    },
    Binding(Box<NetworkBindingStatus>),
    Ticket(ConnectTicket),
    Stat(FileStat),
    Transfer {
        path: String,
        result: TransferResult,
    },
    /// The ID of a workspace that was made.
    Workspace(String),
    WorkspaceCommit(WorkspaceCommit),
    WorkspaceDeleted {
        workspace: String,
        /// Whether there was one.
        deleted: bool,
    },
    /// A desktop, and the file that holds its login.
    Desktop {
        descriptor: Box<CertificateDescriptor>,
        grant_file: String,
    },
    /// The file that holds a browser's link to a desktop, and the link's end in Unix seconds.
    DesktopLink {
        link_file: String,
        expires_at: i64,
    },
    /// A command's whole output (JSON); text streams it as it runs instead.
    Exec(ExecOutput),
    /// A process's metrics, as it served them.
    Metrics(String),
    /// What a macOS desktop answered to an accessibility request.
    Accessibility(Box<AccessibilityAnswer>),
    /// A file that a command wrote.
    File {
        file: String,
        bytes: usize,
    },
}

/// A tree with a line for each element, indented by its depth, that begins with the path a request
/// names it by.
fn accessibility_text(answer: &AccessibilityAnswer) -> String {
    let (application, elements, truncated) = match answer {
        AccessibilityAnswer::Done {} => return "done".to_string(),
        AccessibilityAnswer::Element { element } => (None, std::slice::from_ref(element), false),
        AccessibilityAnswer::Tree {
            application,
            elements,
            truncated,
        } => (Some(application), elements.as_slice(), *truncated),
    };
    let mut lines = Vec::new();
    if let Some(application) = application {
        let name = application.name.as_deref().unwrap_or("-");
        lines.push(format!("process {} {}", application.pid, one_line(name)));
    }
    for element in elements {
        let path: Vec<String> = element.path.indexes.iter().map(u32::to_string).collect();
        let mut line = format!(
            "{}/{} {}",
            "  ".repeat(path.len()),
            path.join("/"),
            one_line(&element.path.role)
        );
        for (name, text) in [
            ("id", &element.identifier),
            ("title", &element.title),
            ("description", &element.description),
            ("value", &element.value),
        ] {
            if let Some(text) = text.as_deref().filter(|text| !text.is_empty()) {
                let _ = write!(line, " {name}={:?}", one_line(text));
            }
        }
        if let Some(frame) = &element.frame {
            let _ = write!(
                line,
                " at {},{} {}x{}",
                frame.x, frame.y, frame.width, frame.height
            );
        }
        lines.push(line);
    }
    if truncated {
        lines.push("(there is more)".to_string());
    }
    lines.join("\n")
}

/// A guest's words without what a terminal would obey.
fn one_line(text: &str) -> String {
    text.replace(char::is_control, " ")
}

/// A model's wire text: an enum's value, a scalar, or compact JSON.
fn wire<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        Ok(Value::Null) => "-".to_string(),
        Ok(other) => other.to_string(),
        Err(_) => "?".to_string(),
    }
}

fn disk_version(version: &DiskVersion) -> Vec<(&'static str, String)> {
    vec![
        ("id", version.id.clone()),
        ("sequence", version.sequence.to_string()),
        ("taken_at_ms", version.taken_at_ms.to_string()),
        ("data_disk_bytes", or_dash(version.data_disk_bytes)),
        ("root_disk_bytes", or_dash(version.root_disk_bytes)),
        ("keep", version.keep.to_string()),
        ("durability", wire(&version.durability)),
        ("expires_at_ms", or_dash(version.expires_at_ms)),
        ("labels", label_text(&version.labels)),
    ]
}

fn or_dash<T: ToString>(value: Option<T>) -> String {
    value.map_or_else(|| "-".to_string(), |value| value.to_string())
}

/// Key and value lines, the keys aligned.
fn pairs(rows: &[(&str, String)]) -> String {
    let width = rows.iter().map(|(key, _)| key.len()).max().unwrap_or(0);
    let mut out = String::new();
    for (key, value) in rows {
        let _ = writeln!(out, "{key:<width$}  {value}");
    }
    out
}

/// A table: a header row and rows, each column as wide as its widest cell.
pub fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = header.iter().map(|cell| cell.len()).collect();
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            if let Some(width) = widths.get_mut(index) {
                *width = (*width).max(cell.chars().count());
            }
        }
    }
    let mut out = String::new();
    let mut line = |cells: Vec<&str>| {
        let mut text = String::new();
        for (index, cell) in cells.iter().enumerate() {
            if index + 1 == cells.len() {
                text.push_str(cell);
            } else {
                let pad = widths[index].saturating_sub(cell.chars().count());
                text.push_str(cell);
                text.push_str(&" ".repeat(pad + 2));
            }
        }
        out.push_str(text.trim_end());
        out.push('\n');
    };
    line(header.to_vec());
    for row in rows {
        line(row.iter().map(String::as_str).collect());
    }
    out
}

fn labels(sandbox: &Sandbox) -> String {
    label_text(&sandbox.labels)
}

fn label_text(labels: &std::collections::HashMap<String, String>) -> String {
    let mut labels: Vec<_> = labels
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    labels.sort();
    if labels.is_empty() {
        "-".to_string()
    } else {
        labels.join(",")
    }
}

fn sandbox_text(sandbox: &Sandbox) -> String {
    let mut state = wire(&sandbox.state);
    if sandbox.archived {
        state.push_str(" (archived)");
    }
    let mut rows = vec![
        ("sandbox_id", sandbox.sandbox_id.clone()),
        ("state", state),
        ("template", sandbox.template.clone()),
        ("backend", wire(&sandbox.backend)),
        ("vcpus", sandbox.vcpus.to_string()),
        ("mem_mib", sandbox.mem_mib.to_string()),
        ("disk_mib", sandbox.disk_mib.to_string()),
        ("class", wire(&sandbox.class)),
        ("labels", labels(sandbox)),
    ];
    if let Some(served) = &sandbox.served_from {
        rows.push(("served_from", wire(served)));
    }
    if let Some(kind) = &sandbox.pause_kind {
        rows.push(("pause_kind", wire(kind)));
    }
    if let Some(checkpoint) = &sandbox.checkpoint_artifact_id {
        rows.push(("checkpoint", checkpoint.clone()));
    }
    if let Some(data_plane) = &sandbox.data_plane {
        rows.push(("data_plane", data_plane.endpoint.clone()));
    }
    if let Some(expires) = sandbox.ticket_expires_at {
        rows.push(("ticket_expires_at_ms", expires.to_string()));
    }
    rows.push(("created_at_ms", sandbox.created_at_ms.to_string()));
    rows.push(("expires_at_ms", or_dash(sandbox.expires_at_ms)));
    pairs(&rows)
}

fn next(out: &mut String, next_cursor: &Option<String>) {
    if let Some(cursor) = next_cursor {
        let _ = writeln!(out, "next cursor: {cursor}");
    }
}

fn version_name(version: &TemplateVersion) -> String {
    format!("{}/{}@{}", version.owner, version.name, version.version)
}

impl Output {
    /// The result as `format` prints it, ending with a newline.
    pub fn render(&self, format: Format) -> String {
        match format {
            Format::Json => {
                let mut text =
                    serde_json::to_string_pretty(&self.json()).unwrap_or_else(|_| "null".into());
                text.push('\n');
                text
            }
            Format::Text => self.text(),
        }
    }

    /// The result as JSON: the API's models, a list as its page.
    pub fn json(&self) -> Value {
        match self {
            Output::Sandbox(sandbox) => value(sandbox.as_ref()),
            Output::Sandboxes {
                sandboxes,
                next_cursor,
                unreached_nodes,
                anchors_unread,
            } => json!({
                "sandboxes": sandboxes,
                "next_cursor": next_cursor,
                "unreached_nodes": unreached_nodes,
                "anchors_unread": anchors_unread,
            }),
            Output::TemplateVersion { version, created } => {
                let mut value = value(version.as_ref());
                if let (Some(created), Value::Object(map)) = (created, &mut value) {
                    map.insert("created".to_string(), Value::Bool(*created));
                }
                value
            }
            Output::Build {
                version,
                created,
                startup,
            } => {
                let mut value = value(version.as_ref());
                if let Value::Object(map) = &mut value {
                    map.insert("created".to_string(), Value::Bool(*created));
                    map.insert(
                        "startup".to_string(),
                        startup
                            .as_ref()
                            .map_or(Value::Null, |operation| self::value(operation.as_ref())),
                    );
                }
                value
            }
            Output::Templates {
                templates,
                next_cursor,
            } => json!({"templates": templates, "next_cursor": next_cursor}),
            Output::TemplateVersions {
                versions,
                next_cursor,
            } => json!({"versions": versions, "next_cursor": next_cursor}),
            Output::Operation(operation) => value(operation.as_ref()),
            Output::Snapshot(snapshot) => value(snapshot.as_ref()),
            Output::Snapshots {
                snapshots,
                next_cursor,
            } => json!({"snapshots": snapshots, "next_cursor": next_cursor}),
            Output::Toolkit {
                toolkit,
                operation: None,
            } => value(toolkit.as_ref()),
            Output::Toolkit {
                toolkit,
                operation: Some(operation),
            } => json!({"toolkit": toolkit, "operation": operation}),
            Output::Toolkits {
                toolkits,
                next_cursor,
            } => json!({"toolkits": toolkits, "next_cursor": next_cursor}),
            Output::DiskVersion(version) => value(version.as_ref()),
            Output::DiskVersions { page, .. } => value(page.as_ref()),
            Output::TenantDiskVersion(version) => value(version.as_ref()),
            Output::TenantDiskVersions(list) => value(list),
            Output::DiskVersionUsage(usage) => value(usage),
            Output::PolicyVersion { version, created } => {
                let mut value = value(version.as_ref());
                if let (Some(created), Value::Object(map)) = (created, &mut value) {
                    map.insert("created".to_string(), Value::Bool(*created));
                }
                value
            }
            Output::PolicyVersions {
                versions,
                next_cursor,
            } => json!({"versions": versions, "next_cursor": next_cursor}),
            Output::Compiled {
                digest,
                canonical_bytes,
                document,
            } => {
                json!({"digest": digest, "canonical_bytes": canonical_bytes, "document": document})
            }
            Output::Metrics(exposition) => json!({"metrics": exposition}),
            Output::Accessibility(answer) => value(answer.as_ref()),
            Output::File { file, bytes } => json!({"file": file, "bytes": bytes}),
            Output::Binding(binding) => value(binding.as_ref()),
            Output::Ticket(ticket) => value(ticket),
            Output::Stat(stat) => value(stat),
            Output::Transfer { path, result } => {
                json!({"path": path, "bytes": result.bytes, "sha256": result.sha256})
            }
            Output::Workspace(workspace) => json!({"workspace_id": workspace}),
            Output::WorkspaceCommit(done) => value(done),
            Output::WorkspaceDeleted { workspace, deleted } => {
                json!({"workspace_id": workspace, "deleted": deleted})
            }
            Output::Desktop {
                descriptor,
                grant_file,
            } => {
                let mut shown = value(descriptor.as_ref());
                shown["grant_file"] = json!(grant_file);
                shown
            }
            Output::DesktopLink {
                link_file,
                expires_at,
            } => json!({"link_file": link_file, "expires_at": expires_at}),
            Output::Exec(output) => json!({
                "execution_id": output.execution_id,
                "exit_code": output.exit_code,
                "setup_error": output.setup_error,
                "oom_killed": output.oom_killed,
                "cpu_time_us": output.cpu_time.map(|used| used.as_micros() as u64),
                "stdout": String::from_utf8_lossy(&output.stdout),
                "stderr": String::from_utf8_lossy(&output.stderr),
            }),
        }
    }

    fn text(&self) -> String {
        match self {
            Output::Sandbox(sandbox) => sandbox_text(sandbox),
            Output::Sandboxes {
                sandboxes,
                next_cursor,
                unreached_nodes,
                anchors_unread,
            } => {
                let rows: Vec<Vec<String>> = sandboxes
                    .iter()
                    .map(|sandbox| {
                        let mut state = wire(&sandbox.state);
                        if sandbox.archived {
                            state.push_str(" (archived)");
                        }
                        vec![
                            sandbox.sandbox_id.clone(),
                            state,
                            sandbox.template.clone(),
                            sandbox.vcpus.to_string(),
                            sandbox.mem_mib.to_string(),
                            labels(sandbox),
                        ]
                    })
                    .collect();
                let mut out = table(
                    &[
                        "SANDBOX_ID",
                        "STATE",
                        "TEMPLATE",
                        "VCPUS",
                        "MEM_MIB",
                        "LABELS",
                    ],
                    &rows,
                );
                next(&mut out, next_cursor);
                if *unreached_nodes > 0 {
                    let _ = writeln!(out, "partial: nodes not reached: {unreached_nodes}");
                }
                if *anchors_unread {
                    let _ = writeln!(out, "partial: archived sandboxes could not be read");
                }
                out
            }
            Output::TemplateVersion { version, created } => {
                let mut rows = vec![
                    ("template", version_name(version)),
                    ("backend", wire(&version.backend)),
                    ("manifest_digest", version.manifest_digest.clone()),
                    ("origin", version.origin.clone()),
                    ("published", version.published.to_string()),
                    ("tools_release", or_dash(version.tools_release.clone())),
                    (
                        "startups",
                        if version.startups.is_empty() {
                            "-".to_string()
                        } else {
                            version
                                .startups
                                .iter()
                                .map(|startup| {
                                    format!(
                                        "{} ({} vCPU, {} MiB)",
                                        startup.artifact_id, startup.vcpus, startup.mem_mib
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(", ")
                        },
                    ),
                    (
                        "layers",
                        if version.layers.is_empty() {
                            "-".to_string()
                        } else {
                            (version.layers.iter())
                                .map(|layer| {
                                    format!("{} ({} bytes)", layer.digest, layer.size_bytes)
                                })
                                .collect::<Vec<_>>()
                                .join(", ")
                        },
                    ),
                    ("disk_digest", or_dash(version.disk_digest.clone())),
                    ("created_at_ms", version.created_at_ms.to_string()),
                ];
                if let Some(created) = created {
                    rows.insert(
                        1,
                        (
                            "registered",
                            if *created {
                                "new version"
                            } else {
                                "content already held"
                            }
                            .to_string(),
                        ),
                    );
                }
                pairs(&rows)
            }
            Output::Build {
                version,
                created,
                startup,
            } => {
                let mut out = Output::TemplateVersion {
                    version: version.clone(),
                    created: Some(*created),
                }
                .text();
                if let Some(operation) = startup {
                    let _ = writeln!(
                        out,
                        "startup operation {} {}",
                        operation.operation_id,
                        wire(&operation.state)
                    );
                }
                out
            }
            Output::Templates {
                templates,
                next_cursor,
            } => {
                let rows: Vec<Vec<String>> = templates
                    .iter()
                    .map(|template| {
                        vec![
                            format!("{}/{}", template.owner, template.name),
                            template.latest.version.to_string(),
                            wire(&template.latest.backend),
                            template.latest.startups.len().to_string(),
                        ]
                    })
                    .collect();
                let mut out = table(&["TEMPLATE", "LATEST", "BACKEND", "STARTUPS"], &rows);
                next(&mut out, next_cursor);
                out
            }
            Output::TemplateVersions {
                versions,
                next_cursor,
            } => {
                let rows: Vec<Vec<String>> = versions
                    .iter()
                    .map(|version| {
                        vec![
                            version_name(version),
                            version.manifest_digest.clone(),
                            version.startups.len().to_string(),
                            version.created_at_ms.to_string(),
                        ]
                    })
                    .collect();
                let mut out = table(
                    &["VERSION", "MANIFEST_DIGEST", "STARTUPS", "CREATED_AT_MS"],
                    &rows,
                );
                next(&mut out, next_cursor);
                out
            }
            Output::Operation(operation) => {
                let mut rows = vec![
                    ("operation_id", operation.operation_id.to_string()),
                    ("kind", wire(&operation.kind)),
                    ("state", wire(&operation.state)),
                    ("revision", operation.revision.to_string()),
                    (
                        "resource",
                        format!(
                            "{} {}",
                            wire(&operation.resource.kind),
                            operation.resource.id
                        ),
                    ),
                ];
                if let Some(version) = operation.result.as_ref().and_then(template_made) {
                    rows.push(("template", version));
                }
                if let Some(result) = &operation.result {
                    rows.push(("result", result.to_string()));
                }
                if let Some(error) = &operation.error {
                    rows.push(("error", format!("{}: {}", error.code, error.message)));
                }
                rows.push(("updated_at_ms", operation.updated_at_ms.to_string()));
                pairs(&rows)
            }
            Output::Snapshot(snapshot) => pairs(&[
                ("artifact_id", snapshot.artifact_id.clone()),
                ("state", wire(&snapshot.state)),
                ("sandbox_id", or_dash(snapshot.sandbox_id.clone())),
                ("vcpus", or_dash(snapshot.vcpus)),
                ("mem_mib", or_dash(snapshot.mem_mib)),
                ("created_at_ms", snapshot.created_at_ms.to_string()),
            ]),
            Output::Snapshots {
                snapshots,
                next_cursor,
            } => {
                let rows: Vec<Vec<String>> = snapshots
                    .iter()
                    .map(|snapshot| {
                        vec![
                            snapshot.artifact_id.clone(),
                            wire(&snapshot.state),
                            or_dash(snapshot.sandbox_id.clone()),
                            snapshot.created_at_ms.to_string(),
                        ]
                    })
                    .collect();
                let mut out = table(
                    &["ARTIFACT_ID", "STATE", "SANDBOX_ID", "CREATED_AT_MS"],
                    &rows,
                );
                next(&mut out, next_cursor);
                out
            }
            Output::DiskVersion(version) => pairs(&disk_version(version)),
            Output::TenantDiskVersion(found) => {
                let mut rows = disk_version(&found.version);
                rows.push(("sandbox_id", found.sandbox_id.clone()));
                rows.push(("state", wire(&found.state)));
                rows.push(("ended_at_ms", or_dash(found.ended_at_ms)));
                pairs(&rows)
            }
            Output::TenantDiskVersions(list) => {
                let row = |found: &TenantDiskVersion| {
                    vec![
                        found.version.id.clone(),
                        found.version.taken_at_ms.to_string(),
                        wire(&found.state),
                        or_dash(found.ended_at_ms),
                        label_text(&found.version.labels),
                    ]
                };
                let mut out = table(
                    &["ID", "TAKEN_AT_MS", "STATE", "ENDED_AT_MS", "LABELS"],
                    &list.versions.iter().map(row).collect::<Vec<_>>(),
                );
                next(&mut out, &list.next_cursor);
                out
            }
            Output::DiskVersionUsage(usage) => {
                let row = |disk: &DiskVersionUsage| {
                    vec![
                        disk.sandbox_id.clone(),
                        disk.size_bytes.to_string(),
                        disk.held_bytes.to_string(),
                        disk.held_mib_seconds.to_string(),
                        disk.dropped_versions.to_string(),
                        or_dash(disk.ended_at_ms),
                    ]
                };
                let mut out = table(
                    &[
                        "SANDBOX_ID",
                        "SIZE_BYTES",
                        "HELD_BYTES",
                        "HELD_MIB_SECONDS",
                        "DROPPED",
                        "ENDED_AT_MS",
                    ],
                    &usage.disks.iter().map(row).collect::<Vec<_>>(),
                );
                let durable = &usage.durable;
                let _ = writeln!(
                    out,
                    "durable: {} of {} versions, {} of {} bytes",
                    durable.versions, durable.versions_max, durable.stored_bytes, durable.bytes_max
                );
                next(&mut out, &usage.next_cursor);
                out
            }
            Output::DiskVersions { page, next_cursor } => {
                let row = |version: &DiskVersion| {
                    vec![
                        version.id.clone(),
                        version.sequence.to_string(),
                        version.taken_at_ms.to_string(),
                        version.keep.to_string(),
                        wire(&version.durability),
                        or_dash(version.expires_at_ms),
                    ]
                };
                let mut out = table(
                    &[
                        "ID",
                        "SEQUENCE",
                        "TAKEN_AT_MS",
                        "KEEP",
                        "DURABILITY",
                        "EXPIRES_AT_MS",
                    ],
                    &page.versions.iter().map(row).collect::<Vec<_>>(),
                );
                let rules = &page.rules;
                let _ = writeln!(
                    out,
                    "rules: keep_last_count {}, keep_last_secs {}, max_bytes {}",
                    or_dash(rules.keep_last_count),
                    or_dash(rules.keep_last_secs),
                    or_dash(rules.max_bytes),
                );
                let _ = writeln!(
                    out,
                    "versions_bytes: {}, layers: {}",
                    page.versions_bytes, page.layers
                );
                next(&mut out, next_cursor);
                out
            }
            Output::Toolkit { toolkit, operation } => {
                let mut rows = vec![
                    ("toolkit_id", toolkit.toolkit_id.clone()),
                    ("state", wire(&toolkit.state)),
                    ("digest", or_dash(toolkit.digest.clone())),
                    ("size_bytes", or_dash(toolkit.size_bytes)),
                    ("pushed", toolkit.pushed.to_string()),
                    ("created_at_ms", toolkit.created_at_ms.to_string()),
                ];
                if let Some(operation) = operation {
                    rows.push(("operation_id", operation.operation_id.to_string()));
                    rows.push(("operation", wire(&operation.state)));
                    if let Some(error) = &operation.error {
                        rows.push(("error", format!("{}: {}", error.code, error.message)));
                    }
                } else if let Some(error) = &toolkit.error {
                    rows.push(("error", error.clone()));
                }
                pairs(&rows)
            }
            Output::Toolkits {
                toolkits,
                next_cursor,
            } => {
                let row = |toolkit: &Toolkit| {
                    vec![
                        toolkit.toolkit_id.clone(),
                        wire(&toolkit.state),
                        or_dash(toolkit.size_bytes),
                        toolkit.pushed.to_string(),
                        toolkit.created_at_ms.to_string(),
                    ]
                };
                let mut out = table(
                    &[
                        "TOOLKIT_ID",
                        "STATE",
                        "SIZE_BYTES",
                        "PUSHED",
                        "CREATED_AT_MS",
                    ],
                    &toolkits.iter().map(row).collect::<Vec<_>>(),
                );
                next(&mut out, next_cursor);
                out
            }
            Output::PolicyVersion { version, created } => {
                let mut rows = vec![
                    (
                        "policy",
                        format!("{}@{}", version.policy_id, version.version),
                    ),
                    ("state", wire(&version.state)),
                    ("digest", version.digest.clone()),
                    ("created_at_ms", version.created_at_ms.to_string()),
                ];
                if let Some(revoked) = version.revoked_at_ms {
                    rows.push(("revoked_at_ms", revoked.to_string()));
                }
                if let Some(created) = created {
                    rows.insert(
                        1,
                        (
                            "published",
                            if *created {
                                "new version"
                            } else {
                                "content already held"
                            }
                            .to_string(),
                        ),
                    );
                }
                pairs(&rows)
            }
            Output::PolicyVersions {
                versions,
                next_cursor,
            } => {
                let rows: Vec<Vec<String>> = versions
                    .iter()
                    .map(|version| {
                        vec![
                            version.policy_id.clone(),
                            version.version.clone(),
                            wire(&version.state),
                            version.digest.clone(),
                        ]
                    })
                    .collect();
                let mut out = table(&["POLICY_ID", "VERSION", "STATE", "DIGEST"], &rows);
                next(&mut out, next_cursor);
                out
            }
            Output::Compiled {
                digest,
                canonical_bytes,
                ..
            } => pairs(&[
                ("digest", digest.clone()),
                ("canonical_bytes", canonical_bytes.to_string()),
            ]),
            Output::Metrics(exposition) => exposition.clone(),
            Output::Accessibility(answer) => accessibility_text(answer),
            Output::File { file, bytes } => {
                pairs(&[("file", file.clone()), ("bytes", bytes.to_string())])
            }
            Output::Binding(binding) => pairs(&[
                ("phase", wire(&binding.phase)),
                ("desired_revision", binding.desired_revision.to_string()),
                ("prepared_revision", or_dash(binding.prepared_revision)),
                ("active_revision", or_dash(binding.active_revision)),
                (
                    "last_applied_revision",
                    binding.last_applied_revision.to_string(),
                ),
                ("active_digest", or_dash(binding.active_digest.clone())),
                ("failure", or_dash(binding.failure.clone())),
            ]),
            Output::Ticket(ticket) => pairs(&[
                ("sandbox_id", ticket.sandbox_id.clone()),
                ("ticket", ticket.ticket.clone()),
                ("expires_at_ms", ticket.expires_at_ms.to_string()),
            ]),
            Output::Desktop {
                descriptor,
                grant_file,
            } => pairs(&[
                ("state", wire(&descriptor.state)),
                ("username", descriptor.username.clone()),
                ("port", descriptor.port.to_string()),
                ("certificate_sha256", crate::desktop::digest_of(descriptor)),
                ("grant_file", grant_file.clone()),
            ]),
            Output::DesktopLink {
                link_file,
                expires_at,
            } => pairs(&[
                ("link_file", link_file.clone()),
                ("expires_at", expires_at.to_string()),
            ]),
            Output::Stat(stat) => pairs(&[
                ("path", stat.path.clone()),
                ("kind", wire(&stat.kind)),
                ("size", stat.size.to_string()),
                (
                    "mode",
                    stat.mode
                        .map_or_else(|| "-".to_string(), |mode| format!("{mode:04o}")),
                ),
                ("modified_unix_nanos", stat.modified_unix_nanos.to_string()),
            ]),
            Output::Transfer { path, result } => {
                let mut rows = vec![("path", path.clone()), ("bytes", result.bytes.to_string())];
                if let Some(sha256) = &result.sha256 {
                    rows.push(("sha256", sha256.clone()));
                }
                pairs(&rows)
            }
            Output::Workspace(workspace) => pairs(&[("workspace_id", workspace.clone())]),
            Output::WorkspaceCommit(done) => pairs(&[
                ("workspace_id", done.workspace_id.clone()),
                ("files_changed", done.files_changed.to_string()),
                ("bytes_written", done.bytes_written.to_string()),
            ]),
            Output::WorkspaceDeleted { workspace, deleted } => pairs(&[
                ("workspace_id", workspace.clone()),
                ("deleted", deleted.to_string()),
            ]),
            Output::Exec(output) => {
                let mut out = String::new();
                out.push_str(&String::from_utf8_lossy(&output.stdout));
                out.push_str(&String::from_utf8_lossy(&output.stderr));
                out
            }
        }
    }
}

/// A model as JSON.
fn value<T: Serialize + ?Sized>(model: &T) -> Value {
    serde_json::to_value(model).unwrap_or(Value::Null)
}

/// The version that a finished build made, as a create names it.
fn template_made(result: &serde_json::Value) -> Option<String> {
    let made = result.get("template")?;
    let (owner, name) = (made.get("owner")?.as_str()?, made.get("name")?.as_str()?);
    let version = made.get("version")?.as_u64()?;
    Some(format!("{owner}/{name}@{version}"))
}

#[cfg(test)]
#[path = "output.test.rs"]
mod tests;
