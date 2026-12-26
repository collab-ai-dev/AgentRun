// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

//! Boundary validation: a JSON value is checked against its model's schema in the document before it is
//! decoded, so every pattern, length, bound, count and closed value the schema states holds for a decoded
//! model. The models alone enforce field names, types and enumerations only.

#![forbid(unsafe_code)]

use serde_json::Value;

use crate::models;

/// Where a JSON value breaks its schema, and the rule it breaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The JSON path of the value: `$` for the whole value, `$.a[0]` below it.
    pub at: String,
    /// The rule the value breaks.
    pub rule: &'static str,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.at, self.rule)
    }
}

/// A model whose JSON form a schema of the document constrains.
pub trait Validated {
    /// The model's name in the document.
    const NAME: &'static str;

    /// Checks a JSON value against the model's schema.
    fn validate(value: &Value) -> Result<(), Violation>;
}

/// Checks a JSON value against the schema the document names `name`; `None` when it names none.
pub fn validate(name: &str, value: &Value) -> Option<Result<(), Violation>> {
    let check: fn(&Value, &At<'_>) -> R = match name {
        "ConnectSandbox" => check_connect_sandbox,
        "ConnectSandboxV2" => check_connect_sandbox_v2,
        "EnvVars" => check_env_vars,
        "Error" => check_error,
        "ListedSandbox" => check_listed_sandbox,
        "ListedSandboxes" => check_listed_sandboxes,
        "NewSandbox" => check_new_sandbox,
        "NewSandboxV2" => check_new_sandbox_v2,
        "PauseSandbox" => check_pause_sandbox,
        "Sandbox" => check_sandbox,
        "SandboxAutoResumeConfig" => check_sandbox_auto_resume_config,
        "SandboxDetail" => check_sandbox_detail,
        "SandboxLifecycle" => check_sandbox_lifecycle,
        "SandboxMetadata" => check_sandbox_metadata,
        "SandboxMetric" => check_sandbox_metric,
        "SandboxMetrics" => check_sandbox_metrics,
        "SandboxNetworkConfig" => check_sandbox_network_config,
        "SandboxOnTimeout" => check_sandbox_on_timeout,
        "SandboxState" => check_sandbox_state,
        "SandboxTimeout" => check_sandbox_timeout,
        "SandboxVolumeMount" => check_sandbox_volume_mount,
        _ => return None,
    };
    Some(check(value, &At::Root))
}

/// Every schema name of the document, sorted.
pub const NAMES: &[&str] = &[
    "ConnectSandbox",
    "ConnectSandboxV2",
    "EnvVars",
    "Error",
    "ListedSandbox",
    "ListedSandboxes",
    "NewSandbox",
    "NewSandboxV2",
    "PauseSandbox",
    "Sandbox",
    "SandboxAutoResumeConfig",
    "SandboxDetail",
    "SandboxLifecycle",
    "SandboxMetadata",
    "SandboxMetric",
    "SandboxMetrics",
    "SandboxNetworkConfig",
    "SandboxOnTimeout",
    "SandboxState",
    "SandboxTimeout",
    "SandboxVolumeMount",
];

/// The values of the document's string enumerations, by schema name, sorted by name.
pub const ENUMERATIONS: &[(&str, &[&str])] = &[
    ("SandboxOnTimeout", &["kill", "pause"]),
    ("SandboxState", &["running", "paused"]),
];

/// The values of the string enumeration the document names `name`.
pub fn enumeration(name: &str) -> Option<&'static [&'static str]> {
    ENUMERATIONS
        .binary_search_by(|(n, _)| (*n).cmp(name))
        .ok()
        .map(|i| ENUMERATIONS[i].1)
}

/// Whether every pattern of the document compiles.
pub fn patterns_compile() -> bool {
    true
}

impl Validated for models::ConnectSandbox {
    const NAME: &'static str = "ConnectSandbox";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_connect_sandbox(value, &At::Root)
    }
}

impl Validated for models::ConnectSandboxV2 {
    const NAME: &'static str = "ConnectSandboxV2";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_connect_sandbox_v2(value, &At::Root)
    }
}

impl Validated for models::Error {
    const NAME: &'static str = "Error";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_error(value, &At::Root)
    }
}

impl Validated for models::ListedSandbox {
    const NAME: &'static str = "ListedSandbox";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_listed_sandbox(value, &At::Root)
    }
}

impl Validated for models::NewSandbox {
    const NAME: &'static str = "NewSandbox";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_new_sandbox(value, &At::Root)
    }
}

impl Validated for models::NewSandboxV2 {
    const NAME: &'static str = "NewSandboxV2";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_new_sandbox_v2(value, &At::Root)
    }
}

impl Validated for models::PauseSandbox {
    const NAME: &'static str = "PauseSandbox";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pause_sandbox(value, &At::Root)
    }
}

impl Validated for models::Sandbox {
    const NAME: &'static str = "Sandbox";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox(value, &At::Root)
    }
}

impl Validated for models::SandboxAutoResumeConfig {
    const NAME: &'static str = "SandboxAutoResumeConfig";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_auto_resume_config(value, &At::Root)
    }
}

impl Validated for models::SandboxDetail {
    const NAME: &'static str = "SandboxDetail";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_detail(value, &At::Root)
    }
}

impl Validated for models::SandboxLifecycle {
    const NAME: &'static str = "SandboxLifecycle";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_lifecycle(value, &At::Root)
    }
}

impl Validated for models::SandboxMetric {
    const NAME: &'static str = "SandboxMetric";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_metric(value, &At::Root)
    }
}

impl Validated for models::SandboxNetworkConfig {
    const NAME: &'static str = "SandboxNetworkConfig";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_network_config(value, &At::Root)
    }
}

impl Validated for models::SandboxOnTimeout {
    const NAME: &'static str = "SandboxOnTimeout";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_on_timeout(value, &At::Root)
    }
}

impl Validated for models::SandboxState {
    const NAME: &'static str = "SandboxState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_state(value, &At::Root)
    }
}

impl Validated for models::SandboxTimeout {
    const NAME: &'static str = "SandboxTimeout";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_timeout(value, &At::Root)
    }
}

impl Validated for models::SandboxVolumeMount {
    const NAME: &'static str = "SandboxVolumeMount";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_volume_mount(value, &At::Root)
    }
}

type R = Result<(), Violation>;

#[derive(Clone, Copy)]
enum At<'a> {
    Root,
    Key(&'a At<'a>, &'a str),
    Index(&'a At<'a>, usize),
}

impl At<'_> {
    fn render(&self, out: &mut String) {
        match self {
            At::Root => out.push('$'),
            At::Key(parent, key) => {
                parent.render(out);
                out.push('.');
                out.push_str(key);
            }
            At::Index(parent, i) => {
                parent.render(out);
                out.push_str(&format!("[{i}]"));
            }
        }
    }

    #[cold]
    fn fail(&self, rule: &'static str) -> R {
        let mut at = String::new();
        self.render(&mut at);
        Err(Violation { at, rule })
    }
}

#[inline]
fn refuse(bad: bool, at: &At<'_>, rule: &'static str) -> R {
    if bad { at.fail(rule) } else { Ok(()) }
}

fn is_integer(v: &Value) -> bool {
    v.is_i64() || v.is_u64()
}

fn missing(v: &Value, field: &str) -> bool {
    v.as_object().is_some_and(|o| !o.contains_key(field))
}

fn fields_above(v: &Value, n: usize) -> bool {
    v.as_object().is_some_and(|o| o.len() > n)
}

fn items_above(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| a.len() > n)
}

fn items_below(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| a.len() < n)
}

fn chars_above(v: &Value, n: usize) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() > n && s.chars().count() > n)
}

fn chars_below(v: &Value, n: usize) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() < n || s.chars().count() < n)
}

fn compare(v: &Value, bound: i128) -> Option<std::cmp::Ordering> {
    let n = v.as_number()?;
    if let Some(i) = n.as_i64() {
        return Some(i128::from(i).cmp(&bound));
    }
    if let Some(u) = n.as_u64() {
        return Some(i128::from(u).cmp(&bound));
    }
    n.as_f64().and_then(|f| f.partial_cmp(&(bound as f64)))
}

fn below(v: &Value, bound: i128) -> bool {
    compare(v, bound) == Some(std::cmp::Ordering::Less)
}

fn above(v: &Value, bound: i128) -> bool {
    compare(v, bound) == Some(std::cmp::Ordering::Greater)
}

fn check_connect_sandbox(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "timeout"), at, "missing field timeout")?;
    for (k1, x2) in v.as_object().into_iter().flatten() {
        let at3 = &At::Key(at, k1);
        match k1.as_str() {
            "timeout" => {
                refuse(!(is_integer(x2)), at3, "not integer")?;
                refuse(below(x2, 0), at3, "below 0")?;
                refuse(above(x2, 4294967295), at3, "above 4294967295")?;
            }
            _ => {
                return at3.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_connect_sandbox_v2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k4, x5) in v.as_object().into_iter().flatten() {
        let at6 = &At::Key(at, k4);
        match k4.as_str() {
            "timeout" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
                refuse(below(x5, 0), at6, "below 0")?;
                refuse(above(x5, 4294967295), at6, "above 4294967295")?;
            }
            "memory" => {
                refuse(!(x5.is_boolean()), at6, "not boolean")?;
            }
            "cpuCount" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
                refuse(below(x5, 1), at6, "below 1")?;
                refuse(above(x5, 32), at6, "above 32")?;
            }
            "memoryMB" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
                refuse(below(x5, 1), at6, "below 1")?;
            }
            _ => {
                return at6.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_env_vars(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k7, x8) in v.as_object().into_iter().flatten() {
        let at9 = &At::Key(at, k7);
        refuse(!(x8.is_string()), at9, "not string")?;
        refuse(chars_above(x8, 32768), at9, "longer than 32768 characters")?;
    }
    Ok(())
}

fn check_error(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "code"), at, "missing field code")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    for (k10, x11) in v.as_object().into_iter().flatten() {
        let at12 = &At::Key(at, k10);
        match k10.as_str() {
            "code" => {
                refuse(!(is_integer(x11)), at12, "not integer")?;
                refuse(below(x11, 400), at12, "below 400")?;
                refuse(above(x11, 599), at12, "above 599")?;
            }
            "message" => {
                refuse(!(x11.is_string()), at12, "not string")?;
            }
            "error_code" => {
                refuse(!(x11.is_string()), at12, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_listed_sandbox(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templateID"), at, "missing field templateID")?;
    refuse(missing(v, "sandboxID"), at, "missing field sandboxID")?;
    refuse(missing(v, "clientID"), at, "missing field clientID")?;
    refuse(missing(v, "startedAt"), at, "missing field startedAt")?;
    refuse(missing(v, "endAt"), at, "missing field endAt")?;
    refuse(missing(v, "cpuCount"), at, "missing field cpuCount")?;
    refuse(missing(v, "memoryMB"), at, "missing field memoryMB")?;
    refuse(missing(v, "diskSizeMB"), at, "missing field diskSizeMB")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "envdVersion"), at, "missing field envdVersion")?;
    refuse(
        missing(v, "pausedRetentionSeconds"),
        at,
        "missing field pausedRetentionSeconds",
    )?;
    refuse(missing(v, "expiresAt"), at, "missing field expiresAt")?;
    for (k13, x14) in v.as_object().into_iter().flatten() {
        let at15 = &At::Key(at, k13);
        match k13.as_str() {
            "templateID" => {
                refuse(!(x14.is_string()), at15, "not string")?;
            }
            "sandboxID" => {
                refuse(!(x14.is_string()), at15, "not string")?;
            }
            "clientID" => {
                refuse(!(x14.is_string()), at15, "not string")?;
            }
            "startedAt" => {
                refuse(!(x14.is_string()), at15, "not string")?;
            }
            "endAt" => {
                refuse(!(x14.is_string()), at15, "not string")?;
            }
            "cpuCount" => {
                refuse(!(is_integer(x14)), at15, "not integer")?;
                refuse(below(x14, 1), at15, "below 1")?;
                refuse(above(x14, 4294967295), at15, "above 4294967295")?;
            }
            "memoryMB" => {
                refuse(!(is_integer(x14)), at15, "not integer")?;
                refuse(below(x14, 1), at15, "below 1")?;
            }
            "diskSizeMB" => {
                refuse(!(is_integer(x14)), at15, "not integer")?;
                refuse(below(x14, 1), at15, "below 1")?;
            }
            "metadata" => {
                check_sandbox_metadata(x14, at15)?;
            }
            "state" => {
                check_sandbox_state(x14, at15)?;
            }
            "envdVersion" => {
                refuse(!(x14.is_string()), at15, "not string")?;
            }
            "pausedRetentionSeconds" => {
                refuse(
                    !(is_integer(x14) || x14.is_null()),
                    at15,
                    "not integer or null",
                )?;
                refuse(below(x14, 1), at15, "below 1")?;
            }
            "expiresAt" => {
                refuse(
                    !(x14.is_string() || x14.is_null()),
                    at15,
                    "not string or null",
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_listed_sandboxes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    for (i, x16) in v.as_array().into_iter().flatten().enumerate() {
        let at17 = &At::Index(at, i);
        check_listed_sandbox(x16, at17)?;
    }
    Ok(())
}

fn check_new_sandbox(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templateID"), at, "missing field templateID")?;
    for (k18, x19) in v.as_object().into_iter().flatten() {
        let at20 = &At::Key(at, k18);
        match k18.as_str() {
            "templateID" => {
                refuse(!(x19.is_string()), at20, "not string")?;
                refuse(chars_below(x19, 1), at20, "shorter than 1 characters")?;
                refuse(chars_above(x19, 256), at20, "longer than 256 characters")?;
            }
            "timeout" => {
                refuse(!(is_integer(x19)), at20, "not integer")?;
                refuse(below(x19, 1), at20, "below 1")?;
                refuse(above(x19, 604800), at20, "above 604800")?;
            }
            "autoPause" => {
                refuse(!(x19.is_boolean()), at20, "not boolean")?;
            }
            "autoPauseMemory" => {
                refuse(!(x19.is_boolean()), at20, "not boolean")?;
            }
            "autoResume" => {
                check_sandbox_auto_resume_config(x19, at20)?;
            }
            "secure" => {
                refuse(!(x19.is_boolean()), at20, "not boolean")?;
            }
            "allow_internet_access" => {
                refuse(!(x19.is_boolean()), at20, "not boolean")?;
            }
            "network" => {
                check_sandbox_network_config(x19, at20)?;
            }
            "metadata" => {
                check_sandbox_metadata(x19, at20)?;
            }
            "envVars" => {
                check_env_vars(x19, at20)?;
            }
            "mcp" => {
                refuse(!(x19.is_object()), at20, "not object")?;
            }
            "volumeMounts" => {
                refuse(!(x19.is_array()), at20, "not array")?;
                refuse(items_above(x19, 16), at20, "more than 16 items")?;
                for (i, x21) in x19.as_array().into_iter().flatten().enumerate() {
                    let at22 = &At::Index(at20, i);
                    check_sandbox_volume_mount(x21, at22)?;
                }
            }
            _ => {
                return at20.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_new_sandbox_v2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templateID"), at, "missing field templateID")?;
    for (k23, x24) in v.as_object().into_iter().flatten() {
        let at25 = &At::Key(at, k23);
        match k23.as_str() {
            "templateID" => {
                refuse(!(x24.is_string()), at25, "not string")?;
                refuse(chars_below(x24, 1), at25, "shorter than 1 characters")?;
                refuse(chars_above(x24, 256), at25, "longer than 256 characters")?;
            }
            "timeout" => {
                refuse(!(is_integer(x24)), at25, "not integer")?;
                refuse(below(x24, 1), at25, "below 1")?;
                refuse(above(x24, 604800), at25, "above 604800")?;
            }
            "cpuCount" => {
                refuse(!(is_integer(x24)), at25, "not integer")?;
                refuse(below(x24, 1), at25, "below 1")?;
                refuse(above(x24, 32), at25, "above 32")?;
            }
            "memoryMB" => {
                refuse(!(is_integer(x24)), at25, "not integer")?;
                refuse(below(x24, 1), at25, "below 1")?;
            }
            "autoPause" => {
                refuse(!(x24.is_boolean()), at25, "not boolean")?;
            }
            "autoPauseMemory" => {
                refuse(!(x24.is_boolean()), at25, "not boolean")?;
            }
            "autoResume" => {
                check_sandbox_auto_resume_config(x24, at25)?;
            }
            "pausedRetentionSeconds" => {
                refuse(
                    !(is_integer(x24) || x24.is_null()),
                    at25,
                    "not integer or null",
                )?;
                refuse(below(x24, 3600), at25, "below 3600")?;
            }
            "secure" => {
                refuse(!(x24.is_boolean()), at25, "not boolean")?;
            }
            "allow_internet_access" => {
                refuse(!(x24.is_boolean()), at25, "not boolean")?;
            }
            "network" => {
                check_sandbox_network_config(x24, at25)?;
            }
            "metadata" => {
                check_sandbox_metadata(x24, at25)?;
            }
            "envVars" => {
                check_env_vars(x24, at25)?;
            }
            "mcp" => {
                refuse(!(x24.is_object()), at25, "not object")?;
            }
            "volumeMounts" => {
                refuse(!(x24.is_array()), at25, "not array")?;
                refuse(items_above(x24, 16), at25, "more than 16 items")?;
                for (i, x26) in x24.as_array().into_iter().flatten().enumerate() {
                    let at27 = &At::Index(at25, i);
                    check_sandbox_volume_mount(x26, at27)?;
                }
            }
            _ => {
                return at25.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pause_sandbox(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k28, x29) in v.as_object().into_iter().flatten() {
        let at30 = &At::Key(at, k28);
        match k28.as_str() {
            "memory" => {
                refuse(!(x29.is_boolean()), at30, "not boolean")?;
            }
            "requireHealthyGuest" => {
                refuse(!(x29.is_boolean()), at30, "not boolean")?;
            }
            _ => {
                return at30.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templateID"), at, "missing field templateID")?;
    refuse(missing(v, "sandboxID"), at, "missing field sandboxID")?;
    refuse(missing(v, "clientID"), at, "missing field clientID")?;
    refuse(missing(v, "envdVersion"), at, "missing field envdVersion")?;
    refuse(
        missing(v, "envdAccessToken"),
        at,
        "missing field envdAccessToken",
    )?;
    refuse(missing(v, "domain"), at, "missing field domain")?;
    for (k31, x32) in v.as_object().into_iter().flatten() {
        let at33 = &At::Key(at, k31);
        match k31.as_str() {
            "templateID" => {
                refuse(!(x32.is_string()), at33, "not string")?;
            }
            "sandboxID" => {
                refuse(!(x32.is_string()), at33, "not string")?;
            }
            "alias" => {
                refuse(!(x32.is_string()), at33, "not string")?;
            }
            "clientID" => {
                refuse(!(x32.is_string()), at33, "not string")?;
            }
            "envdVersion" => {
                refuse(!(x32.is_string()), at33, "not string")?;
            }
            "envdAccessToken" => {
                refuse(!(x32.is_string()), at33, "not string")?;
            }
            "domain" => {
                refuse(!(x32.is_string()), at33, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_auto_resume_config(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k34, x35) in v.as_object().into_iter().flatten() {
        let at36 = &At::Key(at, k34);
        match k34.as_str() {
            "enabled" => {
                refuse(!(x35.is_boolean()), at36, "not boolean")?;
            }
            _ => {
                return at36.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_detail(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templateID"), at, "missing field templateID")?;
    refuse(missing(v, "sandboxID"), at, "missing field sandboxID")?;
    refuse(missing(v, "clientID"), at, "missing field clientID")?;
    refuse(missing(v, "startedAt"), at, "missing field startedAt")?;
    refuse(missing(v, "endAt"), at, "missing field endAt")?;
    refuse(missing(v, "cpuCount"), at, "missing field cpuCount")?;
    refuse(missing(v, "memoryMB"), at, "missing field memoryMB")?;
    refuse(missing(v, "diskSizeMB"), at, "missing field diskSizeMB")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "envdVersion"), at, "missing field envdVersion")?;
    refuse(
        missing(v, "envdAccessToken"),
        at,
        "missing field envdAccessToken",
    )?;
    refuse(missing(v, "domain"), at, "missing field domain")?;
    refuse(missing(v, "lifecycle"), at, "missing field lifecycle")?;
    refuse(
        missing(v, "pausedRetentionSeconds"),
        at,
        "missing field pausedRetentionSeconds",
    )?;
    refuse(missing(v, "expiresAt"), at, "missing field expiresAt")?;
    for (k37, x38) in v.as_object().into_iter().flatten() {
        let at39 = &At::Key(at, k37);
        match k37.as_str() {
            "templateID" => {
                refuse(!(x38.is_string()), at39, "not string")?;
            }
            "sandboxID" => {
                refuse(!(x38.is_string()), at39, "not string")?;
            }
            "clientID" => {
                refuse(!(x38.is_string()), at39, "not string")?;
            }
            "startedAt" => {
                refuse(!(x38.is_string()), at39, "not string")?;
            }
            "endAt" => {
                refuse(!(x38.is_string()), at39, "not string")?;
            }
            "cpuCount" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 1), at39, "below 1")?;
                refuse(above(x38, 4294967295), at39, "above 4294967295")?;
            }
            "memoryMB" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 1), at39, "below 1")?;
            }
            "diskSizeMB" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 1), at39, "below 1")?;
            }
            "metadata" => {
                check_sandbox_metadata(x38, at39)?;
            }
            "state" => {
                check_sandbox_state(x38, at39)?;
            }
            "envdVersion" => {
                refuse(!(x38.is_string()), at39, "not string")?;
            }
            "envdAccessToken" => {
                refuse(!(x38.is_string()), at39, "not string")?;
            }
            "domain" => {
                refuse(!(x38.is_string()), at39, "not string")?;
            }
            "lifecycle" => {
                check_sandbox_lifecycle(x38, at39)?;
            }
            "pausedRetentionSeconds" => {
                refuse(
                    !(is_integer(x38) || x38.is_null()),
                    at39,
                    "not integer or null",
                )?;
                refuse(below(x38, 1), at39, "below 1")?;
            }
            "expiresAt" => {
                refuse(
                    !(x38.is_string() || x38.is_null()),
                    at39,
                    "not string or null",
                )?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_lifecycle(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "autoResume"), at, "missing field autoResume")?;
    refuse(missing(v, "onTimeout"), at, "missing field onTimeout")?;
    for (k40, x41) in v.as_object().into_iter().flatten() {
        let at42 = &At::Key(at, k40);
        match k40.as_str() {
            "autoResume" => {
                refuse(!(x41.is_boolean()), at42, "not boolean")?;
            }
            "onTimeout" => {
                check_sandbox_on_timeout(x41, at42)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_metadata(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k43, x44) in v.as_object().into_iter().flatten() {
        let at45 = &At::Key(at, k43);
        refuse(!(x44.is_string()), at45, "not string")?;
        refuse(chars_above(x44, 4096), at45, "longer than 4096 characters")?;
    }
    Ok(())
}

fn check_sandbox_metric(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "timestamp"), at, "missing field timestamp")?;
    refuse(
        missing(v, "timestampUnix"),
        at,
        "missing field timestampUnix",
    )?;
    refuse(missing(v, "cpuCount"), at, "missing field cpuCount")?;
    refuse(missing(v, "cpuUsedPct"), at, "missing field cpuUsedPct")?;
    refuse(missing(v, "memUsed"), at, "missing field memUsed")?;
    refuse(missing(v, "memTotal"), at, "missing field memTotal")?;
    refuse(missing(v, "memCache"), at, "missing field memCache")?;
    refuse(missing(v, "diskUsed"), at, "missing field diskUsed")?;
    refuse(missing(v, "diskTotal"), at, "missing field diskTotal")?;
    for (k46, x47) in v.as_object().into_iter().flatten() {
        let at48 = &At::Key(at, k46);
        match k46.as_str() {
            "timestamp" => {
                refuse(!(x47.is_string()), at48, "not string")?;
            }
            "timestampUnix" => {
                refuse(!(is_integer(x47)), at48, "not integer")?;
                refuse(below(x47, 0), at48, "below 0")?;
            }
            "cpuCount" => {
                refuse(!(is_integer(x47)), at48, "not integer")?;
                refuse(below(x47, 0), at48, "below 0")?;
                refuse(above(x47, 4294967295), at48, "above 4294967295")?;
            }
            "cpuUsedPct" => {
                refuse(!(x47.is_number()), at48, "not number")?;
                refuse(below(x47, 0), at48, "below 0")?;
            }
            "memUsed" => {
                refuse(!(is_integer(x47)), at48, "not integer")?;
                refuse(below(x47, 0), at48, "below 0")?;
            }
            "memTotal" => {
                refuse(!(is_integer(x47)), at48, "not integer")?;
                refuse(below(x47, 0), at48, "below 0")?;
            }
            "memCache" => {
                refuse(!(is_integer(x47)), at48, "not integer")?;
                refuse(below(x47, 0), at48, "below 0")?;
            }
            "diskUsed" => {
                refuse(!(is_integer(x47)), at48, "not integer")?;
                refuse(below(x47, 0), at48, "below 0")?;
            }
            "diskTotal" => {
                refuse(!(is_integer(x47)), at48, "not integer")?;
                refuse(below(x47, 0), at48, "below 0")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_metrics(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_below(v, 1), at, "fewer than 1 items")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    for (i, x49) in v.as_array().into_iter().flatten().enumerate() {
        let at50 = &At::Index(at, i);
        check_sandbox_metric(x49, at50)?;
    }
    Ok(())
}

fn check_sandbox_network_config(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k51, x52) in v.as_object().into_iter().flatten() {
        let at53 = &At::Key(at, k51);
        match k51.as_str() {
            "allowOut" => {
                refuse(!(x52.is_array()), at53, "not array")?;
                refuse(items_above(x52, 256), at53, "more than 256 items")?;
                for (i, x54) in x52.as_array().into_iter().flatten().enumerate() {
                    let at55 = &At::Index(at53, i);
                    refuse(!(x54.is_string()), at55, "not string")?;
                    refuse(chars_below(x54, 1), at55, "shorter than 1 characters")?;
                    refuse(chars_above(x54, 255), at55, "longer than 255 characters")?;
                }
            }
            "denyOut" => {
                refuse(!(x52.is_array()), at53, "not array")?;
                refuse(items_above(x52, 256), at53, "more than 256 items")?;
                for (i, x56) in x52.as_array().into_iter().flatten().enumerate() {
                    let at57 = &At::Index(at53, i);
                    refuse(!(x56.is_string()), at57, "not string")?;
                    refuse(chars_below(x56, 1), at57, "shorter than 1 characters")?;
                    refuse(chars_above(x56, 255), at57, "longer than 255 characters")?;
                }
            }
            "allowPublicTraffic" => {
                refuse(!(x52.is_boolean()), at53, "not boolean")?;
            }
            "maskRequestHost" => {
                refuse(!(x52.is_string()), at53, "not string")?;
            }
            "rules" => {
                refuse(!(x52.is_object()), at53, "not object")?;
            }
            _ => {
                return at53.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_on_timeout(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("kill" | "pause"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("running" | "paused"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_timeout(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "timeout"), at, "missing field timeout")?;
    for (k58, x59) in v.as_object().into_iter().flatten() {
        let at60 = &At::Key(at, k58);
        match k58.as_str() {
            "timeout" => {
                refuse(!(is_integer(x59)), at60, "not integer")?;
                refuse(below(x59, 1), at60, "below 1")?;
                refuse(above(x59, 4294967295), at60, "above 4294967295")?;
            }
            _ => {
                return at60.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_volume_mount(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k61, x62) in v.as_object().into_iter().flatten() {
        let at63 = &At::Key(at, k61);
        match k61.as_str() {
            "name" => {
                refuse(!(x62.is_string()), at63, "not string")?;
                refuse(chars_below(x62, 1), at63, "shorter than 1 characters")?;
                refuse(chars_above(x62, 2048), at63, "longer than 2048 characters")?;
            }
            "path" => {
                refuse(!(x62.is_string()), at63, "not string")?;
                refuse(chars_below(x62, 2), at63, "shorter than 2 characters")?;
                refuse(chars_above(x62, 4096), at63, "longer than 4096 characters")?;
            }
            _ => {
                return at63.fail("unknown field");
            }
        }
    }
    Ok(())
}
