#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::Path;
use std::time::{Duration, SystemTime};

use agentrun_error::BoxError;
use agentrun_identity::{ObjectDigest, TenantId};
use ahash::AHashSet;
use parking_lot::Mutex;

use super::{
    Evicted, KEEP_UNNAMED, copy_of, evict_unkept, fetch_once, hex_of, hold_configured,
    hold_pool_file, hold_recorded_tools_from, named_digest, prove_pool, record_copy,
};
use crate::entry::registered::PoolPin;
use crate::subsystems::{FetchPurpose, RemoteFile, RemoteStore};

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
        _purpose: &FetchPurpose,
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

/// A physical copy in the one spelling the wire and a served closure carry: a UUIDv7 as 32
/// lower-case hexadecimal digits.
const COPY: &str = "0190d0b1000070008000000000000001";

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
        copy: Some(COPY.to_owned()),
    };
    let path = hold_pool_file(&origin, data.path(), "origin", &pin, u64::MAX).unwrap();
    assert_eq!(path, pin.path(data.path()));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        *origin.asked.lock(),
        vec![format!("objects/{digest}.{COPY}")]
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
        copy: Some(COPY.to_owned()),
    };
    assert!(hold_pool_file(&origin, data.path(), "origin", &pin, u64::MAX).is_err());
    assert!(!pin.path(data.path()).exists());
}

/// A tools drive of `bytes` named at `path`.
fn drive(path: &Path, bytes: &[u8]) -> agentrun_vmm_ir::ToolsDrive {
    agentrun_vmm_ir::ToolsDrive {
        image: agentrun_vmm_ir::ImageFile {
            path: agentrun_vmm_ir::HostPath::from_path(path).unwrap(),
            digest: ObjectDigest::of_bytes(bytes),
            size_bytes: bytes.len() as u64,
        },
        agent_wire: agentrun_artifact_format::AgentVersion { major: 1, minor: 3 },
        envd: None,
    }
}

fn later() -> std::time::Instant {
    std::time::Instant::now() + Duration::from_secs(30)
}

#[test]
fn a_restore_whose_drive_the_pool_let_go_fetches_it_again_at_the_copy_it_was_pooled_at() {
    let data = tempfile::tempdir().unwrap();
    let bytes = b"a tools image".to_vec();
    let origin = Origin {
        bytes: bytes.clone(),
        asked: Mutex::new(Vec::new()),
    };
    let pin = PoolPin {
        digest: ObjectDigest::of_bytes(&bytes),
        size: bytes.len() as u64,
        copy: Some(COPY.to_owned()),
    };
    // Pooled at its copy, then let go by an eviction.
    let pooled = hold_pool_file(&origin, data.path(), "origin", &pin, u64::MAX).unwrap();
    std::fs::remove_file(&pooled).unwrap();
    let mut tools = drive(&pooled, &bytes);
    hold_recorded_tools_from(&origin, data.path(), "origin", &mut tools, None, later()).unwrap();
    assert_eq!(tools.image.path.as_path(), pooled.as_path());
    assert_eq!(std::fs::read(&pooled).unwrap(), bytes);
    let key = format!("objects/{}.{COPY}", pin.digest);
    assert_eq!(*origin.asked.lock(), vec![key.clone(), key]);
    // Held again: the next restore fetches nothing.
    hold_recorded_tools_from(&origin, data.path(), "origin", &mut tools, None, later()).unwrap();
    assert_eq!(origin.asked.lock().len(), 2);
}

/// The operator writes a new drive over the old one, or puts one in its place: a guest of the old
/// one reads what it booted from, also after the node started again.
#[test]
fn a_configured_drive_is_copied_into_the_pool_and_outlives_what_replaces_it() {
    let data = tempfile::tempdir().unwrap();
    let configured = data.path().join("tools.erofs");
    let (old, new) = (b"the old tools image".to_vec(), b"a new one".to_vec());
    std::fs::write(&configured, &old).unwrap();
    let mut before = drive(&configured, &old);
    // A start that ended within its copy left this.
    let digest = ObjectDigest::of_bytes(&old).to_string();
    let pool = data.path().join("tools");
    std::fs::create_dir_all(&pool).unwrap();
    std::fs::write(pool.join(format!("{}.part", hex_of(&digest))), b"half").unwrap();
    hold_configured(data.path(), &mut before).unwrap();
    let pooled = pool.join(format!("{}.img", hex_of(&digest)));
    assert_eq!(before.image.path.as_path(), pooled);
    let held = std::fs::metadata(&pooled).unwrap();
    assert_eq!(held.permissions().mode() & 0o777, 0o444);
    assert_ne!(held.ino(), std::fs::metadata(&configured).unwrap().ino());

    std::fs::write(&configured, &new).unwrap();
    let mut after = drive(&configured, &new);
    hold_configured(data.path(), &mut after).unwrap();
    assert_ne!(after.image.path, before.image.path);
    assert_eq!(std::fs::read(after.image.path.as_path()).unwrap(), new);
    assert_eq!(std::fs::read(&pooled).unwrap(), old);
    // What the pool holds is not copied again.
    let mut again = drive(&configured, &old);
    hold_configured(data.path(), &mut again).unwrap();
    assert_eq!(again.image.path, before.image.path);
    assert_eq!(std::fs::metadata(&pooled).unwrap().ino(), held.ino());
    assert_eq!(
        std::fs::read_dir(&pool).unwrap().count(),
        2,
        "nothing half made"
    );
}

#[test]
fn a_configured_drive_that_changes_while_the_node_reads_it_is_not_pooled() {
    let data = tempfile::tempdir().unwrap();
    let configured = data.path().join("tools.erofs");
    std::fs::write(&configured, b"written since").unwrap();
    let mut tools = drive(&configured, b"what was read");
    let error = hold_configured(data.path(), &mut tools).unwrap_err();
    assert!(error.to_string().contains("was written to"), "{error}");
    assert_eq!(tools.image.path.as_path(), configured);
    let pooled = std::fs::read_dir(data.path().join("tools")).unwrap();
    assert!(
        pooled
            .flatten()
            .all(|file| !file.file_name().to_string_lossy().ends_with(".img"))
    );
}

#[test]
fn a_drive_another_node_pooled_is_read_from_this_node_s_pool_or_fetched_into_it() {
    let data = tempfile::tempdir().unwrap();
    let bytes = b"a tools image".to_vec();
    let origin = Origin {
        bytes: bytes.clone(),
        asked: Mutex::new(Vec::new()),
    };
    let digest = ObjectDigest::of_bytes(&bytes);
    let elsewhere =
        Path::new("/elsewhere/tools").join(format!("{}.img", hex_of(&digest.to_string())));
    let mut tools = drive(&elsewhere, &bytes);
    // Not pooled here, and no copy known: fetched by its name.
    hold_recorded_tools_from(&origin, data.path(), "origin", &mut tools, None, later()).unwrap();
    let local = PoolPin {
        digest,
        size: bytes.len() as u64,
        copy: None,
    }
    .path(data.path());
    assert_eq!(tools.image.path.as_path(), local.as_path());
    assert_eq!(*origin.asked.lock(), vec![digest.to_string()]);
    // Pooled here: a second checkpoint naming the other node's pool maps this one's.
    let mut again = drive(&elsewhere, &bytes);
    hold_recorded_tools_from(&origin, data.path(), "origin", &mut again, None, later()).unwrap();
    assert_eq!(again.image.path.as_path(), local.as_path());
    assert_eq!(origin.asked.lock().len(), 1);
}

#[test]
fn a_drive_named_outside_any_pool_is_left_as_named() {
    let data = tempfile::tempdir().unwrap();
    let origin = Origin {
        bytes: b"a tools image".to_vec(),
        asked: Mutex::new(Vec::new()),
    };
    let named = data.path().join("tools.erofs");
    let mut tools = drive(&named, b"a tools image");
    hold_recorded_tools_from(&origin, data.path(), "origin", &mut tools, None, later()).unwrap();
    assert_eq!(tools.image.path.as_path(), named.as_path());
    assert!(origin.asked.lock().is_empty());
}

#[test]
fn a_drive_the_origin_does_not_hold_refuses_the_restore() {
    let data = tempfile::tempdir().unwrap();
    let origin = Origin {
        bytes: b"other bytes".to_vec(),
        asked: Mutex::new(Vec::new()),
    };
    let bytes = b"a tools image";
    let pooled = PoolPin {
        digest: ObjectDigest::of_bytes(bytes),
        size: bytes.len() as u64,
        copy: None,
    }
    .path(data.path());
    let mut tools = drive(&pooled, bytes);
    assert!(
        hold_recorded_tools_from(&origin, data.path(), "origin", &mut tools, None, later())
            .is_err()
    );
    assert!(!pooled.exists());
}

#[test]
fn the_copy_a_served_closure_grants_comes_before_the_pool_s_record() {
    let data = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(data.path().join("tools")).unwrap();
    let digest = ObjectDigest::of_bytes(b"a tools image");
    assert_eq!(copy_of(data.path(), None, &digest), None);
    record_copy(
        data.path(),
        &PoolPin {
            digest,
            size: 13,
            copy: Some(COPY.to_owned()),
        },
    );
    assert_eq!(copy_of(data.path(), None, &digest).as_deref(), Some(COPY));
    let checkpoint = tempfile::tempdir().unwrap();
    let granted = "0190d0b1000070008000000000000002";
    let served = serde_json::json!({
        "source": "sha256:00",
        "grants": [
            {"blob": format!("sha256:{}", "ab".repeat(32)), "copy": COPY},
            {"blob": digest.to_string(), "copy": granted},
        ],
    });
    std::fs::write(
        checkpoint.path().join(crate::subsystems::SERVED_CLOSURE),
        serde_json::to_vec(&served).unwrap(),
    )
    .unwrap();
    assert_eq!(
        copy_of(data.path(), Some(checkpoint.path()), &digest).as_deref(),
        Some(granted)
    );
}

#[test]
fn restores_that_name_one_missing_image_fetch_it_once() {
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("once.img");
    let fetches = std::sync::atomic::AtomicUsize::new(0);
    let held = || path.exists();
    let fetch = || -> crate::Result<()> {
        fetches.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(50));
        std::fs::write(&path, b"image").unwrap();
        Ok(())
    };
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| fetch_once(&path, later(), &held, &fetch).unwrap());
        }
    });
    assert_eq!(fetches.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn where_the_first_fetch_fails_the_next_waiter_fetches_itself() {
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("retried.img");
    let fetches = std::sync::atomic::AtomicUsize::new(0);
    let held = || path.exists();
    let fetch = || -> crate::Result<()> {
        let run = fetches.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(50));
        if run == 0 {
            return Err(crate::EngineError::invalid("the origin did not answer"));
        }
        std::fs::write(&path, b"image").unwrap();
        Ok(())
    };
    let outcomes: Vec<bool> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..3)
            .map(|_| scope.spawn(|| fetch_once(&path, later(), &held, &fetch).is_ok()))
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    assert_eq!(
        outcomes.iter().filter(|ok| !**ok).count(),
        1,
        "the failed fetch's restore"
    );
    assert!(path.exists());
    assert_eq!(fetches.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn a_pool_of_another_boot_keeps_the_files_that_still_have_their_digest() {
    let dir = tempfile::tempdir().unwrap();
    let pool = dir.path().join("tools");
    // No pool yet: it is made, and names the boot.
    assert_eq!(prove_pool(&pool, "boot-1").unwrap(), 0);
    let whole = pool.join(format!(
        "{}.img",
        hex_of(&ObjectDigest::of_bytes(b"whole").to_string())
    ));
    std::fs::write(&whole, b"whole").unwrap();
    // The right name and the right length, and zeros.
    let torn = pool.join(format!(
        "{}.img",
        hex_of(&ObjectDigest::of_bytes(b"other").to_string())
    ));
    std::fs::write(&torn, [0u8; 5]).unwrap();
    std::fs::write(pool.join("configured.img"), b"an operator's").unwrap();
    // This boot wrote them: none is read.
    assert_eq!(prove_pool(&pool, "boot-1").unwrap(), 0);
    assert!(torn.exists());
    assert_eq!(prove_pool(&pool, "boot-2").unwrap(), 1);
    assert!(whole.exists() && !torn.exists() && pool.join("configured.img").exists());
    assert_eq!(agentrun_chains::boot_of(&pool).as_deref(), Some("boot-2"));
}
