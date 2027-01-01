#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agentrun_error::BoxError;
use agentrun_identity::TenantId;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};

use super::{
    BOOT, BUILDS, ToolkitImageRef, doubt_from_another_boot, held_images, hold_each, hold_image,
    prove_doubted, sweep_unfinished, toolkit_flights, unix_ms,
};
use crate::error::EngineError;
use crate::metrics::{ImageLoss, METRICS};
use crate::subsystems::{FetchPurpose, RemoteFile, RemoteStore};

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
        _purpose: &FetchPurpose,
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
        _purpose: &FetchPurpose,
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

/// An origin whose fetches wait for each other: none ends before `together` run at once.
struct Together {
    objects: Vec<Vec<u8>>,
    gate: std::sync::Barrier,
    lacks: Option<String>,
}

impl RemoteStore for Together {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
        _purpose: &FetchPurpose,
    ) -> Result<u64, BoxError> {
        self.gate.wait();
        let object = self.objects.iter().find(|bytes| {
            let digest = format!("sha256:{:x}", Sha256::digest(bytes));
            digest == files[0].digest && self.lacks.as_ref() != Some(&digest)
        });
        let Some(bytes) = object else {
            return Err(BoxError::new(EngineError::RemoteRefused {
                what: "a fetch".to_owned(),
                reason: "no such object".to_owned(),
                retryable: false,
                location: snafu::location!(),
            }));
        };
        std::fs::write(into.join(&files[0].name), bytes).unwrap();
        Ok(bytes.len() as u64)
    }
}

#[test]
fn the_images_of_a_start_are_fetched_at_once() {
    let objects: Vec<Vec<u8>> = (1..=3u8).map(|n| vec![n; 64]).collect();
    let images: Vec<ToolkitImageRef> = objects
        .iter()
        .map(|bytes| ToolkitImageRef {
            digest: format!("sha256:{:x}", Sha256::digest(bytes)),
            size_bytes: bytes.len() as u64,
            copy: None,
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let mut origin = Together {
        objects,
        gate: std::sync::Barrier::new(3),
        lacks: None,
    };
    hold_each(&origin, dir.path(), &images, unix_ms() + 30_000).unwrap();
    assert_eq!(held_images(dir.path()).len(), 3);
    // Held already: the origin is not asked. One that is gone fails, and the other two stay.
    hold_each(&origin, dir.path(), &images, unix_ms() + 30_000).unwrap();
    let dir = tempfile::tempdir().unwrap();
    origin.lacks = Some(images[1].digest.clone());
    let error = hold_each(&origin, dir.path(), &images, unix_ms() + 30_000).unwrap_err();
    assert!(error.to_string().contains(&images[1].digest), "{error}");
    assert_eq!(held_images(dir.path()).len(), 2);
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

/// An eviction goes by the file's time: it would take an image that a start found a moment ago
/// and that no row names yet.
#[test]
fn a_hold_records_the_use_of_an_image_and_keeps_nothing_of_the_flight() {
    use std::time::{Duration, SystemTime};
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin {
        bytes: vec![7u8; 4096],
        fetches: Mutex::new(0),
    };
    let image = image_of(&origin.bytes);
    let path = hold_image(&origin, dir.path(), &image, u64::MAX).unwrap();
    let at = |ago: u64| SystemTime::now() - Duration::from_secs(ago);
    let set = |time: SystemTime| {
        std::fs::File::open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap();
        std::fs::metadata(&path).unwrap().modified().unwrap()
    };
    let used = || std::fs::metadata(&path).unwrap().modified().unwrap();
    // A use of a minute ago stands: a busy image is not written at each start.
    let recent = set(at(60));
    hold_image(&origin, dir.path(), &image, u64::MAX).unwrap();
    assert_eq!(used(), recent);
    set(at(7_200));
    hold_image(&origin, dir.path(), &image, u64::MAX).unwrap();
    assert!(used() > at(60));
    assert_eq!(*origin.fetches.lock(), 1);
    assert!(!toolkit_flights::is_flying(&path));
}

#[test]
fn a_start_of_the_node_removes_what_was_not_finished_and_no_image() {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin {
        bytes: vec![7u8; 64],
        fetches: Mutex::new(0),
    };
    let image = image_of(&origin.bytes);
    hold_image(&origin, dir.path(), &image, u64::MAX).unwrap();
    for left in [format!("{BUILDS}/op.1/tree"), ".fetch-ab".to_owned()] {
        std::fs::create_dir_all(dir.path().join(&left)).unwrap();
        std::fs::write(dir.path().join(&left).join("image"), b"part").unwrap();
    }
    sweep_unfinished(dir.path());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    assert_eq!(held_images(dir.path()), vec![image]);
    sweep_unfinished(&dir.path().join("none"));
}

/// An origin that answers each fetch as its script says; it holds the object or lacks it.
struct Scripted {
    answers: Mutex<Vec<Answer>>,
    fetches: Mutex<u32>,
    forgotten: Mutex<u32>,
    lacks: bool,
}

enum Answer {
    Bytes(Vec<u8>),
    Away,
    /// The bytes, once the lock is free.
    Behind(std::sync::Arc<Mutex<()>>, Vec<u8>),
}

impl Scripted {
    fn of(answers: Vec<Answer>, lacks: bool) -> Self {
        Scripted {
            answers: Mutex::new(answers),
            fetches: Mutex::new(0),
            forgotten: Mutex::new(0),
            lacks,
        }
    }
}

impl RemoteStore for Scripted {
    fn fetch(
        &self,
        files: &[RemoteFile],
        into: &Path,
        _deadline_unix_ms: u64,
        _reader: Option<TenantId>,
        _purpose: &FetchPurpose,
    ) -> Result<u64, BoxError> {
        *self.fetches.lock() += 1;
        let answer = self.answers.lock().remove(0);
        let bytes = match answer {
            Answer::Bytes(bytes) => bytes,
            Answer::Behind(gate, bytes) => {
                drop(gate.lock());
                bytes
            }
            Answer::Away => {
                return Err(BoxError::new(EngineError::RemoteRefused {
                    what: "a fetch".to_owned(),
                    reason: "every source left the plan".to_owned(),
                    retryable: true,
                    location: snafu::location!(),
                }));
            }
        };
        std::fs::write(into.join(&files[0].name), &bytes).unwrap();
        Ok(bytes.len() as u64)
    }

    fn lacks(
        &self,
        object: &crate::subsystems::StatedObject,
        _deadline_unix_ms: u64,
    ) -> Result<bool, BoxError> {
        assert!(object.key.starts_with("objects/"), "{}", object.key);
        Ok(self.lacks)
    }

    fn forget(
        &self,
        ranges: &agentrun_node_channel::records::jobs::ForgetRanges,
    ) -> Result<u64, BoxError> {
        assert_eq!(ranges.ranges[0].extents[0].length, ranges.ranges[0].size);
        *self.forgotten.lock() += 1;
        Ok(0)
    }
}

fn copied(bytes: &[u8]) -> ToolkitImageRef {
    ToolkitImageRef {
        copy: Some(COPY.to_owned()),
        ..image_of(bytes)
    }
}

/// Each cause of a failed fetch says whether another try may help, and an image the origin lost is
/// counted.
#[test]
fn a_failed_fetch_says_whether_another_try_may_help() {
    use agentrun_error::ErrorExt as _;
    let image = copied(b"an image that is not to be had");
    let other = || Answer::Bytes(b"an image of some other bytes..".to_vec());
    let cases = [
        // The origin is away: later.
        (vec![Answer::Away], false, true, None),
        (vec![Answer::Away], true, false, Some(ImageLoss::Missing)),
        (
            vec![other(), other()],
            false,
            false,
            Some(ImageLoss::Damaged),
        ),
    ];
    for (answers, lacks, retryable, loss) in cases {
        let dir = tempfile::tempdir().unwrap();
        let fetches = u32::try_from(answers.len()).unwrap();
        let origin = Scripted::of(answers, lacks);
        let counted = loss.map(|loss| METRICS.toolkit_images_lost_total.get(loss));
        let error = hold_image(&origin, dir.path(), &image, u64::MAX).unwrap_err();
        assert_eq!(error.is_retryable(), retryable, "{error}");
        assert!(
            matches!(error, EngineError::RemoteRefused { .. }),
            "{error}"
        );
        assert_eq!(*origin.fetches.lock(), fetches);
        if let Some(loss) = loss {
            assert!(METRICS.toolkit_images_lost_total.get(loss) > counted.unwrap());
        }
        assert!(held_images(dir.path()).is_empty());
    }
}

#[test]
fn an_image_read_wrong_once_is_read_again_from_the_origin() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"an image that a cache spoiled".to_vec();
    let answers = vec![
        Answer::Bytes(b"an image that a cache s_oiled".to_vec()),
        Answer::Bytes(bytes.clone()),
    ];
    let origin = Scripted::of(answers, false);
    let path = hold_image(&origin, dir.path(), &copied(&bytes), u64::MAX).unwrap();
    assert_eq!(std::fs::read(path).unwrap(), bytes);
    assert_eq!((*origin.fetches.lock(), *origin.forgotten.lock()), (2, 1));
}

#[test]
fn an_image_of_no_size_or_past_the_largest_is_refused_unread() {
    let dir = tempfile::tempdir().unwrap();
    let origin = Scripted::of(Vec::new(), false);
    for size_bytes in [0, agentrun_domain::TOOLKIT_IMAGE_MAX_BYTES + 1] {
        let image = ToolkitImageRef {
            size_bytes,
            ..copied(b"an image")
        };
        let error = hold_image(&origin, dir.path(), &image, u64::MAX).unwrap_err();
        assert!(
            matches!(error, EngineError::InvalidRequest { .. }),
            "{error}"
        );
    }
    assert_eq!(*origin.fetches.lock(), 0);
}

/// A create that needs an image a push fetches slowly is answered at its own deadline, and the
/// push still ends with the image.
#[test]
fn a_hold_waits_for_another_s_fetch_no_longer_than_its_deadline() {
    use agentrun_error::ErrorExt as _;
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"an image that comes slowly".to_vec();
    let gate = std::sync::Arc::new(Mutex::new(()));
    let shut = gate.lock();
    let answers = vec![Answer::Behind(std::sync::Arc::clone(&gate), bytes.clone())];
    let origin = Scripted::of(answers, false);
    let image = copied(&bytes);
    std::thread::scope(|scope| {
        let push = scope.spawn(|| hold_image(&origin, dir.path(), &image, u64::MAX));
        while *origin.fetches.lock() == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let asked = Instant::now();
        let error = hold_image(&origin, dir.path(), &image, unix_ms() + 50).unwrap_err();
        assert!(error.is_retryable(), "{error}");
        assert!(
            matches!(error, EngineError::ArtifactUnavailable { .. }),
            "{error}"
        );
        assert!(asked.elapsed() < Duration::from_secs(10));
        drop(shut);
        push.join().unwrap().unwrap();
    });
    assert_eq!(*origin.fetches.lock(), 1);
}

/// After a crash of the host a file may have its length and not its bytes: each image is read
/// before its next use, and one that is not whole is fetched again.
#[test]
fn an_image_of_an_earlier_boot_of_the_host_is_read_before_it_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let (kept, lost) = (b"an image that is whole".to_vec(), vec![9u8; 4096]);
    let origin = |bytes: &[u8]| Scripted::of(vec![Answer::Bytes(bytes.to_vec())], false);
    for bytes in [&kept, &lost] {
        hold_image(&origin(bytes), dir.path(), &copied(bytes), u64::MAX).unwrap();
    }
    std::fs::write(dir.path().join(BOOT), "one").unwrap();
    assert!(doubt_from_another_boot(dir.path(), "one").is_empty());
    let spoil = || {
        let path = super::toolkit_path(dir.path(), &copied(&lost).digest).unwrap();
        std::fs::write(path, vec![0u8; 4096]).unwrap();
    };
    spoil();
    let doubted = doubt_from_another_boot(dir.path(), "two");
    assert_eq!(doubted.len(), 2);
    // The one that is whole is read and kept, with no fetch.
    let away = Scripted::of(Vec::new(), false);
    hold_image(&away, dir.path(), &copied(&kept), u64::MAX).unwrap();
    // The other is fetched again.
    let again = origin(&lost);
    let path = hold_image(&again, dir.path(), &copied(&lost), u64::MAX).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), lost);
    assert_eq!(*again.fetches.lock(), 1);
    // What no start asked for is read in the background, which notes the boot last.
    spoil();
    let doubted = doubt_from_another_boot(dir.path(), "three");
    prove_doubted(dir.path(), "three", &doubted);
    assert_eq!(held_images(dir.path()).len(), 1);
    assert!(doubt_from_another_boot(dir.path(), "three").is_empty());
}
