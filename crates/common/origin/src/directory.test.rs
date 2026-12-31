use std::time::Duration;

use bytes::Bytes;

use super::*;
use crate::Fault;
use crate::origin::{CompleteOutcome, DeleteOutcome, PutOutcome, ReadBounds};

const BOUNDS: ReadBounds = ReadBounds {
    timeout: Duration::from_secs(5),
    deadline: None,
};

fn origin() -> (tempfile::TempDir, DirectoryOrigin) {
    let dir = tempfile::tempdir().unwrap();
    let origin = DirectoryOrigin::new("drill", dir.path()).unwrap();
    (dir, origin)
}

const KEY: &str = "objects/sha256:aa.0192f1c0a0b07000800000000000000a";

#[tokio::test]
async fn a_put_stores_once_and_never_overwrites() {
    let (_dir, origin) = origin();
    assert_eq!(origin.head(KEY).await.unwrap(), None);
    let first = Bytes::from_static(b"first bytes");
    assert_eq!(
        origin.put(KEY, first.clone()).await.unwrap(),
        PutOutcome::Stored
    );
    assert_eq!(
        origin.put(KEY, Bytes::from_static(b"other")).await.unwrap(),
        PutOutcome::AlreadyPresent
    );
    let meta = origin.head(KEY).await.unwrap().unwrap();
    assert_eq!(meta.size, first.len() as u64);
    assert!(meta.etag.is_some() && meta.last_modified.is_some());
    let whole = origin.read_whole(KEY, 11, BOUNDS).await.unwrap();
    assert_eq!(whole.len(), 11);
    assert!(origin.read_whole(KEY, 10, BOUNDS).await.is_err());
    let mut range = origin.read_range(KEY, 6, 5, BOUNDS).await.unwrap();
    assert_eq!(range.collect().await.unwrap(), Bytes::from_static(b"bytes"));
    // No staging file is left behind.
    assert_eq!(
        std::fs::read_dir(origin.root().join(STAGING))
            .unwrap()
            .count(),
        0
    );
}

#[tokio::test]
async fn reads_outside_the_object_or_of_an_absent_key_are_not_here() {
    let (_dir, origin) = origin();
    origin
        .put(KEY, Bytes::from_static(b"0123456789"))
        .await
        .unwrap();
    for (offset, length) in [(5, 6), (10, 1), (0, 0), (u64::MAX, 2)] {
        let error = origin
            .read_range(KEY, offset, length, BOUNDS)
            .await
            .unwrap_err();
        assert_eq!(error.fault(), Fault::NotHere, "{offset}+{length}");
        assert_eq!(error.status(), Some(416));
    }
    let missing = "objects/sha256:bb.0192f1c0a0b07000800000000000000a";
    let error = origin.read_range(missing, 0, 1, BOUNDS).await.unwrap_err();
    assert_eq!(error.status(), Some(404));
    assert_eq!(error.fault(), Fault::NotHere);
}

#[tokio::test]
async fn keys_that_leave_the_root_are_refused() {
    let (_dir, origin) = origin();
    for bad in [
        "",
        "/abs",
        "objects//x",
        "objects/../x",
        "../x",
        "./x",
        ".uploads/x",
        ".staging/x",
        "objects/a\\b",
    ] {
        assert!(origin.path_of(bad).is_err(), "{bad:?}");
        assert!(origin.head(bad).await.is_err(), "{bad:?}");
    }
    // A dot inside a deeper segment is a name, not a reserved tree.
    assert!(origin.path_of("objects/.hidden").is_ok());
}

#[tokio::test]
async fn a_multipart_upload_completes_from_its_parts_in_order() {
    let (_dir, origin) = origin();
    let upload = origin.create_upload(KEY).await.unwrap();
    let t2 = origin
        .upload_part(KEY, &upload, 2, Bytes::from_static(b"world"))
        .await
        .unwrap();
    let t1 = origin
        .upload_part(KEY, &upload, 1, Bytes::from_static(b"hello "))
        .await
        .unwrap();
    let parts = origin.list_parts(KEY, &upload).await.unwrap().unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!((parts[0].number, parts[0].size), (1, 6));
    assert_eq!((parts[1].number, parts[1].size), (2, 5));
    // A completion that names a tag the upload does not hold is refused.
    let wrong = origin
        .complete_upload(KEY, &upload, &[(1, t1.clone()), (2, "00000000".to_owned())])
        .await
        .unwrap_err();
    assert_eq!(wrong.status(), Some(400));
    // Parts out of order are refused.
    let unordered = origin
        .complete_upload(KEY, &upload, &[(2, t2.clone()), (1, t1.clone())])
        .await;
    assert!(unordered.is_err());
    let done = origin
        .complete_upload(KEY, &upload, &[(1, t1.clone()), (2, t2.clone())])
        .await
        .unwrap();
    assert_eq!(done, CompleteOutcome::Stored);
    let mut all = origin.read_range(KEY, 0, 11, BOUNDS).await.unwrap();
    assert_eq!(
        all.collect().await.unwrap(),
        Bytes::from_static(b"hello world")
    );
    // The upload is gone: a second completion finds it vanished, its listing finds nothing.
    assert_eq!(
        origin
            .complete_upload(KEY, &upload, &[(1, t1), (2, t2)])
            .await
            .unwrap(),
        CompleteOutcome::Vanished
    );
    assert_eq!(origin.list_parts(KEY, &upload).await.unwrap(), None);
}

#[tokio::test]
async fn a_part_sent_again_replaces_the_earlier_one() {
    let (_dir, origin) = origin();
    let upload = origin.create_upload(KEY).await.unwrap();
    origin
        .upload_part(KEY, &upload, 1, Bytes::from_static(b"torn"))
        .await
        .unwrap();
    let tag = origin
        .upload_part(KEY, &upload, 1, Bytes::from_static(b"whole part"))
        .await
        .unwrap();
    let parts = origin.list_parts(KEY, &upload).await.unwrap().unwrap();
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].size, 10);
    assert_eq!(parts[0].tag, tag);
}

#[tokio::test]
async fn an_upload_is_bound_to_its_key_and_aborts_cleanly() {
    let (_dir, origin) = origin();
    let upload = origin.create_upload(KEY).await.unwrap();
    let other = "objects/sha256:cc.0192f1c0a0b07000800000000000000a";
    assert_eq!(origin.list_parts(other, &upload).await.unwrap(), None);
    let error = origin
        .upload_part(other, &upload, 1, Bytes::from_static(b"x"))
        .await
        .unwrap_err();
    assert_eq!(error.status(), Some(404));
    assert_eq!(origin.list_parts(KEY, "../../etc").await.unwrap(), None);
    origin.abort_upload(KEY, &upload).await.unwrap();
    origin.abort_upload(KEY, &upload).await.unwrap();
    assert_eq!(origin.list_parts(KEY, &upload).await.unwrap(), None);
    let bad_number = origin.create_upload(KEY).await.unwrap();
    assert!(
        origin
            .upload_part(KEY, &bad_number, 0, Bytes::from_static(b"x"))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_completion_onto_a_stored_key_answers_already_present() {
    let (_dir, origin) = origin();
    let upload = origin.create_upload(KEY).await.unwrap();
    let tag = origin
        .upload_part(KEY, &upload, 1, Bytes::from_static(b"late"))
        .await
        .unwrap();
    origin.put(KEY, Bytes::from_static(b"early")).await.unwrap();
    assert_eq!(
        origin
            .complete_upload(KEY, &upload, &[(1, tag)])
            .await
            .unwrap(),
        CompleteOutcome::AlreadyPresent
    );
    let mut bytes = origin.read_range(KEY, 0, 5, BOUNDS).await.unwrap();
    assert_eq!(bytes.collect().await.unwrap(), Bytes::from_static(b"early"));
}

#[tokio::test]
async fn deletes_are_conditional_and_absent_keys_succeed() {
    let (_dir, origin) = origin();
    assert_eq!(
        origin.delete(KEY, None).await.unwrap(),
        DeleteOutcome::Absent
    );
    origin.put(KEY, Bytes::from_static(b"x")).await.unwrap();
    let tag = origin.head(KEY).await.unwrap().unwrap().etag.unwrap();
    assert_eq!(
        origin.delete(KEY, Some("\"other\"")).await.unwrap(),
        DeleteOutcome::NotDeleted
    );
    assert!(origin.head(KEY).await.unwrap().is_some());
    assert_eq!(
        origin.delete(KEY, Some(&tag)).await.unwrap(),
        DeleteOutcome::Deleted
    );
    assert_eq!(origin.head(KEY).await.unwrap(), None);
    assert_eq!(
        origin.delete(KEY, Some(&tag)).await.unwrap(),
        DeleteOutcome::Absent
    );
}

#[tokio::test]
async fn a_listing_finds_stored_keys_in_order_and_pages() {
    let (_dir, origin) = origin();
    let mut keys = Vec::new();
    for i in 0..1005u32 {
        let key = format!("objects/sha256:{i:04}.0192f1c0a0b07000800000000000000a");
        keys.push(key);
    }
    for key in &keys {
        std::fs::create_dir_all(origin.root().join("objects")).unwrap();
        std::fs::write(origin.path_of(key).unwrap(), b"x").unwrap();
    }
    origin
        .put(
            "roots/sha256:ff.0192f1c0a0b07000800000000000000a",
            Bytes::from_static(b"r"),
        )
        .await
        .unwrap();
    // An open upload is never listed.
    origin.create_upload(KEY).await.unwrap();
    let first = origin.list("objects/", None).await.unwrap();
    assert_eq!(first.objects.len(), 1000);
    assert_eq!(first.objects[0].key, keys[0]);
    let next = first.next.clone().unwrap();
    let second = origin
        .list("objects/", Some(ListFrom::Page(&next)))
        .await
        .unwrap();
    assert_eq!(second.objects.len(), 5);
    assert_eq!(second.next, None);
    assert_eq!(second.objects[4].key, keys[1004]);
    let from = Some(ListFrom::After(&keys[1000]));
    let rest = origin.list("objects/", from).await.unwrap();
    assert_eq!(rest.objects, second.objects[1..]);
    let roots = origin.list("roots/", None).await.unwrap();
    assert_eq!(roots.objects.len(), 1);
    assert_eq!(roots.objects[0].size, 1);
    let everything = origin.list("", None).await.unwrap();
    assert!(everything.objects.iter().all(|o| !o.key.starts_with('.')));
}

/// A node on a shared directory has the counts of one on a store. Other tests of the process count
/// too, so what is judged is that each request moves its own.
#[tokio::test]
async fn every_request_is_counted_by_how_it_ended() {
    let (dir, origin) = origin();
    origin
        .put(KEY, Bytes::from_static(b"0123456789"))
        .await
        .unwrap();
    let count = |outcome| METRICS.requests_total.get(outcome);
    let before = count(RequestOutcome::Answered);
    origin.read_range(KEY, 0, 4, BOUNDS).await.unwrap();
    assert!(count(RequestOutcome::Answered) > before);
    let before = count(RequestOutcome::Answered);
    assert!(origin.list_parts(KEY, "00").await.unwrap().is_none());
    assert!(
        count(RequestOutcome::Answered) > before,
        "an upload that is gone"
    );
    // A key that is a directory can be opened and not read.
    std::fs::create_dir_all(dir.path().join("objects/taken")).unwrap();
    let before = count(RequestOutcome::Failed);
    assert!(
        origin
            .read_whole("objects/taken", 10, BOUNDS)
            .await
            .is_err()
    );
    assert!(count(RequestOutcome::Failed) > before);
}
