use sha2::{Digest, Sha256};

use super::{ContentStore, PENDING_BYTES};

fn store() -> (tempfile::TempDir, ContentStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ContentStore::create(&dir.path().join("spill")).unwrap();
    (dir, store)
}

#[test]
fn stored_bytes_read_back_whether_buffered_or_flushed() {
    let (_dir, mut store) = store();
    let small = store.store_bytes(b"hello").unwrap();
    let big: Vec<u8> = (0..(PENDING_BYTES * 2 + 77))
        .map(|i| (i % 251) as u8)
        .collect();
    let large = store.store(&mut big.as_slice(), big.len() as u64).unwrap();
    let tail = store.store_bytes(b"tail").unwrap();

    assert_eq!(store.read_all(&small, 16).unwrap(), b"hello");
    assert_eq!(store.read_all(&tail, 16).unwrap(), b"tail");
    let mut back = vec![0u8; big.len()];
    store.read_at(&large, 0, &mut back).unwrap();
    assert_eq!(back, big);
    assert_eq!(large.digest(), &<[u8; 32]>::from(Sha256::digest(&big)));
    assert_eq!(large.size(), big.len() as u64);

    // A read that spans the flushed file and the pending buffer.
    let mut part = vec![0u8; 100];
    store
        .read_at(&large, big.len() as u64 - 100, &mut part)
        .unwrap();
    assert_eq!(part, big[big.len() - 100..]);
}

#[test]
fn a_short_stream_refuses_the_entry() {
    let (_dir, mut store) = store();
    let error = store.store(&mut &b"abc"[..], 10).unwrap_err();
    assert!(error.to_string().contains("7 bytes before"), "{error}");
}

#[test]
fn reads_past_the_content_are_refused() {
    let (_dir, mut store) = store();
    let content = store.store_bytes(b"abcdef").unwrap();
    let mut buf = [0u8; 4];
    assert!(store.read_at(&content, 3, &mut buf).is_err());
    assert!(store.read_all(&content, 3).is_err());
}

#[test]
fn copy_to_writes_every_byte() {
    let (dir, mut store) = store();
    let data: Vec<u8> = (0..3_000_000u32).map(|i| (i * 7) as u8).collect();
    let content = store.store_bytes(&data).unwrap();
    let mut out = Vec::new();
    store.copy_to(&content, &mut out, dir.path()).unwrap();
    assert_eq!(out, data);
}

#[test]
fn the_spill_file_is_created_new() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spill");
    std::fs::write(&path, b"x").unwrap();
    assert!(ContentStore::create(&path).is_err());
}
