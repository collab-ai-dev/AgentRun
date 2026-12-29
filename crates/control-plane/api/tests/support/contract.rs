//! The HTTP contracts, read from their text: the operations, their path parameters and the
//! callers each names.

use axum::http::Method;
use serde_json::{Value, json};

/// One operation of a contract.
#[derive(Clone, Debug)]
pub struct Operation {
    pub id: String,
    pub method: Method,
    pub path: String,
    /// Each path parameter with the schema it names.
    pub parameters: Vec<(String, String)>,
    /// The roles that may call it.
    pub callers: Vec<String>,
    /// The schema of the body it takes.
    pub body: Option<String>,
    /// The statuses it declares.
    pub statuses: Vec<u16>,
}

impl Operation {
    /// Whether `path` is one of this operation's.
    pub fn serves(&self, path: &str) -> bool {
        let (own, given) = (self.path.split('/'), path.split('/'));
        own.clone().count() == given.clone().count()
            && own
                .zip(given)
                .all(|(own, given)| match own.split_once('{') {
                    None => own == given,
                    Some((head, rest)) => {
                        let (_, tail) = rest.split_once('}').unwrap();
                        given
                            .strip_prefix(head)
                            .and_then(|given| given.strip_suffix(tail))
                            .is_some_and(|value| !value.is_empty())
                    }
                })
    }
}

/// The text after `key:` in a line of the contract, where the line holds it.
fn value_of<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.trim()
        .trim_start_matches("- ")
        .strip_prefix(key)?
        .strip_prefix(':')
        .map(str::trim)
}

/// The last name of a `$ref`.
fn reference(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once("#/components/")?;
    rest.split_once('"')?.0.rsplit('/').next()
}

/// The operations of the `public` or the `internal` contract, read from its text. The document is
/// written in one fixed form, so its lines are enough.
pub fn operations(contract: &str) -> Vec<Operation> {
    let text = std::fs::read_to_string(format!(
        "{}/../../../specs/openapi/{contract}.yaml",
        env!("CARGO_MANIFEST_DIR"),
    ))
    .unwrap();
    let lines: Vec<&str> = text.lines().collect();
    // The shared parameters that stand in a path: component name, parameter name, schema. The
    // internal contract shares none.
    let start = lines
        .iter()
        .position(|l| *l == "  parameters:")
        .unwrap_or(lines.len());
    let mut shared = Vec::new();
    for (n, line) in lines.iter().enumerate().skip(start + 1) {
        if !line.starts_with("    ") {
            break;
        }
        let named = line
            .strip_prefix("    ")
            .and_then(|l| l.strip_suffix(':'))
            .filter(|l| !l.starts_with(' '));
        if let Some(name) = named
            && value_of(lines[n + 2], "in") == Some("path")
        {
            shared.push((
                name.to_owned(),
                value_of(lines[n + 1], "name").unwrap().to_owned(),
                reference(lines[n + 4]).unwrap_or("string").to_owned(),
            ));
        }
    }
    let mut found: Vec<Operation> = Vec::new();
    let mut path = String::new();
    for (n, line) in lines.iter().enumerate() {
        if *line == "components:" {
            break;
        }
        if let Some(at) = line.strip_prefix("  /").and_then(|l| l.strip_suffix(':')) {
            path = format!("/{at}");
            continue;
        }
        let method = match *line {
            "    get:" => Method::GET,
            "    put:" => Method::PUT,
            "    post:" => Method::POST,
            "    patch:" => Method::PATCH,
            "    delete:" => Method::DELETE,
            _ => {
                let Some(operation) = found.last_mut().filter(|o| o.path == path) else {
                    continue;
                };
                if let Some(named) = line
                    .strip_prefix("      x-agentrun-callers: [")
                    .and_then(|l| l.strip_suffix(']'))
                {
                    operation.callers = named.split(", ").map(str::to_owned).collect();
                } else if let Some(status) = line
                    .strip_prefix("        \"")
                    .and_then(|l| l.split_once("\":"))
                {
                    operation.statuses.push(status.0.parse().unwrap());
                } else if *line == "      requestBody:" {
                    operation.body = reference(lines[n + 4]).map(str::to_owned);
                } else if value_of(line, "in") == Some("path") {
                    operation.parameters.push((
                        value_of(lines[n - 1], "name").unwrap().to_owned(),
                        reference(lines[n + 2]).unwrap_or("string").to_owned(),
                    ));
                } else if line.contains("#/components/parameters/")
                    && let Some(named) = reference(line)
                    && let Some((_, name, schema)) = shared.iter().find(|(c, _, _)| c == named)
                {
                    operation.parameters.push((name.clone(), schema.clone()));
                }
                continue;
            }
        };
        found.push(Operation {
            id: value_of(lines[n + 1], "operationId").unwrap().to_owned(),
            method,
            path: path.clone(),
            parameters: Vec::new(),
            callers: Vec::new(),
            body: None,
            statuses: Vec::new(),
        });
    }
    found
}

/// A value of `schema` that parses. A new kind of path parameter is added here.
pub fn sample(schema: &str, tenant: &str) -> String {
    match schema {
        "SandboxId" => format!("ar1-{tenant}-0190f0e87c1a7000800000000-node0001"),
        "DiskVersionId" => format!(
            "dv1-ar1-{tenant}-0190f0e87c1a7000800000000-node0001-0190f1e2d3c47a5b8c6d7e8f90a1b2c3"
        ),
        "OperationId" => "0190f0e87c1a70008000000000000001".to_owned(),
        "ArtifactId" => format!("art1-{tenant}-0190f0e87c1a80008000000000000001"),
        "TenantId" => tenant.to_owned(),
        "TemplateName" => "base".to_owned(),
        "WarmProfileId" | "NetworkPolicyId" => "web".to_owned(),
        "NetworkPolicyVersionName" => "v1".to_owned(),
        "NodeId" => "nodea".to_owned(),
        "OriginId" => "o1".to_owned(),
        "string" => "x".to_owned(),
        other => panic!("no sample of a path parameter {other}"),
    }
}

/// The operation's path, with `broken`'s suffix on the value of the parameter it names.
pub fn filled(operation: &Operation, tenant: &str, broken: Option<(&str, &str)>) -> String {
    let mut path = operation.path.clone();
    for (name, schema) in &operation.parameters {
        let suffix = broken.filter(|(at, _)| at == name).map_or("", |(_, s)| s);
        path = path.replace(
            &format!("{{{name}}}"),
            &match name.as_str() {
                "port" => format!("80{suffix}"),
                _ => format!("{}{suffix}", sample(schema, tenant)),
            },
        );
    }
    assert!(!path.contains('{'), "{operation:?} has an unread parameter");
    path
}

/// A body `operation` takes, so a refusal of the request is a refusal of its path. A new
/// operation with a body is added here.
pub fn sample_body(operation: &str, tenant: &str) -> Option<Value> {
    let epoch = "0".repeat(32);
    Some(match operation {
        "createSandbox" => json!({"source": {"kind": "boot", "template": "base"}}),
        "patchSandbox" => json!({"labels": {"a": "b"}}),
        "pauseSandbox"
        | "resumeSandbox"
        | "snapshotSandbox"
        | "touchSandbox"
        | "dumpSandboxSentries"
        | "prepareTemplateStartup" => json!({}),
        "forkSandbox" => json!({"count": 1}),
        "rollbackSandbox" => json!({"snapshot_id": sample("ArtifactId", tenant)}),
        "resizeSandbox" => json!({"vcpus": 1}),
        "publishSandboxTemplate" => json!({"name": "base", "origin": "o1"}),
        "updateSandboxEnvironment" => json!({
            "expected_epoch": epoch, "expected_revision": 0, "mode": "patch", "env": {},
            "remove": []
        }),
        "restartSandboxApplication" => json!({
            "expected_epoch": epoch, "expected_revision": 0, "expected_generation": 0
        }),
        "updateSandboxNetworkPolicy" => json!({
            "expected_revision": 1, "policy": {"restrictions": []}
        }),
        "createSandboxExport" => json!({"toolkit": sample("ArtifactId", tenant), "as": "kit"}),
        "issueIngressTicket" => json!({"port": 80}),
        "issuePortTicket" => json!({"ttl_secs": 60}),
        "registerTemplate" => json!({
            "backend": "firecracker", "manifest_digest": format!("sha256:{}", "1".repeat(64)),
            "manifest": {}, "chain": "{}", "origin": "o1", "root": {"name": "a", "copy": "b"}, "copies": []
        }),
        "setTemplateDistribution" => json!({"level": "disk"}),
        "setWarmProfile" => json!({
            "source": {"kind": "boot", "template": format!("{tenant}/base")}, "count": 1
        }),
        "publishNetworkPolicyVersion" => json!({"allow": {"mode": "none"}, "deny": []}),
        "setToolkitDistribution" => json!({"pushed": true}),
        _ => return None,
    })
}
