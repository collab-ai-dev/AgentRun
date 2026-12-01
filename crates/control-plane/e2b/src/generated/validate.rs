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
        "EnvVars" => check_env_vars,
        "Error" => check_error,
        "ListedSandbox" => check_listed_sandbox,
        "ListedSandboxes" => check_listed_sandboxes,
        "NewSandbox" => check_new_sandbox,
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
    "EnvVars",
    "Error",
    "ListedSandbox",
    "ListedSandboxes",
    "NewSandbox",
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

fn check_env_vars(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k4, x5) in v.as_object().into_iter().flatten() {
        let at6 = &At::Key(at, k4);
        refuse(!(x5.is_string()), at6, "not string")?;
        refuse(chars_above(x5, 32768), at6, "longer than 32768 characters")?;
    }
    Ok(())
}

fn check_error(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "code"), at, "missing field code")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    for (k7, x8) in v.as_object().into_iter().flatten() {
        let at9 = &At::Key(at, k7);
        match k7.as_str() {
            "code" => {
                refuse(!(is_integer(x8)), at9, "not integer")?;
                refuse(below(x8, 400), at9, "below 400")?;
                refuse(above(x8, 599), at9, "above 599")?;
            }
            "message" => {
                refuse(!(x8.is_string()), at9, "not string")?;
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
    for (k10, x11) in v.as_object().into_iter().flatten() {
        let at12 = &At::Key(at, k10);
        match k10.as_str() {
            "templateID" => {
                refuse(!(x11.is_string()), at12, "not string")?;
            }
            "sandboxID" => {
                refuse(!(x11.is_string()), at12, "not string")?;
            }
            "clientID" => {
                refuse(!(x11.is_string()), at12, "not string")?;
            }
            "startedAt" => {
                refuse(!(x11.is_string()), at12, "not string")?;
            }
            "endAt" => {
                refuse(!(x11.is_string()), at12, "not string")?;
            }
            "cpuCount" => {
                refuse(!(is_integer(x11)), at12, "not integer")?;
                refuse(below(x11, 1), at12, "below 1")?;
                refuse(above(x11, 4294967295), at12, "above 4294967295")?;
            }
            "memoryMB" => {
                refuse(!(is_integer(x11)), at12, "not integer")?;
                refuse(below(x11, 1), at12, "below 1")?;
            }
            "diskSizeMB" => {
                refuse(!(is_integer(x11)), at12, "not integer")?;
                refuse(below(x11, 1), at12, "below 1")?;
            }
            "metadata" => {
                check_sandbox_metadata(x11, at12)?;
            }
            "state" => {
                check_sandbox_state(x11, at12)?;
            }
            "envdVersion" => {
                refuse(!(x11.is_string()), at12, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_listed_sandboxes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    for (i, x13) in v.as_array().into_iter().flatten().enumerate() {
        let at14 = &At::Index(at, i);
        check_listed_sandbox(x13, at14)?;
    }
    Ok(())
}

fn check_new_sandbox(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templateID"), at, "missing field templateID")?;
    for (k15, x16) in v.as_object().into_iter().flatten() {
        let at17 = &At::Key(at, k15);
        match k15.as_str() {
            "templateID" => {
                refuse(!(x16.is_string()), at17, "not string")?;
                refuse(chars_below(x16, 1), at17, "shorter than 1 characters")?;
                refuse(chars_above(x16, 256), at17, "longer than 256 characters")?;
            }
            "timeout" => {
                refuse(!(is_integer(x16)), at17, "not integer")?;
                refuse(below(x16, 1), at17, "below 1")?;
                refuse(above(x16, 604800), at17, "above 604800")?;
            }
            "autoPause" => {
                refuse(!(x16.is_boolean()), at17, "not boolean")?;
            }
            "autoPauseMemory" => {
                refuse(!(x16.is_boolean()), at17, "not boolean")?;
            }
            "autoResume" => {
                check_sandbox_auto_resume_config(x16, at17)?;
            }
            "secure" => {
                refuse(!(x16.is_boolean()), at17, "not boolean")?;
            }
            "allow_internet_access" => {
                refuse(!(x16.is_boolean()), at17, "not boolean")?;
            }
            "network" => {
                check_sandbox_network_config(x16, at17)?;
            }
            "metadata" => {
                check_sandbox_metadata(x16, at17)?;
            }
            "envVars" => {
                check_env_vars(x16, at17)?;
            }
            "mcp" => {
                refuse(!(x16.is_object()), at17, "not object")?;
            }
            "volumeMounts" => {
                refuse(!(x16.is_array()), at17, "not array")?;
                refuse(items_above(x16, 16), at17, "more than 16 items")?;
                for (i, x18) in x16.as_array().into_iter().flatten().enumerate() {
                    let at19 = &At::Index(at17, i);
                    check_sandbox_volume_mount(x18, at19)?;
                }
            }
            _ => {
                return at17.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pause_sandbox(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k20, x21) in v.as_object().into_iter().flatten() {
        let at22 = &At::Key(at, k20);
        match k20.as_str() {
            "memory" => {
                refuse(!(x21.is_boolean()), at22, "not boolean")?;
            }
            _ => {
                return at22.fail("unknown field");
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
    for (k23, x24) in v.as_object().into_iter().flatten() {
        let at25 = &At::Key(at, k23);
        match k23.as_str() {
            "templateID" => {
                refuse(!(x24.is_string()), at25, "not string")?;
            }
            "sandboxID" => {
                refuse(!(x24.is_string()), at25, "not string")?;
            }
            "alias" => {
                refuse(!(x24.is_string()), at25, "not string")?;
            }
            "clientID" => {
                refuse(!(x24.is_string()), at25, "not string")?;
            }
            "envdVersion" => {
                refuse(!(x24.is_string()), at25, "not string")?;
            }
            "envdAccessToken" => {
                refuse(!(x24.is_string()), at25, "not string")?;
            }
            "domain" => {
                refuse(!(x24.is_string()), at25, "not string")?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_auto_resume_config(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k26, x27) in v.as_object().into_iter().flatten() {
        let at28 = &At::Key(at, k26);
        match k26.as_str() {
            "enabled" => {
                refuse(!(x27.is_boolean()), at28, "not boolean")?;
            }
            _ => {
                return at28.fail("unknown field");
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
    for (k29, x30) in v.as_object().into_iter().flatten() {
        let at31 = &At::Key(at, k29);
        match k29.as_str() {
            "templateID" => {
                refuse(!(x30.is_string()), at31, "not string")?;
            }
            "sandboxID" => {
                refuse(!(x30.is_string()), at31, "not string")?;
            }
            "clientID" => {
                refuse(!(x30.is_string()), at31, "not string")?;
            }
            "startedAt" => {
                refuse(!(x30.is_string()), at31, "not string")?;
            }
            "endAt" => {
                refuse(!(x30.is_string()), at31, "not string")?;
            }
            "cpuCount" => {
                refuse(!(is_integer(x30)), at31, "not integer")?;
                refuse(below(x30, 1), at31, "below 1")?;
                refuse(above(x30, 4294967295), at31, "above 4294967295")?;
            }
            "memoryMB" => {
                refuse(!(is_integer(x30)), at31, "not integer")?;
                refuse(below(x30, 1), at31, "below 1")?;
            }
            "diskSizeMB" => {
                refuse(!(is_integer(x30)), at31, "not integer")?;
                refuse(below(x30, 1), at31, "below 1")?;
            }
            "metadata" => {
                check_sandbox_metadata(x30, at31)?;
            }
            "state" => {
                check_sandbox_state(x30, at31)?;
            }
            "envdVersion" => {
                refuse(!(x30.is_string()), at31, "not string")?;
            }
            "envdAccessToken" => {
                refuse(!(x30.is_string()), at31, "not string")?;
            }
            "domain" => {
                refuse(!(x30.is_string()), at31, "not string")?;
            }
            "lifecycle" => {
                check_sandbox_lifecycle(x30, at31)?;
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
    for (k32, x33) in v.as_object().into_iter().flatten() {
        let at34 = &At::Key(at, k32);
        match k32.as_str() {
            "autoResume" => {
                refuse(!(x33.is_boolean()), at34, "not boolean")?;
            }
            "onTimeout" => {
                check_sandbox_on_timeout(x33, at34)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn check_sandbox_metadata(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 128), at, "more than 128 fields")?;
    for (k35, x36) in v.as_object().into_iter().flatten() {
        let at37 = &At::Key(at, k35);
        refuse(!(x36.is_string()), at37, "not string")?;
        refuse(chars_above(x36, 4096), at37, "longer than 4096 characters")?;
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
    for (k38, x39) in v.as_object().into_iter().flatten() {
        let at40 = &At::Key(at, k38);
        match k38.as_str() {
            "timestamp" => {
                refuse(!(x39.is_string()), at40, "not string")?;
            }
            "timestampUnix" => {
                refuse(!(is_integer(x39)), at40, "not integer")?;
                refuse(below(x39, 0), at40, "below 0")?;
            }
            "cpuCount" => {
                refuse(!(is_integer(x39)), at40, "not integer")?;
                refuse(below(x39, 0), at40, "below 0")?;
                refuse(above(x39, 4294967295), at40, "above 4294967295")?;
            }
            "cpuUsedPct" => {
                refuse(!(x39.is_number()), at40, "not number")?;
                refuse(below(x39, 0), at40, "below 0")?;
            }
            "memUsed" => {
                refuse(!(is_integer(x39)), at40, "not integer")?;
                refuse(below(x39, 0), at40, "below 0")?;
            }
            "memTotal" => {
                refuse(!(is_integer(x39)), at40, "not integer")?;
                refuse(below(x39, 0), at40, "below 0")?;
            }
            "memCache" => {
                refuse(!(is_integer(x39)), at40, "not integer")?;
                refuse(below(x39, 0), at40, "below 0")?;
            }
            "diskUsed" => {
                refuse(!(is_integer(x39)), at40, "not integer")?;
                refuse(below(x39, 0), at40, "below 0")?;
            }
            "diskTotal" => {
                refuse(!(is_integer(x39)), at40, "not integer")?;
                refuse(below(x39, 0), at40, "below 0")?;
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
    for (i, x41) in v.as_array().into_iter().flatten().enumerate() {
        let at42 = &At::Index(at, i);
        check_sandbox_metric(x41, at42)?;
    }
    Ok(())
}

fn check_sandbox_network_config(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k43, x44) in v.as_object().into_iter().flatten() {
        let at45 = &At::Key(at, k43);
        match k43.as_str() {
            "allowOut" => {
                refuse(!(x44.is_array()), at45, "not array")?;
                refuse(items_above(x44, 256), at45, "more than 256 items")?;
                for (i, x46) in x44.as_array().into_iter().flatten().enumerate() {
                    let at47 = &At::Index(at45, i);
                    refuse(!(x46.is_string()), at47, "not string")?;
                    refuse(chars_below(x46, 1), at47, "shorter than 1 characters")?;
                    refuse(chars_above(x46, 255), at47, "longer than 255 characters")?;
                }
            }
            "denyOut" => {
                refuse(!(x44.is_array()), at45, "not array")?;
                refuse(items_above(x44, 256), at45, "more than 256 items")?;
                for (i, x48) in x44.as_array().into_iter().flatten().enumerate() {
                    let at49 = &At::Index(at45, i);
                    refuse(!(x48.is_string()), at49, "not string")?;
                    refuse(chars_below(x48, 1), at49, "shorter than 1 characters")?;
                    refuse(chars_above(x48, 255), at49, "longer than 255 characters")?;
                }
            }
            "allowPublicTraffic" => {
                refuse(!(x44.is_boolean()), at45, "not boolean")?;
            }
            "maskRequestHost" => {
                refuse(!(x44.is_string()), at45, "not string")?;
            }
            "rules" => {
                refuse(!(x44.is_object()), at45, "not object")?;
            }
            _ => {
                return at45.fail("unknown field");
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
    for (k50, x51) in v.as_object().into_iter().flatten() {
        let at52 = &At::Key(at, k50);
        match k50.as_str() {
            "timeout" => {
                refuse(!(is_integer(x51)), at52, "not integer")?;
                refuse(below(x51, 1), at52, "below 1")?;
                refuse(above(x51, 4294967295), at52, "above 4294967295")?;
            }
            _ => {
                return at52.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_volume_mount(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k53, x54) in v.as_object().into_iter().flatten() {
        let at55 = &At::Key(at, k53);
        match k53.as_str() {
            "name" => {
                refuse(!(x54.is_string()), at55, "not string")?;
                refuse(chars_below(x54, 1), at55, "shorter than 1 characters")?;
                refuse(chars_above(x54, 2048), at55, "longer than 2048 characters")?;
            }
            "path" => {
                refuse(!(x54.is_string()), at55, "not string")?;
                refuse(chars_below(x54, 2), at55, "shorter than 2 characters")?;
                refuse(chars_above(x54, 4096), at55, "longer than 4096 characters")?;
            }
            _ => {
                return at55.fail("unknown field");
            }
        }
    }
    Ok(())
}
