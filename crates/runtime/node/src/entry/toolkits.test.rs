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

/// An origin that reads an object only at the key of a physical copy, as a durable origin
/// does, and keeps what each fetch named.
struct CopyOrigin {
    bytes: Vec<u8>,
    asked: Mutex<Vec<String>>,
}

impl RemoteStore for CopyOrigin {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
    ) -> Result<u64, BoxError> {
        let named = &files[0].digest;
        self.asked.lock().push(named.clone());
        if !named.starts_with("objects/") {
            return Err(BoxError::new(crate::error::EngineError::RemoteRefused {
                what: "a fetch".to_owned(),
                reason: format!("{named} has no known copy on the origin"),
                retryable: true,
                location: snafu::location!(),
            }));
        }
        std::fs::write(into.join(&files[0].name), &self.bytes).unwrap();
        Ok(self.bytes.len() as u64)
    }
}

const COPY: &str = "0195f2a07c3e7b21a4d6e8f001122334";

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
        copy: None,
    }
}

#[test]
fn an_image_another_node_built_is_fetched_at_the_key_of_its_copy() {
    let dir = tempfile::tempdir().unwrap();
    let origin = CopyOrigin {
        bytes: vec![7u8; 4096],
        asked: Mutex::new(Vec::new()),
    };
    // With no copy the origin cannot be read: the fetch names the digest alone and fails.
    let bare = image_of(&origin.bytes);
    assert_eq!(bare.fetch_name().unwrap(), bare.digest);
    let error = hold_image(&origin, dir.path(), &bare, u64::MAX).unwrap_err();
    assert!(error.to_string().contains("no known copy"), "{error}");
    assert!(held_images(dir.path()).is_empty());
    // With the copy its record names, the fetch names the copy's key and the image is held.
    let image = ToolkitImageRef {
        copy: Some(COPY.to_owned()),
        ..bare.clone()
    };
    let key = format!("objects/{}.{COPY}", image.digest);
    assert_eq!(image.fetch_name().unwrap(), key);
    let path = hold_image(&origin, dir.path(), &image, u64::MAX).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), origin.bytes);
    assert_eq!(*origin.asked.lock(), vec![bare.digest.clone(), key]);
    // What is held is named by its digest: it answers a hold that names no copy.
    assert_eq!(held_images(dir.path()), vec![bare.clone()]);
    hold_image(&origin, dir.path(), &bare, u64::MAX).unwrap();
    assert_eq!(origin.asked.lock().len(), 2);
}

#[test]
fn a_copy_that_is_no_copy_id_refuses_the_image() {
    let dir = tempfile::tempdir().unwrap();
    let origin = CopyOrigin {
        bytes: vec![7u8; 64],
        asked: Mutex::new(Vec::new()),
    };
    for copy in [
        "",
        "../roots/x",
        "0195F2A07C3E7B21A4D6E8F001122334",
        &COPY[..31],
    ] {
        let image = ToolkitImageRef {
            copy: Some(copy.to_owned()),
            ..image_of(&origin.bytes)
        };
        assert!(matches!(
            hold_image(&origin, dir.path(), &image, u64::MAX),
            Err(crate::error::EngineError::InvalidRequest { .. })
        ));
    }
    assert!(origin.asked.lock().is_empty());
}

#[test]
fn a_start_s_images_name_the_copy_a_mount_or_an_export_carries() {
    use super::{ToolkitMode, ToolkitMount, ToolkitStart};
    let digest = image_of(b"one image").digest;
    let other = image_of(b"another image").digest;
    let mount = |toolkit: &str, digest: &str, copy: Option<&str>, index| ToolkitMount {
        toolkit: toolkit.to_owned(),
        digest: digest.to_owned(),
        size_bytes: 9,
        copy: copy.map(str::to_owned),
        path: format!("/opt/{toolkit}"),
        mode: ToolkitMode::Ro,
        index,
    };
    let start = ToolkitStart {
        mounts: vec![
            mount("a", &digest, None, 0),
            mount("b", &other, Some(COPY), 1),
        ],
        export_path: Some("/exports".to_owned()),
        exports: vec![crate::entry::reads::ExportEntry {
            toolkit: "c".to_owned(),
            name: "c".to_owned(),
            digest: digest.clone(),
            size_bytes: 9,
            copy: Some(COPY.to_owned()),
            index: 2,
        }],
    };
    // One image per digest, at the copy any entry of it names.
    let images = start.images();
    assert_eq!(images.len(), 2);
    assert_eq!(images[0].digest, digest);
    assert_eq!(images[0].copy.as_deref(), Some(COPY));
    assert_eq!(images[1].copy.as_deref(), Some(COPY));
    // A row written before a start named copies still decodes, and one with none is unchanged.
    let old = r#"{"toolkit":"a","digest":"sha256:00","size_bytes":9,"path":"/opt/a","mode":"ro","index":0}"#;
    let decoded: ToolkitMount = serde_json::from_str(old).unwrap();
    assert_eq!(decoded.copy, None);
    assert!(!serde_json::to_string(&decoded).unwrap().contains("copy"));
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
        copy: None,
    };
    assert!(hold_image(&origin, dir.path(), &bad, u64::MAX).is_err());
}
