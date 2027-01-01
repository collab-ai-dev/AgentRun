//! The application arm of the burst beside what the library asks a guest: the kit's lines of the
//! node's file, the page cache the node's files start each burst with, and the parts of a cgroup's
//! memory a guest's cost is split by.

use std::os::unix::fs::FileExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use agentrun_bench::density::guest::{
    AppTemplate, Kit, class_of, parse_facts, parse_mark, read_mark, write_mark,
};
pub use agentrun_bench::density::sample::{MemoryParts, memory_parts};
use serde_json::Value;

use crate::real::Backend;

/// The environment variable that names the kit's application templates.
pub const APP_TEMPLATES: &str = "AGENTRUN_ACCEPTANCE_APP_TEMPLATES";
/// The environment variable that names the second data disk.
pub const DATA_DISK: &str = "AGENTRUN_ACCEPTANCE_DATA_DISK";

/// The kit [`APP_TEMPLATES`] names, if any.
pub fn kit_from_env() -> Result<Option<Kit>, String> {
    match std::env::var_os(APP_TEMPLATES) {
        Some(dir) => Kit::read(Path::new(&dir)).map(Some),
        None => Ok(None),
    }
}

/// The lines the node file takes of the kit: its templates' tables for `backend` and the
/// startup settle table.
pub fn node_lines(kit: &Kit, backend: Backend) -> Result<String, String> {
    let tables = match backend {
        Backend::CloudHypervisor => "templates-cloud-hv.toml",
        _ => "templates-firecracker.toml",
    };
    let mut lines = String::new();
    for name in [tables, "settle.toml"] {
        let path = kit.dir.join(name);
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        lines.push('\n');
        lines.push_str(&text);
    }
    Ok(lines)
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

/// The idle window after a burst, before the marks are read.
pub const IDLE_WINDOW: Duration = Duration::from_secs(120);
