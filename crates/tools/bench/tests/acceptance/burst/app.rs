//! The application arm of the burst: the kit's twenty application templates, the gateway's ping
//! through the node's ingress, the business service's id, each guest's own mark, and the page
//! cache the node's files start each burst with.

use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_sdk::{Client, SandboxId};
use serde_json::Value;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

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

/// An HTTP/1.0 GET of `path` on guest port `port` of `id`, through the node's ingress: the
/// status and the body.
pub async fn guest_get(
    client: &Client,
    id: &SandboxId,
    port: u16,
    path: &str,
) -> Result<(u16, String), String> {
    let mut target = client
        .data_plane(id)
        .await
        .map_err(|e| format!("{id}: the data plane: {e}"))?;
    let mut stream = client
        .connect_port(&mut target, port)
        .await
        .map_err(|e| format!("{id}: port {port}: {e}"))?;
    stream
        .write_all(format!("GET {path} HTTP/1.0\r\nHost: guest\r\n\r\n").as_bytes())
        .await
        .map_err(|e| format!("{id}: send: {e}"))?;
    let mut answer = Vec::new();
    stream
        .read_to_end(&mut answer)
        .await
        .map_err(|e| format!("{id}: read: {e}"))?;
    let text = String::from_utf8_lossy(&answer).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("{id}: port {port} answered no status: {head:?}"))?;
    Ok((status, body.to_owned()))
}

/// Whether the gateway answers its ping.
pub async fn ready(client: &Client, id: &SandboxId, gateway_port: u16) -> bool {
    matches!(
        guest_get(client, id, gateway_port, "/v1/ping").await,
        Ok((200, _))
    )
}

/// The id the business service answers.
pub async fn business_id(
    client: &Client,
    id: &SandboxId,
    business_port: u16,
) -> Result<String, String> {
    let (status, body) = guest_get(client, id, business_port, "/").await?;
    if status != 200 {
        return Err(format!("{id}: the business service answered {status}"));
    }
    Ok(body.trim().to_owned())
}

/// The command that writes a guest's own mark.
pub fn write_mark(mark: u64) -> Vec<String> {
    vec![
        "sh".to_owned(),
        "-c".to_owned(),
        format!("echo {mark} > {MARK}"),
    ]
}

/// The command that reads a guest's mark back with two numbers of the guest's own: its first
/// process's start time and its uptime in seconds.
pub fn read_mark() -> Vec<String> {
    vec![
        "sh".to_owned(),
        "-c".to_owned(),
        format!("cat {MARK}; cut -d' ' -f22 /proc/1/stat; cut -d. -f1 /proc/uptime"),
    ]
}

/// The three numbers of a mark read: exactly three non-empty lines of digits, or none.
pub fn parse_mark(text: &str) -> Option<[u64; 3]> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if lines.len() != 3 {
        return None;
    }
    let mut numbers = [0u64; 3];
    for (slot, line) in numbers.iter_mut().zip(lines) {
        *slot = line.parse().ok()?;
    }
    Some(numbers)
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

/// Reads each flat image's first reads back in: answers the bytes read.
pub fn read_first(data_dirs: &[PathBuf]) -> u64 {
    let mut read = 0u64;
    for data in data_dirs {
        let Ok(images) = std::fs::read_dir(data.join("flat-memory")) else {
            continue;
        };
        for image in images.flatten() {
            let dir = image.path();
            let Some(entry) = std::fs::read(dir.join("entry.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            else {
                continue;
            };
            let Some((path, runs)) = read_first_runs(&dir, &entry) else {
                continue;
            };
            let Ok(file) = std::fs::File::open(&path) else {
                continue;
            };
            let mut buffer = vec![0u8; 1 << 20];
            for (offset, len) in runs {
                let mut left = len;
                let mut at = offset;
                while left > 0 {
                    let want =
                        usize::try_from(left.min(buffer.len() as u64)).unwrap_or(buffer.len());
                    match file.read_at(&mut buffer[..want], at) {
                        Ok(0) | Err(_) => break,
                        Ok(got) => {
                            read += got as u64;
                            left -= got as u64;
                            at += got as u64;
                        }
                    }
                }
            }
        }
    }
    read
}

/// The idle window after a burst, before the marks are read.
pub const IDLE_WINDOW: Duration = Duration::from_secs(120);
