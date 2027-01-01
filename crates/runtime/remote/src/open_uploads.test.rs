use std::io;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use agentrun_artifact_format::ObjectName;
use agentrun_origin::{DirectoryOrigin, NoPermits, UploadOutcome};

use super::*;
use crate::testkit::{content, copy};

const PART: u64 = 16 << 20;

/// Three parts of an object, whose disk fails at `fails_at` for `failures` reads, once the parts
/// before it are at the origin in `dir`.
#[derive(Debug)]
struct Body {
    dir: PathBuf,
    fails_at: u64,
    failures: AtomicU32,
    read: AtomicU64,
}

const SIZE: u64 = 2 * PART + 5;

impl Body {
    fn new(dir: &tempfile::TempDir, fails_at: u64, failures: u32) -> Arc<Self> {
        Arc::new(Body {
            dir: dir.path().join(".uploads"),
            fails_at,
            failures: AtomicU32::new(failures),
            read: AtomicU64::new(0),
        })
    }
}

impl UploadBody for Body {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let fails = offset == self.fails_at
            && (self.failures)
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                    left.checked_sub(1)
                })
                .is_ok();
        if fails {
            while parts(&self.dir) < (offset / PART) as usize {
                std::thread::sleep(Duration::from_millis(1));
            }
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.read.fetch_add(buf.len() as u64, Ordering::SeqCst);
        buf.fill(9);
        Ok(())
    }
}

/// The parts of every open upload in `dir`.
fn parts(dir: &Path) -> usize {
    let uploads = std::fs::read_dir(dir).into_iter().flatten().flatten();
    uploads
        .flat_map(|upload| std::fs::read_dir(upload.path()).into_iter().flatten())
        .flatten()
        .filter(|file| file.file_name().to_string_lossy().ends_with(".part"))
        .count()
}

fn name() -> ObjectName {
    content(&vec![9u8; SIZE as usize])
}

fn bed() -> (tempfile::TempDir, Origin, OpenUploads) {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin::Directory(DirectoryOrigin::new("drill", dir.path()).unwrap());
    (dir, origin, OpenUploads::default())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_store_goes_on_where_the_last_one_of_its_key_stopped() {
    let (dir, origin, uploads) = bed();
    assert_eq!(origin.upload_settings().part_bytes, PART);
    let copy = PhysicalCopy::new(name(), copy());
    let body = Body::new(&dir, 2 * PART, 1);
    let send = |body: &Arc<Body>| {
        let (body, permits) = (Arc::clone(body), Arc::new(NoPermits));
        uploads.send(&origin, copy, SIZE, body, permits)
    };
    send(&body).await.unwrap_err();
    assert_eq!(uploads.len(), 1);
    let sent = send(&body).await.unwrap();
    assert_eq!((sent.sent_parts, sent.reused_parts), (1, 2));
    assert_eq!(sent.outcome, UploadOutcome::Stored);
    // It is over, and a store of the same key finds the object.
    assert!(uploads.is_empty());
    let again = send(&body).await.unwrap();
    assert_eq!(again.outcome, UploadOutcome::AlreadyPresent);
    assert!(uploads.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn two_stores_of_one_key_send_its_parts_once() {
    let (dir, origin, uploads) = bed();
    let copy = PhysicalCopy::new(name(), copy());
    let send = || {
        let (body, permits) = (Body::new(&dir, u64::MAX, 0), Arc::new(NoPermits));
        uploads.send(&origin, copy, SIZE, body, permits)
    };
    let (one, other) = tokio::join!(send(), send());
    let mut outcomes = [one.unwrap().outcome, other.unwrap().outcome];
    outcomes.sort_by_key(|outcome| *outcome == UploadOutcome::AlreadyPresent);
    let expected = [UploadOutcome::Stored, UploadOutcome::AlreadyPresent];
    assert_eq!(outcomes, expected);
    assert!(uploads.is_empty());
}

/// Places that nobody gets: a store waits in its first part.
#[derive(Debug)]
struct NoPlace;

impl PartPermits for NoPlace {
    type Permit = ();

    async fn acquire(&self) {
        std::future::pending::<()>().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_that_is_given_up_ends_with_its_parts() {
    let (dir, origin, uploads) = bed();
    let copy = PhysicalCopy::new(name(), copy());
    let key = copy.key();
    let open = || {
        std::fs::read_dir(dir.path().join(".uploads"))
            .map(|entries| entries.count())
            .unwrap_or(0)
    };
    // One that stopped.
    let body = Body::new(&dir, PART, 1);
    uploads
        .send(&origin, copy, SIZE, body, Arc::new(NoPermits))
        .await
        .unwrap_err();
    let known = Arc::clone(&uploads.open.lock()[&key]);
    let id = known.upload.lock().await.clone().unwrap();
    assert!(origin.list_parts(&key, &id.id).await.unwrap().is_some());
    assert!(
        uploads
            .give_up(&origin, slice::from_ref(&key))
            .await
            .is_empty()
    );
    assert!(origin.list_parts(&key, &id.id).await.unwrap().is_none());
    assert_eq!(open(), 0);

    // One that runs: its store ends, though nothing it waits for ever comes.
    let body = Body::new(&dir, u64::MAX, 0);
    let running = uploads.send(&origin, copy, SIZE, body, Arc::new(NoPlace));
    let ending = async {
        loop {
            let begun = uploads.open.lock().get(&key).cloned();
            if begun.is_some() && open() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        uploads.give_up(&origin, slice::from_ref(&key)).await
    };
    let (sent, left) = tokio::join!(running, ending);
    assert!(sent.is_err());
    assert!(left.is_empty());
    assert_eq!(open(), 0);
    assert!(uploads.is_empty());
    // A key that nobody stored is nothing to give up.
    assert!(uploads.give_up(&origin, &[key]).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_upload_that_nobody_asks_for_ends_after_a_day() {
    let (dir, origin, uploads) = bed();
    let copy = PhysicalCopy::new(name(), copy());
    let body = Body::new(&dir, PART, 1);
    uploads
        .send(&origin, copy, SIZE, body, Arc::new(NoPermits))
        .await
        .unwrap_err();
    uploads.sweep(&origin).await;
    assert_eq!(uploads.len(), 1);
    tokio::time::advance(KEPT).await;
    uploads.sweep(&origin).await;
    assert!(uploads.is_empty());
}
