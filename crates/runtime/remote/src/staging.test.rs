use std::path::Path;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_remote_reads::CHUNK;

use super::{PublishError, STAGING_DIR, Staging, copying_mark};
use crate::testkit::content;

fn digest_of(bytes: &[u8]) -> ObjectDigest {
    let ObjectName::Content(digest) = content(bytes) else {
        unreachable!()
    };
    digest
}

fn claim(path: &Path, size: usize) -> Option<Staging> {
    Staging::claim(path, size as u64, true).unwrap()
}

#[test]
fn a_staged_file_has_one_writer_and_the_next_resumes_from_its_whole_chunks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STAGING_DIR).join("object");
    let target = dir.path().join("object");
    let bytes: Vec<u8> = (0..3 * CHUNK as usize + 17)
        .map(|i| (i % 251) as u8)
        .collect();
    let mut first = claim(&path, bytes.len()).unwrap();
    assert!(claim(&path, bytes.len()).is_none(), "it has a writer");
    first.append(&bytes[..CHUNK as usize + 5]).unwrap();
    drop(first);

    let mut second = claim(&path, bytes.len()).unwrap();
    assert_eq!(second.whole, CHUNK, "the half chunk is not taken up");
    second.append(&bytes[CHUNK as usize..]).unwrap();
    assert!(second.publish(&target, digest_of(&bytes)).is_ok());
    assert_eq!(std::fs::read(&target).unwrap(), bytes);
    assert!(!path.exists());

    // Bytes that do not hash to the digest leave no file to resume from.
    let mut bad = claim(&path, 4).unwrap();
    bad.append(b"evil").unwrap();
    let ended = bad.publish(&target, digest_of(b"good"));
    assert!(matches!(ended, Err(PublishError::Digest)));
    assert!(!path.exists());
    assert_eq!(std::fs::read(&target).unwrap(), bytes);

    // Nor does a whole copy that nobody checked.
    let mut unchecked = claim(&path, bytes.len()).unwrap();
    unchecked.append(&bytes).unwrap();
    unchecked.mark_copying().unwrap();
    drop(unchecked);
    let after = claim(&path, bytes.len()).unwrap();
    assert_eq!(after.whole, 0);
    assert!(!copying_mark(&path).exists());
    after.discard();
    assert!(!path.exists());
}

/// A writer that opened the file before the last one gave it its name holds a lock on the stored
/// object, not on a staged file: it must not write there.
#[test]
fn writers_that_meet_never_write_into_a_published_object() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(STAGING_DIR).join("object");
    let target = dir.path().join("object");
    let bytes: Vec<u8> = (0..2 * CHUNK as usize).map(|i| (i % 249) as u8).collect();
    let digest = digest_of(&bytes);
    let published = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let mut rounds = 0;
                while rounds < 50 {
                    let Some(mut staging) = claim(&path, bytes.len()) else {
                        std::thread::yield_now();
                        continue;
                    };
                    rounds += 1;
                    let from = staging.whole as usize;
                    for piece in bytes[from..].chunks(CHUNK as usize) {
                        staging.append(piece).unwrap();
                    }
                    assert!(staging.publish(&target, digest).is_ok());
                    published.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    // The name in the store stands for the whole object at every moment.
                    assert!(std::fs::read(&target).unwrap() == bytes);
                }
            });
        }
    });
    assert_eq!(published.into_inner(), 200);
}
