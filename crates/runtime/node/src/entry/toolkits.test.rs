#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agentrun_error::BoxError;
use agentrun_identity::TenantId;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};

use super::{ToolkitImageRef, held_images, hold_image};
use crate::subsystems::{RemoteFile, RemoteStore};

/// An origin of one object, which counts its fetches and may serve other bytes.
struct Origin {
    bytes: Vec<u8>,
    fetches: Mutex<u32>,
}

impl RemoteStore for Origin {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
    ) -> Result<u64, BoxError> {
        *self.fetches.lock() += 1;
        std::fs::write(into.join(&files[0].name), &self.bytes).unwrap();
        Ok(self.bytes.len() as u64)
    }
}

fn image_of(bytes: &[u8]) -> ToolkitImageRef {
    ToolkitImageRef {
        digest: format!("sha256:{:x}", Sha256::digest(bytes)),
        size_bytes: bytes.len() as u64,
    }
}

#[test]
fn an_image_is_fetched_once_checked_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin {
        bytes: vec![5u8; 8192],
        fetches: Mutex::new(0),
    };
    let image = image_of(&origin.bytes);
    let path = hold_image(&origin, dir.path(), &image, u64::MAX).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), origin.bytes);
    // Held: no second fetch.
    hold_image(&origin, dir.path(), &image, u64::MAX).unwrap();
    assert_eq!(*origin.fetches.lock(), 1);
    assert_eq!(held_images(dir.path()), vec![image]);
}

#[test]
fn bytes_that_are_not_the_digest_are_never_kept() {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin {
        bytes: b"other bytes".to_vec(),
        fetches: Mutex::new(0),
    };
    let image = image_of(b"the image");
    assert!(hold_image(&origin, dir.path(), &image, u64::MAX).is_err());
    assert!(held_images(dir.path()).is_empty());
    // No partial file stays.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    let bad = ToolkitImageRef {
        digest: "sha256:zz".to_owned(),
        size_bytes: 1,
    };
    assert!(hold_image(&origin, dir.path(), &bad, u64::MAX).is_err());
}
