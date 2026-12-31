//! The qcow2 image that a guest's disk is prepared from: its parts joined and checked, and the
//! image checked before anything else opens it.
//!
//! The image comes from outside. A qcow2 header can name a backing file, a data file and a
//! secret, all of which a program that opens the image would open too, so the header is read
//! here first and an image that names one of them is refused.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use agentrun_identity::ObjectDigest;
use sha2::{Digest as _, Sha256};
use snafu::ResultExt;

use crate::error::{InvalidSnafu, IoSnafu, MismatchSnafu, Result, invalid};

const WHAT: &str = "a qcow2 image";
const MAX_PARTS: usize = 4_096;
const MAX_CHECKSUM_BYTES: u64 = 1 << 20;
const COPY_BYTES: usize = 1 << 20;
/// What `qemu-img check` may print, and how long it may run.
const CHECK_OUTPUT_BYTES: u64 = 64 << 10;
const CHECK_TIME: Duration = Duration::from_secs(300);
/// The header of version 2, and of version 3 with its features and its own length.
const HEADER_V2: usize = 72;
const HEADER_V3: usize = 104;

/// Parses a SHA-256 of 64 hex digits, as `sha256sum` prints it.
pub fn digest(option: &'static str, text: &str) -> Result<ObjectDigest> {
    ObjectDigest::parse(&format!("sha256:{text}"))
        .map_err(|error| crate::cli::invalid_text(option, &error))
}

/// Joins `parts`, in their order, into a new read-only image at `out`: each part has the SHA-256
/// that the list at `checksums` states for its name, the whole has `expected`, the header names
/// no other file, and `qemu_img` finds the image's tables whole. What is there at `out` stays,
/// and nothing appears there before every check passed.
pub fn import(
    parts: &[PathBuf],
    checksums: &Path,
    expected: ObjectDigest,
    out: &Path,
    qemu_img: &Path,
) -> Result<()> {
    if !(1..=MAX_PARTS).contains(&parts.len()) {
        return invalid(WHAT, format!("{} parts, not 1 to {MAX_PARTS}", parts.len()));
    }
    let sums = read_checksums(checksums)?;
    let mut names = BTreeSet::new();
    for part in parts {
        let name = part_name(part)?;
        if !names.insert(name) {
            return invalid(WHAT, format!("the part `{name}` is named twice"));
        }
        if !sums.contains_key(name) {
            return invalid(WHAT, format!("the part `{name}` has no checksum"));
        }
    }
    if let Some(unused) = sums.keys().find(|name| !names.contains(name.as_str())) {
        return invalid(
            WHAT,
            format!("the part `{unused}` of the checksums is missing"),
        );
    }
    if out.symlink_metadata().is_ok() {
        return invalid(WHAT, format!("`{}` is there already", out.display()));
    }
    let staged = Staged::beside(out)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&staged.path)
        .context(IoSnafu {
            action: "create",
            path: &staged.path,
        })?;
    let mut whole = Sha256::new();
    let mut buffer = vec![0; COPY_BYTES];
    for part in parts {
        let name = part_name(part)?;
        let mut sum = Sha256::new();
        // The bytes that are hashed are the bytes that are written: a part that changes while it
        // is read does not pass.
        each_piece(regular_file(part)?, part, &mut buffer, |piece| {
            sum.update(piece);
            whole.update(piece);
            file.write_all(piece).context(IoSnafu {
                action: "write",
                path: &staged.path,
            })
        })?;
        same_digest(&format!("the part `{name}`"), sum, sums[name])?;
    }
    same_digest("the joined image", whole, expected)?;
    file.rewind().context(IoSnafu {
        action: "read",
        path: &staged.path,
    })?;
    check_header(&mut file, &staged.path)?;
    drop(file);
    check_tables(&staged.path, qemu_img, CHECK_TIME)?;
    seal(&staged.path)?;
    // A link and not a rename: a rename would replace what appeared at `out` meanwhile.
    fs::hard_link(&staged.path, out).context(IoSnafu {
        action: "name the image",
        path: out,
    })
}

/// The checks of [`import`] on the image at `path`, which must be read-only.
pub fn verify(path: &Path, expected: ObjectDigest, qemu_img: &Path) -> Result<()> {
    let mut file = regular_file(path)?;
    let is_sealed = file
        .metadata()
        .context(IoSnafu {
            action: "stat",
            path,
        })?
        .permissions()
        .readonly();
    if !is_sealed {
        return invalid(WHAT, "a file that is writable may change after its check");
    }
    check_header(&mut file, path)?;
    file.rewind().context(IoSnafu {
        action: "read",
        path,
    })?;
    let mut whole = Sha256::new();
    each_piece(file, path, &mut vec![0; COPY_BYTES], |piece| {
        whole.update(piece);
        Ok(())
    })?;
    same_digest("the image", whole, expected)?;
    check_tables(path, qemu_img, CHECK_TIME)
}

/// An image while it is written: removed when this ends, whatever came of it.
struct Staged {
    path: PathBuf,
}

impl Staged {
    fn beside(out: &Path) -> Result<Staged> {
        let Some(name) = out.file_name() else {
            return invalid(WHAT, format!("`{}` names no file", out.display()));
        };
        let mut staged = std::ffi::OsString::from(".");
        staged.push(name);
        staged.push(format!(".{}.partial", std::process::id()));
        Ok(Staged {
            path: out.with_file_name(staged),
        })
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn seal(path: &Path) -> Result<()> {
    let mut permissions = fs::metadata(path)
        .context(IoSnafu {
            action: "stat",
            path,
        })?
        .permissions();
    permissions.set_readonly(true);
    fs::set_permissions(path, permissions).context(IoSnafu {
        action: "make read-only",
        path,
    })
}

fn each_piece(
    mut file: File,
    path: &Path,
    buffer: &mut [u8],
    mut take: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    loop {
        match file.read(buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => take(&buffer[..count])?,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => {
                return Err(error).context(IoSnafu {
                    action: "read",
                    path,
                });
            }
        }
    }
}

fn same_digest(what: &str, sum: Sha256, expected: ObjectDigest) -> Result<()> {
    let actual = ObjectDigest::from_bytes(sum.finalize().into());
    if actual == expected {
        return Ok(());
    }
    MismatchSnafu {
        what: what.to_owned(),
        expected: expected.to_string(),
        actual: actual.to_string(),
    }
    .fail()
}

fn regular_file(path: &Path) -> Result<File> {
    // Looked at before it is opened: to open a pipe or a device is to act on it.
    let is_file = path
        .symlink_metadata()
        .context(IoSnafu {
            action: "stat",
            path,
        })?
        .is_file();
    if !is_file {
        return invalid(WHAT, format!("`{}` is no regular file", path.display()));
    }
    File::open(path).context(IoSnafu {
        action: "open",
        path,
    })
}

fn part_name(path: &Path) -> Result<&str> {
    match path.file_name().and_then(|name| name.to_str()) {
        Some(name) => Ok(name),
        None => invalid(WHAT, format!("`{}` names no part", path.display())),
    }
}

/// The digests of a `sha256sum` list, by the parts' names.
fn read_checksums(path: &Path) -> Result<BTreeMap<String, ObjectDigest>> {
    let mut text = String::new();
    regular_file(path)?
        .take(MAX_CHECKSUM_BYTES + 1)
        .read_to_string(&mut text)
        .context(IoSnafu {
            action: "read",
            path,
        })?;
    if text.len() as u64 > MAX_CHECKSUM_BYTES {
        return invalid(WHAT, "a list of checksums past 1 MiB");
    }
    let mut sums = BTreeMap::new();
    for line in text.lines() {
        let (Some(sum), Some("  " | " *"), Some(name)) =
            (line.get(..64), line.get(64..66), line.get(66..))
        else {
            return invalid(WHAT, format!("`{line}` is no line of sha256sum"));
        };
        let is_plain = !name.is_empty()
            && name != "."
            && name != ".."
            && !name.contains(['/', '\\'])
            && !name.chars().any(char::is_control);
        if !is_plain {
            return invalid(
                WHAT,
                format!("the checksum of `{name}`, which is no file's name"),
            );
        }
        if sums
            .insert(name.to_owned(), digest("--checksums", sum)?)
            .is_some()
        {
            return invalid(WHAT, format!("two checksums of `{name}`"));
        }
    }
    Ok(sums)
}

/// Refuses an image whose header names another file, a secret or a feature that a reader must
/// know, or that was left dirty or broken.
fn check_header(file: &mut File, path: &Path) -> Result<()> {
    let mut header = Vec::with_capacity(HEADER_V3);
    Read::by_ref(file)
        .take(HEADER_V3 as u64)
        .read_to_end(&mut header)
        .context(IoSnafu {
            action: "read",
            path,
        })?;
    if header.len() < HEADER_V2 || &header[..4] != b"QFI\xfb" {
        return invalid(WHAT, "the file is no qcow2 image");
    }
    let word = |at: usize| {
        u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]])
    };
    let (version, cluster_bits) = (word(4), word(20));
    if !matches!(version, 2 | 3) || !(9..=21).contains(&cluster_bits) {
        return invalid(
            WHAT,
            format!("version {version} with clusters of 2^{cluster_bits} bytes"),
        );
    }
    if header[8..20].iter().any(|byte| *byte != 0) {
        return invalid(WHAT, "it names a backing file");
    }
    if word(32) != 0 {
        return invalid(WHAT, "it is encrypted");
    }
    if version == 2 {
        return Ok(());
    }
    if header.len() < HEADER_V3 {
        return invalid(WHAT, "its header is cut short");
    }
    if header[72..80].iter().any(|byte| *byte != 0) {
        return invalid(
            WHAT,
            "it needs a feature: a data file of its own, or a repair after an unclean end",
        );
    }
    if !(HEADER_V3 as u32..=1 << cluster_bits).contains(&word(100)) {
        return invalid(WHAT, format!("a header of {} bytes", word(100)));
    }
    Ok(())
}

/// The checking program: ended, if it still runs, when this ends.
struct Checker(Child);

impl Drop for Checker {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Runs `qemu_img check` over the image at `path`, for at most `time`.
fn check_tables(path: &Path, qemu_img: &Path, time: Duration) -> Result<()> {
    let run = |error: std::io::Error| {
        InvalidSnafu {
            what: WHAT,
            detail: format!("cannot run `{} check`: {error}", qemu_img.display()),
        }
        .build()
    };
    let until = Instant::now() + time;
    let (output, sink) = std::io::pipe().map_err(run)?;
    let mut checker = Checker(
        Command::new(qemu_img)
            .args(["check", "-f", "qcow2", "--output=json"])
            .arg(path)
            .stdin(Stdio::null())
            .stdout(sink.try_clone().map_err(run)?)
            .stderr(sink)
            .spawn()
            .map_err(run)?,
    );
    let (send, receive) = mpsc::channel();
    // Ends with the checker: its pipe closes then, or it has read as much as is kept.
    std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = output.take(CHECK_OUTPUT_BYTES + 1).read_to_end(&mut text);
        let _ = send.send(text);
    });
    let late = || invalid(WHAT, format!("its check did not end within {time:?}"));
    let Ok(text) = receive.recv_timeout(time) else {
        return late();
    };
    if text.len() as u64 > CHECK_OUTPUT_BYTES {
        return invalid(WHAT, "its check printed more than 64 KiB");
    }
    let status = loop {
        match checker.0.try_wait().map_err(run)? {
            Some(status) => break status,
            None if Instant::now() >= until => return late(),
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    if status.success() {
        return Ok(());
    }
    invalid(
        WHAT,
        format!(
            "its check ended with {status}: {}",
            String::from_utf8_lossy(&text).trim()
        ),
    )
}

#[cfg(test)]
#[path = "qcow2.test.rs"]
mod tests;
