#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

use agentrun_error::BoxError;
use agentrun_identity::{ObjectDigest, TenantId};
use ahash::AHashSet;
use parking_lot::Mutex;

use super::{Evicted, KEEP_UNNAMED, evict_unkept, hex_of, hold_pool_file, named_digest};
use crate::entry::registered::PoolPin;
use crate::subsystems::{RemoteFile, RemoteStore};

/// An origin of one object, which records the keys it was asked for.
struct Origin {
    bytes: Vec<u8>,
    asked: Mutex<Vec<String>>,
}

impl RemoteStore for Origin {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
    ) -> Result<u64, BoxError> {
        self.asked.lock().push(files[0].digest.clone());
        std::fs::write(into.join(&files[0].name), &self.bytes).unwrap();
        Ok(self.bytes.len() as u64)
    }
}

fn hex(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

/// A file of `dir` named `name`, last changed `age` before now.
fn aged(dir: &Path, name: &str, age: Duration) {
    let path = dir.join(name);
    std::fs::write(&path, b"image").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(SystemTime::now() - age)
        .unwrap();
}

const OLD: Duration = Duration::from_secs(2 * 3_600);

#[test]
fn a_stores_name_is_a_lower_case_digest_with_its_suffix() {
    let name = format!("{}.img", hex(0xab));
    assert_eq!(named_digest(&name, ".img"), Some(hex(0xab).as_str()));
    assert_eq!(named_digest(&hex(0xab), ""), Some(hex(0xab).as_str()));
    assert_eq!(named_digest(&hex(0xab), ".img"), None);
    assert_eq!(
        named_digest(&format!("{}.img", hex(0xab).to_uppercase()), ".img"),
        None
    );
    assert_eq!(named_digest(&format!(".fetch-{}", hex(0xab)), ""), None);
    assert_eq!(named_digest("abc.img", ".img"), None);
    assert_eq!(hex_of(&format!("sha256:{}", hex(1))), hex(1));
    assert_eq!(hex_of(&hex(1)), hex(1));
}

#[test]
fn an_eviction_removes_only_old_unkept_files_named_by_a_digest() {
    let dir = tempfile::tempdir().unwrap();
    aged(dir.path(), &format!("{}.img", hex(1)), OLD); // removed
    aged(dir.path(), &format!("{}.img", hex(2)), OLD); // kept by name
    aged(
        dir.path(),
        &format!("{}.img", hex(3)),
        Duration::from_secs(60),
    ); // fetched lately
    aged(dir.path(), "tools.erofs", OLD); // no digest
    aged(dir.path(), &format!("{}.img.tmp", hex(4)), OLD); // no digest
    std::fs::create_dir(dir.path().join(format!("{}.img", hex(5)))).unwrap(); // no file
    let keep: AHashSet<String> = [hex(2)].into_iter().collect();
    let evicted = evict_unkept(
        dir.path(),
        ".img",
        &keep,
        &[],
        KEEP_UNNAMED,
        SystemTime::now(),
    );
    assert_eq!(evicted, Evicted { files: 1, bytes: 5 });
    let mut left: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    let mut want = vec![
        format!("{}.img", hex(2)),
        format!("{}.img", hex(3)),
        format!("{}.img", hex(5)),
        format!("{}.img.tmp", hex(4)),
        "tools.erofs".to_owned(),
    ];
    want.sort();
    assert_eq!(left, want);
}

#[test]
fn an_eviction_spares_a_configured_drive_by_its_inode() {
    let dir = tempfile::tempdir().unwrap();
    let name = format!("{}.img", hex(7));
    aged(dir.path(), &name, OLD);
    let meta = std::fs::metadata(dir.path().join(&name)).unwrap();
    let evicted = evict_unkept(
        dir.path(),
        ".img",
        &AHashSet::new(),
        &[(meta.dev(), meta.ino())],
        KEEP_UNNAMED,
        SystemTime::now(),
    );
    assert_eq!(evicted, Evicted::default());
    assert!(dir.path().join(&name).is_file());
}

#[test]
fn a_file_dated_ahead_of_the_clock_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    aged(dir.path(), &hex(9), Duration::ZERO);
    let evicted = evict_unkept(
        dir.path(),
        "",
        &AHashSet::new(),
        &[],
        KEEP_UNNAMED,
        SystemTime::now() - OLD,
    );
    assert_eq!(evicted.files, 0);
}

#[test]
fn a_missing_store_evicts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let evicted = evict_unkept(
        &dir.path().join("none"),
        ".img",
        &AHashSet::new(),
        &[],
        Duration::ZERO,
        SystemTime::now(),
    );
    assert_eq!(evicted, Evicted::default());
}

#[test]
fn a_pushed_pool_file_is_fetched_at_its_copy_once_and_hashed() {
    let data = tempfile::tempdir().unwrap();
    let bytes = b"a tools image".to_vec();
    let digest = ObjectDigest::of_bytes(&bytes);
    let origin = Origin {
        bytes: bytes.clone(),
        asked: Mutex::new(Vec::new()),
    };
    let pin = PoolPin {
        digest,
        size: bytes.len() as u64,
        copy: Some("0190d0b1-0000-7000-8000-000000000001".to_owned()),
    };
    let path = hold_pool_file(&origin, data.path(), "origin", &pin, u64::MAX).unwrap();
    assert_eq!(path, pin.path(data.path()));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        *origin.asked.lock(),
        vec![format!(
            "objects/{digest}.0190d0b1-0000-7000-8000-000000000001"
        )]
    );
    // Held whole: a second push fetches nothing.
    hold_pool_file(&origin, data.path(), "origin", &pin, u64::MAX).unwrap();
    assert_eq!(origin.asked.lock().len(), 1);
}

#[test]
fn a_pushed_pool_file_whose_bytes_are_not_its_digest_is_not_taken() {
    let data = tempfile::tempdir().unwrap();
    let origin = Origin {
        bytes: b"other bytes".to_vec(),
        asked: Mutex::new(Vec::new()),
    };
    let pin = PoolPin {
        digest: ObjectDigest::of_bytes(b"a tools image"),
        size: 11,
        copy: Some("0190d0b1-0000-7000-8000-000000000001".to_owned()),
    };
    assert!(hold_pool_file(&origin, data.path(), "origin", &pin, u64::MAX).is_err());
    assert!(!pin.path(data.path()).exists());
}
