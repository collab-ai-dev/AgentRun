#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[tokio::test]
async fn a_directory_that_cannot_be_watched_never_wakes() {
    let dir = tempfile::tempdir().unwrap();
    let mut wake = DirWake::new(&dir.path().join("absent"), &["hints.json"]);
    assert!(!wake.watches());
    let waited = tokio::time::timeout(std::time::Duration::from_millis(50), wake.woken()).await;
    assert!(waited.is_err());
}

// inotify is Linux's: elsewhere no watch stands.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_named_file_renamed_or_written_in_wakes_and_another_does_not() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let mut wake = DirWake::new(dir.path(), &["hints.json"]);
    assert!(wake.watches());

    std::fs::write(dir.path().join("other.json"), b"{}").unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), wake.woken())
            .await
            .is_err()
    );

    std::fs::write(dir.path().join("hints.json.tmp"), b"{}").unwrap();
    std::fs::rename(
        dir.path().join("hints.json.tmp"),
        dir.path().join("hints.json"),
    )
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), wake.woken())
        .await
        .unwrap();

    std::fs::write(dir.path().join("hints.json"), b"{\"a\":1}").unwrap();
    tokio::time::timeout(Duration::from_secs(5), wake.woken())
        .await
        .unwrap();
}
