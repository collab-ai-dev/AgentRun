//! What a guest of the application image is asked: the gateway's ping, a command through the
//! image's shell service and the business service's id, all through the node's ingress as HTTP/1.1
//! calls framed by their length; and each guest's own mark and facts. The templates are those of a
//! kit's directory.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_sdk::Client;
use agentrun_sdk::data_plane::DataPlaneTarget;
use bytes::Bytes;
use http_body_util::{BodyExt as _, Full};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};

/// Where a guest's own mark is kept.
const MARK: &str = "/dev/shm/agentrun-burst-mark";

/// One application template of the kit: its name and the id its business service answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppTemplate {
    pub name: String,
    pub id: String,
}

/// The kit's application templates.
#[derive(Clone, Debug)]
pub struct Kit {
    pub dir: PathBuf,
    pub gateway_port: u16,
    pub business_port: u16,
    pub templates: Vec<AppTemplate>,
}

impl Kit {
    /// The kit in `dir`, from its `templates.json`.
    pub fn read(dir: &Path) -> Result<Kit, String> {
        let path = dir.join("templates.json");
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Kit::parse(dir, &text)
    }

    /// The kit of `templates.json`'s `text`.
    pub fn parse(dir: &Path, text: &str) -> Result<Kit, String> {
        let document: Value =
            serde_json::from_str(text).map_err(|e| format!("templates.json: {e}"))?;
        let port = |key: &str| {
            document[key]
                .as_u64()
                .and_then(|port| u16::try_from(port).ok())
                .ok_or_else(|| format!("templates.json names no {key}"))
        };
        let templates = document["templates"]
            .as_array()
            .ok_or("templates.json names no templates")?
            .iter()
            .map(|template| {
                Ok(AppTemplate {
                    name: template["name"]
                        .as_str()
                        .ok_or("a template names no name")?
                        .to_owned(),
                    id: template["id"]
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| template["id"].as_u64().map(|id| id.to_string()))
                        .ok_or("a template names no id")?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        if templates.is_empty() {
            return Err("templates.json holds no template".to_owned());
        }
        Ok(Kit {
            dir: dir.to_path_buf(),
            gateway_port: port("gateway_port")?,
            business_port: port("business_port")?,
            templates,
        })
    }
}

/// The bound the image's shell service is given to run a command, in seconds.
const SHELL_TIMEOUT_SECS: u64 = 10;
/// The command a guest's shell service runs to show it is usable, and the line it answers. The
/// answer is computed, so a terminal's echo of the command never reads as its output.
const SHELL_COMMAND: &str = "echo $((6 * 7))";
const SHELL_ANSWER: &str = "42";

/// The code of an SDK error: its public code, else its text.
pub fn code_of(error: &agentrun_sdk::Error) -> String {
    match error.body() {
        Some(body) => serde_json::to_value(body.code)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| error.to_string()),
        None => error.to_string(),
    }
}

/// A failure's class: the status and code of an answer, else what failed, with nothing of the
/// one sandbox in it, so failures of a burst count by class.
pub fn class_of(error: &agentrun_sdk::Error) -> String {
    match error.status() {
        Some(status) if error.body().is_some() => format!("{status} {}", code_of(error)),
        _ => folded(&error.to_string()),
    }
}

/// The longest class of a failure.
const CLASS_MOST: usize = 200;
/// Hexadecimal digits in a row, this many or more, are an identity.
const HEX_LEAST: usize = 8;

/// `text` with every number as `N` and every identity in hexadecimal digits as `X`, cut at 200
/// characters: two failures that differ only in those are one class.
pub fn folded(text: &str) -> String {
    let mut class = String::with_capacity(text.len().min(CLASS_MOST));
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let hex = rest.len()
            - rest
                .trim_start_matches(|c: char| c.is_ascii_hexdigit())
                .len();
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (taken, shown) = if hex >= HEX_LEAST {
            (hex, 'X')
        } else if digits > 0 {
            (digits, 'N')
        } else {
            (first.len_utf8(), first)
        };
        class.push(shown);
        rest = &rest[taken..];
        if class.chars().count() == CLASS_MOST {
            break;
        }
    }
    class
}

/// How long one call of a guest's service may take. A call past it is cut, and its step asks
/// again within the step's own bound: one exchange that hangs (a forward lost, a service that took
/// the connection and never answers) costs its step this bound, not the whole step.
pub const CALL: Duration = Duration::from_secs(10);

/// The bound of a call begun at `now` within a step that ends at `deadline`: [`CALL`], or what is
/// left of the step where that is less, never zero.
pub fn call_bound(deadline: Instant, now: Instant) -> Duration {
    deadline
        .saturating_duration_since(now)
        .min(CALL)
        .max(Duration::from_millis(1))
}

/// One HTTP/1.1 request to guest `port` of `target`'s sandbox, on its loopback, through the
/// node's ingress, on a stream of its own: the status and the body. The answer is framed by its
/// length, so the call never waits for the guest's close. A call is bounded by
/// [`call_bound`]: a step asks a call that hung again, until its own `deadline`.
async fn call(
    client: &Client,
    target: &mut DataPlaneTarget,
    port: u16,
    method: &str,
    path: &str,
    body: Option<String>,
    deadline: Instant,
) -> Result<(u16, Bytes), String> {
    let bound = call_bound(deadline, Instant::now());
    exchange(client, target, port, method, path, body, bound).await
}

/// [`call`], bounded by `bound`.
pub async fn exchange(
    client: &Client,
    target: &mut DataPlaneTarget,
    port: u16,
    method: &str,
    path: &str,
    body: Option<String>,
    bound: Duration,
) -> Result<(u16, Bytes), String> {
    let exchange = async {
        let stream = client
            .connect_port(target, port)
            .await
            .map_err(|error| format!("port {port}: {}", class_of(&error)))?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake::<_, Full<Bytes>>(TokioIo::new(stream))
                .await
                .map_err(|error| format!("the HTTP handshake failed: {error}"))?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        let mut request = hyper::Request::builder()
            .method(method)
            .uri(path)
            .header(hyper::header::HOST, "localhost");
        if body.is_some() {
            request = request.header(hyper::header::CONTENT_TYPE, "application/json");
        }
        let request = request
            .body(Full::new(Bytes::from(body.unwrap_or_default())))
            .map_err(|error| format!("building {method} {path}: {error}"))?;
        let response = sender
            .send_request(request)
            .await
            .map_err(|error| format!("{method} {path} failed: {error}"))?;
        let status = response.status().as_u16();
        let answer = response
            .into_body()
            .collect()
            .await
            .map_err(|error| format!("reading the answer to {method} {path}: {error}"))?
            .to_bytes();
        Ok((status, answer))
    };
    match tokio::time::timeout(bound, exchange).await {
        Ok(answer) => answer,
        Err(_) => Err(format!("{method} {path} had no answer within its bound")),
    }
}

/// The gateway's ping answers 200.
pub async fn ping(
    client: &Client,
    target: &mut DataPlaneTarget,
    gateway_port: u16,
    deadline: Instant,
) -> Result<(), String> {
    match call(
        client,
        target,
        gateway_port,
        "GET",
        "/v1/ping",
        None,
        deadline,
    )
    .await?
    {
        (200, _) => Ok(()),
        (status, _) => Err(format!("the gateway's ping answered {status}")),
    }
}

/// A command through the image's shell service, `POST /v1/shell/exec` on the gateway, answers
/// its computed line with exit code 0.
pub async fn shell(
    client: &Client,
    target: &mut DataPlaneTarget,
    gateway_port: u16,
    deadline: Instant,
) -> Result<(), String> {
    let body = json!({"command": SHELL_COMMAND, "timeout": SHELL_TIMEOUT_SECS}).to_string();
    match call(
        client,
        target,
        gateway_port,
        "POST",
        "/v1/shell/exec",
        Some(body),
        deadline,
    )
    .await?
    {
        (200, body) => shell_answered(&body),
        (status, _) => Err(format!("the shell service answered {status}")),
    }
}

/// The first value of `key` anywhere in a JSON document, depth first.
fn find<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map
            .get(key)
            .or_else(|| map.values().find_map(|item| find(item, key))),
        Value::Array(items) => items.iter().find_map(|item| find(item, key)),
        _ => None,
    }
}

/// The shell service's answer to the usable command: `success` true, an exit code of 0 (or a
/// completed status where it names none), and the computed line among the output's lines. A
/// terminal's echo of the command may come along with the output: only a line that is exactly
/// the answer counts.
pub fn shell_answered(body: &[u8]) -> Result<(), String> {
    let document: Value = serde_json::from_slice(body)
        .map_err(|_| "the shell service answered no JSON".to_owned())?;
    if document
        .get("success")
        .is_some_and(|success| success != &json!(true))
    {
        return Err("the shell service answered success false".to_owned());
    }
    let data = document.get("data").unwrap_or(&document);
    let code = match find(data, "exit_code").and_then(Value::as_i64) {
        Some(code) => code,
        None => match find(data, "status").and_then(Value::as_str) {
            Some("completed" | "success" | "ok") => 0,
            _ => -1,
        },
    };
    if code != 0 {
        return Err(format!("the shell service's command exited {code}"));
    }
    let output = find(data, "output")
        .or_else(|| find(data, "stdout"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if output
        .lines()
        .any(|line| unescaped(line).trim() == SHELL_ANSWER)
    {
        Ok(())
    } else {
        Err("the shell service's output holds no line of the command's answer".to_owned())
    }
}

/// `line` without a terminal's control sequences: its CSI sequences, its OSC sequences (each ends
/// at BEL or at the string terminator, `ESC \` or its 8-bit form), and its other control
/// characters but tabs.
fn unescaped(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    let mut escape = false;
                    for c in chars.by_ref() {
                        if c == '\u{7}' || c == '\u{9c}' || (escape && c == '\\') {
                            break;
                        }
                        escape = c == '\u{1b}';
                    }
                }
                _ => {}
            }
        } else if !c.is_control() || c == '\t' {
            plain.push(c);
        }
    }
    plain
}

/// The id the business service answers.
pub async fn business_id(
    client: &Client,
    target: &mut DataPlaneTarget,
    business_port: u16,
    deadline: Instant,
) -> Result<String, String> {
    match call(client, target, business_port, "GET", "/", None, deadline).await? {
        (200, body) => Ok(String::from_utf8_lossy(&body).trim().to_owned()),
        (status, _) => Err(format!("the business service answered {status}")),
    }
}

/// The command that writes a mark naming the guest's sandbox, `mark`, into its `/dev/shm`, then
/// reads the guest's facts: its CPUs, its memory in KiB and its clock in seconds.
pub fn write_mark(mark: &str) -> Vec<String> {
    vec![
        "sh".to_owned(),
        "-c".to_owned(),
        format!(
            "printf '%s\\n' '{mark}' > {MARK} && nproc && awk '/^MemTotal:/ {{print $2}}' /proc/meminfo && date +%s"
        ),
    ]
}

/// A guest's facts as its mark's write reads them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    pub cpus: u64,
    pub mem_kib: u64,
    pub clock_secs: u64,
}

/// The facts of a mark's write: exactly three non-empty lines of digits, or none.
pub fn parse_facts(text: &str) -> Option<Facts> {
    let lines = lines_of(text);
    let [cpus, mem_kib, clock_secs] = lines.as_slice() else {
        return None;
    };
    Some(Facts {
        cpus: cpus.parse().ok()?,
        mem_kib: mem_kib.parse().ok()?,
        clock_secs: clock_secs.parse().ok()?,
    })
}

/// The command that reads a guest's mark back.
pub fn read_mark() -> Vec<String> {
    vec!["cat".to_owned(), MARK.to_owned()]
}

/// The mark a read shows: exactly one non-empty line, or none.
pub fn parse_mark(text: &str) -> Option<String> {
    match lines_of(text).as_slice() {
        [mark] => Some((*mark).to_owned()),
        _ => None,
    }
}

/// The non-empty lines of `text`, trimmed.
fn lines_of(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

#[cfg(test)]
#[path = "guest.test.rs"]
mod tests;
