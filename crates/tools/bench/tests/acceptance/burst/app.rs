//! The application arm of the burst: the kit's twenty application templates, the gateway's ping,
//! a command through the image's shell service and the business service's id through the node's
//! ingress (HTTP/1.1 calls framed by their length), each guest's own mark and facts, the page
//! cache the node's files start each burst with, and the parts of a cgroup's memory a guest's
//! cost is split by.

use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_sdk::Client;
use agentrun_sdk::data_plane::DataPlaneTarget;
use bytes::Bytes;
use http_body_util::{BodyExt as _, Full};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};

use crate::real::Backend;

/// The environment variable that names the kit's application templates.
pub const APP_TEMPLATES: &str = "AGENTRUN_ACCEPTANCE_APP_TEMPLATES";
/// The environment variable that names the second data disk.
pub const DATA_DISK: &str = "AGENTRUN_ACCEPTANCE_DATA_DISK";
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
    /// The kit `AGENTRUN_ACCEPTANCE_APP_TEMPLATES` names, if any.
    pub fn from_env() -> Result<Option<Kit>, String> {
        match std::env::var_os(APP_TEMPLATES) {
            Some(dir) => Kit::read(Path::new(&dir)).map(Some),
            None => Ok(None),
        }
    }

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

    /// The lines the node file takes of the kit: its templates' tables for `backend` and the
    /// startup settle table.
    pub fn node_lines(&self, backend: Backend) -> Result<String, String> {
        let tables = match backend {
            Backend::CloudHypervisor => "templates-cloud-hv.toml",
            _ => "templates-firecracker.toml",
        };
        let mut lines = String::new();
        for name in [tables, "settle.toml"] {
            let path = self.dir.join(name);
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            lines.push('\n');
            lines.push_str(&text);
        }
        Ok(lines)
    }
}

/// The bound the image's shell service is given to run a command, in seconds.
const SHELL_TIMEOUT_SECS: u64 = 10;
/// The command a guest's shell service runs to show it is usable, and the line it answers. The
/// answer is computed, so a terminal's echo of the command never reads as its output.
const SHELL_COMMAND: &str = "echo $((6 * 7))";
const SHELL_ANSWER: &str = "42";

/// A failure's class: the status and code of an answer, else what failed, with nothing of the
/// one sandbox in it, so failures of a burst count by class.
pub fn class_of(error: &agentrun_sdk::Error) -> String {
    match error.status() {
        Some(status) => format!("{status} {}", crate::steps::code_of(error)),
        None => error.to_string(),
    }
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
pub async fn call(
    client: &Client,
    target: &mut DataPlaneTarget,
    port: u16,
    method: &str,
    path: &str,
    body: Option<String>,
    deadline: Instant,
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
    match tokio::time::timeout(call_bound(deadline, Instant::now()), exchange).await {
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

/// Every regular file under `roots`.
#[cfg(target_os = "linux")]
fn files_under(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut stack: Vec<PathBuf> = roots.to_vec();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
        }
    }
    files
}

/// Evicts the node's own files from the page cache: only the node's, because the host is shared
/// and its whole cache is not the run's to drop. Answers the files evicted.
#[cfg(target_os = "linux")]
pub fn evict(roots: &[PathBuf]) -> usize {
    let mut evicted = 0;
    for path in files_under(roots) {
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        if rustix::fs::fadvise(&file, 0, None, rustix::fs::Advice::DontNeed).is_ok() {
            evicted += 1;
        }
    }
    evicted
}

/// macOS has no `posix_fadvise`, and the burst runs only on a Linux node: nothing is evicted.
#[cfg(not(target_os = "linux"))]
pub fn evict(_roots: &[PathBuf]) -> usize {
    0
}

/// The runs of a flat image's entry: its image's path and each run's offset and length.
pub fn read_first_runs(entry_dir: &Path, entry: &Value) -> Option<(PathBuf, Vec<(u64, u64)>)> {
    let image = entry_dir.join(entry["image"].as_str()?);
    let runs = entry["read_first"]
        .as_array()?
        .iter()
        .filter_map(|run| Some((run["offset"].as_u64()?, run["len"].as_u64()?)))
        .collect();
    Some((image, runs))
}

/// The flat images of `data_dirs` that hold first reads: each image directory's path and its
/// entry.
pub fn flat_images(data_dirs: &[PathBuf]) -> Vec<(PathBuf, Value)> {
    let mut images = Vec::new();
    for data in data_dirs {
        let Ok(dirs) = std::fs::read_dir(data.join("flat-memory")) else {
            continue;
        };
        for image in dirs.flatten() {
            let dir = image.path();
            let Some(entry) = std::fs::read(dir.join("entry.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            else {
                continue;
            };
            if entry["read_first"]
                .as_array()
                .is_some_and(|runs| !runs.is_empty())
            {
                images.push((dir, entry));
            }
        }
    }
    images
}

/// Reads each flat image's first reads back in: answers the images and the bytes read. No image
/// to warm is a fault: the arm would run cold and say it ran warm. So is an entry whose runs do
/// not parse, an image that does not open, a run read short, and a warming that read no byte,
/// each named.
pub fn read_first(data_dirs: &[PathBuf]) -> Result<(usize, u64), String> {
    let images = flat_images(data_dirs);
    if images.is_empty() {
        return Err("no flat memory image of the templates to warm".to_owned());
    }
    let mut read = 0u64;
    let mut buffer = vec![0u8; 1 << 20];
    for (dir, entry) in &images {
        let (path, runs) = read_first_runs(dir, entry).ok_or_else(|| {
            format!(
                "{}: the entry names no image or first reads it can read",
                dir.display()
            )
        })?;
        let file = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        for (offset, len) in runs {
            let mut left = len;
            let mut at = offset;
            while left > 0 {
                let want = usize::try_from(left.min(buffer.len() as u64)).unwrap_or(buffer.len());
                match file.read_at(&mut buffer[..want], at) {
                    Ok(0) => {
                        return Err(format!(
                            "{}: the first read at {offset} of {len} bytes ends at {at}, past the image's end",
                            path.display()
                        ));
                    }
                    Err(error) => {
                        return Err(format!("{}: reading at {at}: {error}", path.display()));
                    }
                    Ok(got) => {
                        read += got as u64;
                        left -= got as u64;
                        at += got as u64;
                    }
                }
            }
        }
    }
    if read == 0 {
        return Err(format!(
            "the first reads of {} flat images hold no byte",
            images.len()
        ));
    }
    Ok((images.len(), read))
}

/// The buffer the whole arm reads its images with.
const WHOLE_READ: usize = 8 << 20;

/// The extents of `file` that hold data, each `[start, end)`, in order: from each `SEEK_DATA` to
/// the next `SEEK_HOLE`. A filesystem that cannot tell answers the whole file as one extent.
pub fn data_extents(file: &std::fs::File) -> std::io::Result<Vec<(u64, u64)>> {
    use rustix::fs::{SeekFrom, seek};
    use rustix::io::Errno;
    let size = file.metadata()?.len();
    let mut extents = Vec::new();
    let mut at = 0;
    while at < size {
        let start = match seek(file, SeekFrom::Data(at)) {
            Ok(start) => start,
            // No data past `at`.
            Err(errno) if errno == Errno::NXIO => break,
            Err(errno) if at == 0 && (errno == Errno::INVAL || errno == Errno::NOTSUP) => {
                return Ok(vec![(0, size)]);
            }
            Err(errno) => return Err(errno.into()),
        };
        let end = seek(file, SeekFrom::Hole(start))?.min(size);
        if end <= start {
            break;
        }
        extents.push((start, end));
        at = end;
    }
    Ok(extents)
}

/// Reads each flat image whole, every extent it holds data in: answers the images and the bytes
/// read. A hole is left as it is: it reads as zeros from no disk, so warming it would only spend
/// the host's memory. No image to warm is a fault, as for the first reads, and so is an image
/// that does not open, a read that fails and a warming that read no byte, each named.
pub fn read_whole(data_dirs: &[PathBuf]) -> Result<(usize, u64), String> {
    let images = flat_images(data_dirs);
    if images.is_empty() {
        return Err("no flat memory image of the templates to warm".to_owned());
    }
    let mut read = 0u64;
    let mut buffer = vec![0u8; WHOLE_READ];
    for (dir, entry) in &images {
        let path = entry["image"]
            .as_str()
            .map(|image| dir.join(image))
            .ok_or_else(|| format!("{}: the entry names no image", dir.display()))?;
        let file = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let extents =
            data_extents(&file).map_err(|e| format!("{}: its extents: {e}", path.display()))?;
        for (start, end) in extents {
            let mut at = start;
            while at < end {
                let want = usize::try_from((end - at).min(WHOLE_READ as u64)).unwrap_or(WHOLE_READ);
                match file.read_at(&mut buffer[..want], at) {
                    // The image ended under the read: it was cut since its extents were read.
                    Ok(0) => break,
                    Ok(got) => {
                        read += got as u64;
                        at += got as u64;
                    }
                    Err(error) => {
                        return Err(format!("{}: reading at {at}: {error}", path.display()));
                    }
                }
            }
        }
    }
    if read == 0 {
        return Err(format!(
            "the {} flat images hold no byte of data",
            images.len()
        ));
    }
    Ok((images.len(), read))
}

/// The value of `key` in a `/proc` text of `Key:   value kB` lines, in KiB.
pub fn kib_of(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        line.strip_prefix(key)?
            .strip_prefix(':')?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

/// The parts of a cgroup's memory, in bytes, from its `memory.stat`: its anonymous memory, its
/// page cache (shared memory included, as the kernel counts it), its shared memory, and its
/// kernel memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryParts {
    pub anon: u64,
    pub file: u64,
    pub shmem: u64,
    pub kernel: u64,
}

impl MemoryParts {
    /// Adds `other`'s parts to these.
    pub fn add(&mut self, other: &MemoryParts) {
        self.anon += other.anon;
        self.file += other.file;
        self.shmem += other.shmem;
        self.kernel += other.kernel;
    }
}

/// The parts of a `memory.stat`: its `kernel` where the kernel names a total, else the sum of its
/// kernel stacks, page tables, slab, per-CPU, socket and vmalloc memory.
pub fn memory_parts(stat: &str) -> MemoryParts {
    let value = |key: &str| -> Option<u64> {
        stat.lines().find_map(|line| {
            let (name, value) = line.split_once(' ')?;
            if name != key {
                return None;
            }
            value.trim().parse().ok()
        })
    };
    let kernel = value("kernel").unwrap_or_else(|| {
        [
            "kernel_stack",
            "pagetables",
            "slab",
            "percpu",
            "sock",
            "vmalloc",
        ]
        .into_iter()
        .filter_map(value)
        .sum()
    });
    MemoryParts {
        anon: value("anon").unwrap_or(0),
        file: value("file").unwrap_or(0),
        shmem: value("shmem").unwrap_or(0),
        kernel,
    }
}

/// The idle window after a burst, before the marks are read.
pub const IDLE_WINDOW: Duration = Duration::from_secs(120);

/// The arm's own check of what it reads: the shell service's answer, with the terminal's echo
/// and control sequences around the computed line or without them, and the bound of a call.
pub fn self_check() -> Result<(), String> {
    let answer = |output: &str, exit_code: i64| {
        json!({"success": true, "data": {"output": output, "exit_code": exit_code}}).to_string()
    };
    let passes = [
        ("the bare line", answer("42\n", 0)),
        (
            "the command's echo beside the line, CRLF",
            answer("echo $((6 * 7))\r\n42\r\n", 0),
        ),
        (
            "the line wrapped in CSI sequences",
            answer("\u{1b}[?2004l\u{1b}[0m42\u{1b}[K\r\n", 0),
        ),
        (
            "an OSC title ended by BEL",
            answer("\u{1b}]0;user@guest: ~\u{7}42\r\n", 0),
        ),
        (
            "an OSC title ended by ESC \\",
            answer("\u{1b}]0;user@guest: ~\u{1b}\\42\r\n", 0),
        ),
        (
            "an OSC title ended by the 8-bit terminator",
            answer("\u{1b}]0;user@guest: ~\u{9c}42\r\n", 0),
        ),
        (
            "a completed status that names no exit code",
            json!({"data": {"stdout": "42\n", "status": "completed"}}).to_string(),
        ),
    ];
    for (what, body) in passes {
        shell_answered(body.as_bytes())
            .map_err(|error| format!("the shell answer check refuses {what}: {error}"))?;
    }
    let refusals = [
        ("only the command's echo", answer("echo $((6 * 7))\r\n", 0)),
        ("the answer as part of a longer number", answer("420\n", 0)),
        ("an OSC title left open", answer("\u{1b}]0;42\r\n", 0)),
        ("an exit code of 1", answer("42\n", 1)),
        (
            "success false",
            json!({"success": false, "data": {"output": "42\n", "exit_code": 0}}).to_string(),
        ),
        ("no JSON", "42\n".to_owned()),
    ];
    for (what, body) in refusals {
        if shell_answered(body.as_bytes()).is_ok() {
            return Err(format!("the shell answer check passes {what}"));
        }
    }
    let now = Instant::now();
    let bounds = [
        (now + Duration::from_secs(300), CALL),
        (now + Duration::from_secs(2), Duration::from_secs(2)),
        (now, Duration::from_millis(1)),
    ];
    for (deadline, bound) in bounds {
        let got = call_bound(deadline, now);
        if got != bound {
            return Err(format!(
                "a call {} ms before its step's end is bounded by {} ms, not {} ms",
                deadline.saturating_duration_since(now).as_millis(),
                got.as_millis(),
                bound.as_millis()
            ));
        }
    }
    Ok(())
}
