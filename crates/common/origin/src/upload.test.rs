use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{AssignedName, ObjectDigest, TenantId, Uuid};
use bytes::Bytes;

use super::*;
use crate::directory::DirectoryOrigin;
use crate::key::PhysicalCopy;
use crate::origin::{Origin, ReadBounds};

const BOUNDS: ReadBounds = ReadBounds {
    timeout: Duration::from_secs(5),
    deadline: None,
};

fn pattern(len: usize, seed: u8) -> Bytes {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect::<Vec<_>>()
        .into()
}

fn content_copy(bytes: &[u8]) -> PhysicalCopy {
    PhysicalCopy::mint(ObjectName::Content(ObjectDigest::of_bytes(bytes)))
}

fn origin(part_bytes: u64) -> (tempfile::TempDir, Origin) {
    let dir = tempfile::tempdir().unwrap();
    let origin = DirectoryOrigin::new("drill", dir.path())
        .unwrap()
        .with_part_bytes(part_bytes);
    (dir, Origin::Directory(origin))
}

async fn stored(origin: &Origin, copy: &PhysicalCopy, size: u64) -> Bytes {
    origin
        .read_range(&copy.key(), 0, size, BOUNDS)
        .await
        .unwrap()
        .collect()
        .await
        .unwrap()
}

/// Counts places taken and the most held at once.
#[derive(Default)]
struct CountingPermits {
    taken: AtomicUsize,
    held: Arc<AtomicUsize>,
    peak: AtomicUsize,
}

struct Held(Arc<AtomicUsize>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl PartPermits for CountingPermits {
    type Permit = Held;

    async fn acquire(&self) -> Held {
        self.taken.fetch_add(1, Ordering::SeqCst);
        let now = self.held.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        Held(Arc::clone(&self.held))
    }
}

#[tokio::test]
async fn a_small_object_is_one_put_and_a_second_upload_finds_it() {
    let (_dir, origin) = origin(1 << 20);
    let bytes = pattern(1000, 1);
    let copy = content_copy(&bytes);
    let upload = Upload {
        origin: &origin,
        copy,
        size: 1000,
        resume: None,
        minted: false,
    };
    let report = upload
        .send(Arc::new(bytes.clone()), Arc::new(NoPermits))
        .await
        .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(report.sent_parts, 0);
    assert_eq!(stored(&origin, &copy, 1000).await, bytes);
    let again = upload
        .send(Arc::new(bytes.clone()), Arc::new(NoPermits))
        .await
        .unwrap();
    assert_eq!(again.outcome, UploadOutcome::AlreadyPresent);
}

#[tokio::test]
async fn a_large_object_goes_up_in_parts_with_bounded_places() {
    let (_dir, origin) = origin(1000);
    let bytes = pattern(10_500, 2);
    let copy = content_copy(&bytes);
    let permits = Arc::new(CountingPermits::default());
    let report = Upload {
        origin: &origin,
        copy,
        size: bytes.len() as u64,
        resume: None,
        minted: false,
    }
    .send(Arc::new(bytes.clone()), Arc::clone(&permits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(report.sent_parts, 11);
    assert_eq!(report.reused_parts, 0);
    assert!(report.upload_id.is_some());
    assert_eq!(permits.taken.load(Ordering::SeqCst), 11);
    assert!(
        permits.peak.load(Ordering::SeqCst) <= 5,
        "{}",
        permits.peak.load(Ordering::SeqCst)
    );
    assert_eq!(permits.held.load(Ordering::SeqCst), 0);
    assert_eq!(stored(&origin, &copy, bytes.len() as u64).await, bytes);
}

#[tokio::test]
async fn a_mismatched_content_name_is_refused_and_nothing_is_stored() {
    for size in [100usize, 5000] {
        let (_dir, origin) = origin(1000);
        let bytes = pattern(size, 3);
        let copy = content_copy(b"some other bytes");
        let error = Upload {
            origin: &origin,
            copy,
            size: size as u64,
            resume: None,
            minted: false,
        }
        .send(Arc::new(bytes), Arc::new(NoPermits))
        .await
        .unwrap_err();
        assert_eq!(error.fault(), crate::Fault::Permanent, "{error:?}");
        assert!(error.to_string().contains("refused"), "{error}");
        assert!(origin.head(&copy.key()).await.unwrap().is_none());
        // Nothing is left to resume.
        assert!(error.resumable_upload().is_none());
    }
}

#[tokio::test]
async fn an_assigned_name_is_held_to_its_size() {
    let (_dir, origin) = origin(1000);
    let tenant = TenantId::parse("acme0001").unwrap();
    let name = ObjectName::Assigned(AssignedName::new(tenant, Uuid::now_v7()).unwrap());
    let copy = PhysicalCopy::mint(name);
    let bytes = pattern(3000, 4);
    let short = Upload {
        origin: &origin,
        copy,
        size: 2999,
        resume: None,
        minted: false,
    }
    .send(Arc::new(bytes.clone()), Arc::new(NoPermits))
    .await;
    assert!(short.is_err());
    let report = Upload {
        origin: &origin,
        copy,
        size: 3000,
        resume: None,
        minted: false,
    }
    .send(Arc::new(bytes.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(stored(&origin, &copy, 3000).await, bytes);
}

#[tokio::test]
async fn a_resume_reuses_parts_whose_number_and_length_match() {
    let (_dir, origin) = origin(1000);
    let bytes = pattern(4500, 5);
    let copy = content_copy(&bytes);
    let key = copy.key();
    // An earlier attempt sent parts 1 and 2 whole and part 3 torn.
    let upload = origin.create_upload(&key).await.unwrap();
    origin
        .upload_part(&key, &upload, 1, bytes.slice(0..1000))
        .await
        .unwrap();
    origin
        .upload_part(&key, &upload, 2, bytes.slice(1000..2000))
        .await
        .unwrap();
    origin
        .upload_part(&key, &upload, 3, bytes.slice(2000..2500))
        .await
        .unwrap();
    let report = Upload {
        origin: &origin,
        copy,
        size: 4500,
        resume: Some(OpenUpload::new(1000, upload.clone())),
        minted: false,
    }
    .send(Arc::new(bytes.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(report.reused_parts, 2);
    assert_eq!(report.sent_parts, 3);
    assert_eq!(report.upload_id.as_deref(), Some(upload.as_str()));
    assert_eq!(stored(&origin, &copy, 4500).await, bytes);
}

/// A body that counts the bytes read of it.
struct Counted(Bytes, AtomicUsize);

impl UploadBody for Counted {
    fn size(&self) -> u64 {
        self.0.size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
        self.1.fetch_add(buf.len(), Ordering::SeqCst);
        self.0.read_at(offset, buf)
    }
}

#[tokio::test]
async fn a_resume_reads_a_part_the_origin_holds_only_to_check_a_content_name() {
    let bytes = pattern(4500, 7);
    let tenant = TenantId::parse("acme0001").unwrap();
    let assigned = PhysicalCopy::mint(ObjectName::Assigned(AssignedName::new_v7(tenant)));
    for (copy, read) in [(assigned, 2500), (content_copy(&bytes), 4500)] {
        let (_dir, origin) = origin(1000);
        let key = copy.key();
        let upload = origin.create_upload(&key).await.unwrap();
        for part in [1u32, 2] {
            let at = (part as usize - 1) * 1000;
            origin
                .upload_part(&key, &upload, part, bytes.slice(at..at + 1000))
                .await
                .unwrap();
        }
        let body = Arc::new(Counted(bytes.clone(), AtomicUsize::new(0)));
        let report = Upload {
            origin: &origin,
            copy,
            size: 4500,
            resume: Some(OpenUpload::new(1000, upload)),
            minted: false,
        }
        .send(Arc::clone(&body), Arc::new(NoPermits))
        .await
        .unwrap();
        assert_eq!((report.reused_parts, report.sent_parts), (2, 3));
        assert_eq!(body.1.load(Ordering::SeqCst), read);
        assert_eq!(stored(&origin, &copy, 4500).await, bytes);
    }
}

#[tokio::test]
async fn a_vanished_upload_opens_a_new_one() {
    let (_dir, origin) = origin(1000);
    let bytes = pattern(2500, 6);
    let copy = content_copy(&bytes);
    let report = Upload {
        origin: &origin,
        copy,
        size: 2500,
        resume: Some(OpenUpload::new(1000, "0192f1c0a0b07000800000000000dead")),
        minted: false,
    }
    .send(Arc::new(bytes.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(report.sent_parts, 3);
    assert_ne!(
        report.upload_id.as_deref(),
        Some("0192f1c0a0b07000800000000000dead")
    );
}

#[tokio::test]
async fn an_object_already_present_aborts_the_resumed_upload() {
    let (_dir, origin) = origin(1000);
    let bytes = pattern(2500, 7);
    let copy = content_copy(&bytes);
    let key = copy.key();
    let upload = origin.create_upload(&key).await.unwrap();
    origin.put(&key, bytes.clone()).await.unwrap();
    let report = Upload {
        origin: &origin,
        copy,
        size: 2500,
        resume: Some(OpenUpload::new(1000, upload.clone())),
        minted: false,
    }
    .send(Arc::new(bytes), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::AlreadyPresent);
    assert_eq!(origin.list_parts(&key, &upload).await.unwrap(), None);
}

#[tokio::test]
async fn a_copy_stored_at_another_size_is_refused() {
    let (_dir, origin) = origin(1000);
    let bytes = pattern(100, 8);
    let copy = content_copy(&bytes);
    origin.put(&copy.key(), pattern(99, 8)).await.unwrap();
    let error = Upload {
        origin: &origin,
        copy,
        size: 100,
        resume: None,
        minted: false,
    }
    .send(Arc::new(bytes), Arc::new(NoPermits))
    .await
    .unwrap_err();
    assert_eq!(error.fault(), crate::Fault::Permanent);
}

#[test]
fn the_part_size_is_raised_to_fit_ten_thousand_parts() {
    let mib = 1 << 20;
    assert_eq!(part_size(16 * mib, 100 * mib), 16 * mib);
    // 200 GiB at 16 MiB would be 12,800 parts: each part grows to ceil(size / 10,000).
    let size = 200u64 << 30;
    let raised = part_size(16 * mib, size);
    assert_eq!(raised, size.div_ceil(10_000));
    assert!(size.div_ceil(raised) <= 10_000);
    assert_eq!(part_size(1, 20_001), 3);
    assert_eq!(part_size(0, 0), 1);
}

#[tokio::test]
async fn many_small_parts_complete_in_order() {
    let (_dir, origin) = origin(7);
    let bytes = pattern(700, 9);
    let copy = content_copy(&bytes);
    let report = Upload {
        origin: &origin,
        copy,
        size: 700,
        resume: None,
        minted: false,
    }
    .send(Arc::new(bytes.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.sent_parts, 100);
    assert_eq!(stored(&origin, &copy, 700).await, bytes);
}

#[tokio::test]
async fn a_file_body_uploads() {
    let (dir, origin) = origin(1000);
    let bytes = pattern(3333, 10);
    let path = dir.path().join("body");
    std::fs::write(&path, &bytes).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    let copy = content_copy(&bytes);
    let report = Upload {
        origin: &origin,
        copy,
        size: 3333,
        resume: None,
        minted: false,
    }
    .send(Arc::new(file), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!(report.outcome, UploadOutcome::Stored);
    assert_eq!(stored(&origin, &copy, 3333).await, bytes);
}

/// An upload whose first part never arrived, under a setting that has changed since: its third part
/// is not the third of today's.
#[tokio::test]
async fn a_resume_cuts_the_object_as_the_upload_did() {
    let (_dir, origin) = origin(1000);
    let bytes = pattern(5000, 11);
    let tenant = TenantId::parse("acme0001").unwrap();
    let copy = PhysicalCopy::mint(ObjectName::Assigned(AssignedName::new_v7(tenant)));
    let key = copy.key();
    let upload = origin.create_upload(&key).await.unwrap();
    origin
        .upload_part(&key, &upload, 3, bytes.slice(4000..5000))
        .await
        .unwrap();
    let report = Upload {
        origin: &origin,
        copy,
        size: 5000,
        resume: Some(OpenUpload::new(2000, upload)),
        minted: false,
    }
    .send(Arc::new(bytes.clone()), Arc::new(NoPermits))
    .await
    .unwrap();
    assert_eq!((report.reused_parts, report.sent_parts), (1, 2));
    assert_eq!(stored(&origin, &copy, 5000).await, bytes);
}

#[test]
fn an_open_upload_is_kept_as_text_with_its_part_size() {
    let upload = OpenUpload::new(16 << 20, "a/b+c==");
    assert_eq!(upload.to_string(), "16777216/a/b+c==");
    assert_eq!(upload.to_string().parse::<OpenUpload>().unwrap(), upload);
    for text in ["", "a", "16777216", "16777216/", "0/a", "x/a", "/a"] {
        assert!(text.parse::<OpenUpload>().is_err(), "{text}");
    }
}
