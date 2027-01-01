//! The sandbox's environment file, `/run/agentrun/environment.env`: the default environment the
//! agent publishes for launchers outside it, and its reader.
//!
//! The grammar: the line `# agentrun-environment-v1`, then `# epoch=<32 lowercase hex>` and
//! `# revision=<u64>`, then one `NAME="value"` line per entry, sorted by name. A name is 1 to 256
//! bytes of ASCII letters, digits and `_`, not starting with a digit. In a value, backslash,
//! double quote, dollar and backtick are escaped with a backslash, and a newline stays literal, so
//! a trusted file can also be sourced by a POSIX shell with `set -a`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The file's path.
pub use agentrun_guest_wire::boot::ENVIRONMENT_FILE;

/// The file's first line.
pub const HEADER: &str = "# agentrun-environment-v1";
/// The most entries.
pub const MAX_ENTRIES: usize = 128;
/// The longest name, in bytes.
pub const MAX_NAME_BYTES: usize = 256;
/// The longest value, in bytes.
pub const MAX_VALUE_BYTES: usize = 32_768;
/// The most bytes of names and values together.
pub const MAX_TOTAL_BYTES: usize = 131_072;
/// The largest file a reader parses: every byte escaped, the quotes and the header.
pub const MAX_FILE_BYTES: usize = 2 * MAX_TOTAL_BYTES + MAX_ENTRIES * 4 + 256;
/// Names no file holds: the node's own.
pub use agentrun_agent_core::RESERVED_ENV_PREFIX as RESERVED_PREFIX;

/// A published environment: its epoch, its revision and its entries by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnvFile {
    /// 32 lowercase hex digits.
    pub epoch: String,
    pub revision: u64,
    pub entries: BTreeMap<String, String>,
}

/// Whether `name` is an environment name the file may hold.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !name.as_bytes()[0].is_ascii_digit()
        && !name.starts_with(RESERVED_PREFIX)
}

fn valid_epoch(epoch: &str) -> bool {
    epoch.len() == 32
        && epoch
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl EnvFile {
    /// An empty environment under `epoch`, at revision 0.
    pub fn empty(epoch: String) -> EnvFile {
        EnvFile {
            epoch,
            revision: 0,
            entries: BTreeMap::new(),
        }
    }

    /// Checks the bounds and the names.
    pub fn check(&self) -> Result<(), String> {
        if !valid_epoch(&self.epoch) {
            return Err("the epoch is not 32 lowercase hex digits".to_string());
        }
        if self.entries.len() > MAX_ENTRIES {
            return Err(format!("more than {MAX_ENTRIES} entries"));
        }
        let mut total = 0usize;
        for (name, value) in &self.entries {
            if !valid_name(name) {
                return Err(format!("the name `{name}` is refused"));
            }
            if value.len() > MAX_VALUE_BYTES {
                return Err(format!(
                    "the value of `{name}` is above {MAX_VALUE_BYTES} bytes"
                ));
            }
            if value.contains('\0') {
                return Err(format!("the value of `{name}` holds a NUL"));
            }
            total += name.len() + value.len();
        }
        if total > MAX_TOTAL_BYTES {
            return Err(format!("above {MAX_TOTAL_BYTES} bytes in all"));
        }
        Ok(())
    }

    /// The file's text.
    pub fn render(&self) -> Result<String, String> {
        self.check()?;
        let mut out = format!(
            "{HEADER}\n# epoch={}\n# revision={}\n",
            self.epoch, self.revision
        );
        for (name, value) in &self.entries {
            let _ = write!(out, "{name}=\"");
            for c in value.chars() {
                if matches!(c, '\\' | '"' | '$' | '`') {
                    out.push('\\');
                }
                out.push(c);
            }
            out.push_str("\"\n");
        }
        Ok(out)
    }

    /// Reads a file's text, refusing anything the grammar or the bounds do not admit.
    pub fn parse(text: &str) -> Result<EnvFile, String> {
        if text.len() > MAX_FILE_BYTES {
            return Err(format!("the file is above {MAX_FILE_BYTES} bytes"));
        }
        let mut rest = text;
        let mut header_line = |want: &str| -> Result<String, String> {
            let (line, after) = rest
                .split_once('\n')
                .ok_or_else(|| format!("the file ends before `{want}`"))?;
            rest = after;
            line.strip_prefix(want)
                .map(str::to_string)
                .ok_or_else(|| format!("`{line}` is not `{want}...`"))
        };
        if !header_line(HEADER)?.is_empty() {
            return Err("the header is not exactly the version line".to_string());
        }
        let epoch = header_line("# epoch=")?;
        if !valid_epoch(&epoch) {
            return Err("the epoch is not 32 lowercase hex digits".to_string());
        }
        let revision_text = header_line("# revision=")?;
        let revision = (!revision_text.is_empty()
            && revision_text.bytes().all(|b| b.is_ascii_digit())
            && (revision_text == "0" || !revision_text.starts_with('0')))
        .then(|| revision_text.parse::<u64>().ok())
        .flatten()
        .ok_or("the revision is not a u64")?;

        let mut entries = BTreeMap::new();
        let mut last: Option<String> = None;
        while !rest.is_empty() {
            let (name, after) = rest
                .split_once("=\"")
                .ok_or("an entry is not NAME=\"value\"")?;
            if name.contains('\n') || !valid_name(name) {
                return Err(format!("the name `{}` is refused", name.escape_debug()));
            }
            if last.as_deref().is_some_and(|last| last >= name) {
                return Err(format!("`{name}` is out of order or repeated"));
            }
            let mut value = String::new();
            let mut chars = after.char_indices();
            let end = loop {
                let Some((index, c)) = chars.next() else {
                    return Err(format!("the value of `{name}` is not closed"));
                };
                match c {
                    '\\' => match chars.next() {
                        Some((_, escaped @ ('\\' | '"' | '$' | '`'))) => value.push(escaped),
                        _ => return Err(format!("the value of `{name}` has a stray backslash")),
                    },
                    '"' => break index,
                    '$' | '`' => {
                        return Err(format!("the value of `{name}` has an unescaped `{c}`"));
                    }
                    '\0' => return Err(format!("the value of `{name}` holds a NUL")),
                    other => value.push(other),
                }
            };
            rest = after[end + 1..]
                .strip_prefix('\n')
                .ok_or_else(|| format!("the entry `{name}` does not end its line"))?;
            last = Some(name.to_string());
            entries.insert(name.to_string(), value);
        }
        let file = EnvFile {
            epoch,
            revision,
            entries,
        };
        file.check()?;
        Ok(file)
    }
}

/// Publishes `file` at `path`: the directory 0700 and the guest's root's where it is made here, the
/// file 0600 and of the directory's owner (the tenant's root, in a tree that has one of its own),
/// written beside its name and renamed over it, with no sync.
pub fn publish(path: &std::path::Path, file: &EnvFile) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt, fchown};

    let text = file
        .render()
        .map_err(|reason| std::io::Error::new(std::io::ErrorKind::InvalidInput, reason))?;
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "no directory"))?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    let staged = dir.join(".environment.env.new");
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&staged)?;
    out.write_all(text.as_bytes())?;
    let (owner, ours) = (std::fs::metadata(dir)?, out.metadata()?);
    if (owner.uid(), owner.gid()) != (ours.uid(), ours.gid()) {
        fchown(&out, Some(owner.uid()), Some(owner.gid()))?;
    }
    drop(out);
    std::fs::rename(&staged, path)
}

#[cfg(test)]
#[path = "env_file.test.rs"]
mod tests;
