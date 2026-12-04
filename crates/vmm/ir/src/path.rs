//! A node-local path the VM description names.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Result, VmmIrError, invalid};

/// The longest host path, in bytes: the kernel's `PATH_MAX` less its NUL.
pub const MAX_HOST_PATH_BYTES: usize = 4095;

/// An absolute, normal host path: it starts with `/`, has no empty, `.` or `..` component, no
/// trailing `/`, no NUL, and at most [`MAX_HOST_PATH_BYTES`] bytes. A host path never enters a
/// checkpoint's compatibility.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct HostPath(String);

impl HostPath {
    /// Checks `text` as a host path.
    pub fn new(text: impl Into<String>) -> Result<Self> {
        let text = text.into();
        if text.len() > MAX_HOST_PATH_BYTES {
            return invalid("a host path", "longer than 4,095 bytes");
        }
        if text.as_bytes().contains(&0) {
            return invalid("a host path", "it holds a NUL");
        }
        let Some(rest) = text.strip_prefix('/') else {
            return invalid("a host path", "not absolute");
        };
        if rest.is_empty() {
            return invalid("a host path", "the root directory names no file");
        }
        if rest
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return invalid("a host path", "an empty, `.` or `..` component");
        }
        Ok(HostPath(text))
    }

    /// Checks a path of the platform as a host path.
    pub fn from_path(path: &Path) -> Result<Self> {
        match path.to_str() {
            Some(text) => HostPath::new(text),
            None => invalid("a host path", "not UTF-8"),
        }
    }

    /// The path's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The path.
    pub fn as_path(&self) -> &Path {
        Path::new(&self.0)
    }

    /// The path of `name` under this one; `name` is one or more normal components.
    pub fn join(&self, name: &str) -> Result<Self> {
        HostPath::new(format!("{}/{name}", self.0))
    }
}

impl AsRef<Path> for HostPath {
    fn as_ref(&self) -> &Path {
        self.as_path()
    }
}

impl fmt::Display for HostPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for HostPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HostPath({})", self.0)
    }
}

impl TryFrom<String> for HostPath {
    type Error = VmmIrError;

    fn try_from(text: String) -> Result<Self> {
        HostPath::new(text)
    }
}

impl From<HostPath> for String {
    fn from(path: HostPath) -> Self {
        path.0
    }
}

#[cfg(test)]
#[path = "path.test.rs"]
mod tests;
