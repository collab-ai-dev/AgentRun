//! A volume over a real S3 server, which the caller starts: what it signs, how it pages, tags and
//! judges a condition is its own, and the other tests' store is this crate's.

use super::*;

fn real(name: &str) -> String {
    let name = format!("AGENTRUN_TEST_S3_{name}");
    std::env::var(&name).unwrap_or_else(|_| panic!("{name} is not set"))
}

fn real_store() -> Store {
    let spec = StoreSpec {
        endpoint: real("ENDPOINT"),
        region: None,
        product: None,
        bucket: real("BUCKET"),
        prefix: "team/".into(),
    };
    let credential = format!(
        "access_key_id={}\nsecret_access_key={}\n",
        real("ACCESS_KEY"),
        real("SECRET_KEY")
    );
    Store::open(&spec, Some(&Secret::new(credential))).unwrap()
}

/// A server of the volume, with a cache of its own.
async fn server(dir: &tempfile::TempDir, session: &str) -> Volume {
    let settings = VolumeSettings {
        boot: "boot-1".into(),
        cookie: Some(1),
        fsid: 9,
        session: session.into(),
        keep_free_bytes: Some(0),
        uploads: Arc::new(Semaphore::new(16)),
        ..VolumeSettings::new(dir.path().join(session), dir.path().join("lost"))
    };
    Volume::open(real_store(), settings).await.unwrap().0
}

async fn put(volume: &Volume, dir: u64, name: &str, bytes: &[u8]) -> u64 {
    let how = CreateHow::Unchecked(cut_to(0));
    let id = volume.create(dir, name, how, ROOT_CALLER).await.unwrap();
    for (at, piece) in bytes.chunks(1 << 20).enumerate() {
        volume.write(id, (at as u64) << 20, piece).await.unwrap();
    }
    id
}

async fn stored(volume: &Volume, what: &str) {
    let flushed = volume.flush(true).await;
    assert_eq!(flushed.owed, 0, "the store took {what}: {flushed:?}");
}

async fn names(volume: &Volume, dir: u64) -> BTreeSet<String> {
    let (entries, eof) = volume.read_dir(dir, 2, usize::MAX).await.unwrap();
    assert!(eof);
    entries.into_iter().map(|entry| entry.name).collect()
}

#[tokio::test]
#[ignore = "needs an S3 server and an empty bucket of it, named by AGENTRUN_TEST_S3_ENDPOINT, _BUCKET, _ACCESS_KEY and _SECRET_KEY"]
async fn a_real_store_gives_back_what_two_servers_wrote() {
    // More than one page of a listing, and more than one part of an upload.
    const MANY: usize = 1_100;
    const LARGE: usize = 20 << 20;
    let dir = tempfile::tempdir().unwrap();
    let one = server(&dir, "one").await;
    assert!(
        names(&one, ROOT).await.is_empty(),
        "the bucket is not empty"
    );
    let many = one.mkdir(ROOT, "many", set(), ROOT_CALLER).await.unwrap();
    for at in 0..MANY {
        put(&one, many, &format!("f{at:04}"), at.to_string().as_bytes()).await;
    }
    let large: Vec<u8> = (0..LARGE as u32 / 4)
        .flat_map(|word| word.wrapping_mul(0x9e37_79b9).to_le_bytes())
        .collect();
    put(&one, ROOT, "large.bin", &large).await;
    one.mkdir(ROOT, "empty", set(), ROOT_CALLER).await.unwrap();
    // More directories than a page has, each with more than a marker.
    let dirs = one.mkdir(ROOT, "dirs", set(), ROOT_CALLER).await.unwrap();
    for at in 0..MANY {
        let name = format!("d{at:04}");
        let dir = one.mkdir(dirs, &name, set(), ROOT_CALLER).await.unwrap();
        put(&one, dir, "file", name.as_bytes()).await;
    }
    // Names that a signature must spell as the store does.
    let odd = ["ä b+c%2F&=.txt", "'(q)*~!$,;:@", "what?#[x]\\", "<&\">"];
    stored(&one, "the files").await;
    for name in odd {
        put(&one, ROOT, name, name.as_bytes()).await;
        stored(&one, name).await;
    }
    assert_eq!(
        one.refresh(true).await.unwrap(),
        0,
        "its own uploads are no news"
    );

    let two = server(&dir, "two").await;
    assert_eq!(names(&two, path(&two, "many").unwrap()).await.len(), MANY);
    let dirs = path(&two, "dirs").unwrap();
    assert_eq!(names(&two, dirs).await.len(), MANY);
    for at in [0, 498, 499, 500, 999, MANY - 1] {
        let name = format!("d{at:04}");
        let dir = two.lookup(dirs, &name).unwrap();
        let file = two.find(dir, "file").await.unwrap();
        assert_eq!(read_all(&two, file).await, name.as_bytes());
        // As a name of a directory that is too wide to list.
        let probed = two.probe(dirs, &name).await;
        assert_eq!(probed, Ok(Some(Some(dir))));
        assert_eq!(two.probe(dirs, &name[..4]).await, Ok(Some(None)));
    }
    assert_eq!(names(&two, ROOT).await, names(&one, ROOT).await);
    for at in [0, 999, MANY - 1] {
        let id = path(&two, &format!("many/f{at:04}")).unwrap();
        assert_eq!(read_all(&two, id).await, at.to_string().as_bytes());
    }
    for name in odd {
        let id = two.lookup(ROOT, name).unwrap();
        assert_eq!(read_all(&two, id).await, name.as_bytes(), "{name}");
    }
    let id = path(&two, "large.bin").unwrap();
    for offset in [0, 9 << 20, LARGE - 4_096] {
        let (read, _) = two.read(id, offset as u64, 4_096).await.unwrap();
        assert_eq!(read, large[offset..offset + 4_096]);
    }

    // A rename of a file that the cache lacks, and a write into it: the store copies the rest.
    put(&one, ROOT, "first.bin", &large).await;
    stored(&one, "another file").await;
    let lean = server(&dir, "lean").await;
    lean.rename(ROOT, "first.bin", ROOT, "second.bin")
        .await
        .unwrap();
    stored(&lean, "a rename").await;
    assert_eq!(lean.cached_bytes(), 0, "the store copies parts");
    let second = path(&lean, "second.bin").unwrap();
    lean.write(second, 17 << 20, b"changed").await.unwrap();
    stored(&lean, "a write").await;
    assert_eq!(lean.cached_bytes(), 4 << 20, "the store copies the others");
    one.refresh(true).await.unwrap();
    assert_eq!(path(&one, "first.bin"), Err(Status::NoEnt));
    let mut want = large.clone();
    want[17 << 20..(17 << 20) + 7].copy_from_slice(b"changed");
    assert!(read_all(&one, path(&one, "second.bin").unwrap()).await == want);
    one.remove(ROOT, "second.bin").await.unwrap();

    // A rename, a cut and a removal, as another server sees them.
    one.rename(ROOT, "large.bin", many, "moved.bin")
        .await
        .unwrap();
    let moved = path(&one, "many/moved.bin").unwrap();
    one.set_attributes(moved, cut_to(5 << 20), None)
        .await
        .unwrap();
    one.remove(many, "f0000").await.unwrap();
    one.rmdir(ROOT, "empty").await.unwrap();
    stored(&one, "the changes").await;
    two.refresh(true).await.unwrap();
    assert_eq!(path(&two, "large.bin"), Err(Status::NoEnt));
    assert_eq!(path(&two, "empty"), Err(Status::NoEnt));
    assert_eq!(path(&two, "many/f0000"), Err(Status::NoEnt));
    let moved = path(&two, "many/moved.bin").unwrap();
    assert_eq!(two.attributes(moved).unwrap().size, 5 << 20);
    let (read, _) = two.read(moved, 4 << 20, 4_096).await.unwrap();
    assert_eq!(read, large[4 << 20..(4 << 20) + 4_096]);

    // Both change one file: the store's version stays, and the later one is beside it.
    let theirs = path(&two, "many/f0001").unwrap();
    assert_eq!(read_all(&two, theirs).await, b"1");
    put(&one, many, "f0001", b"first").await;
    stored(&one, "the changes").await;
    two.write(theirs, 0, b"second").await.unwrap();
    stored(&two, "the changes").await;
    assert_eq!(two.conflicts(), 1, "the store judges a condition");
    one.refresh(true).await.unwrap();
    let kept = path(&one, "many/f0001").unwrap();
    assert_eq!(read_all(&one, kept).await, b"first");
    let beside = path(&one, "many/f0001.conflict-two").unwrap();
    assert_eq!(read_all(&one, beside).await, b"second");

    // A removal by a server that never saw the newer version leaves it.
    put(&two, path(&two, "many").unwrap(), "f0002", b"newer").await;
    stored(&two, "the changes").await;
    one.remove(many, "f0002").await.unwrap();
    stored(&one, "the changes").await;
    let after = server(&dir, "after").await;
    let many = path(&after, "many").unwrap();
    let left = after.find(many, "f0002").await;
    assert!(left.is_ok(), "the store judges a removal's condition");

    // The bucket is as it was found.
    for name in names(&after, many).await {
        after.remove(many, &name).await.unwrap();
    }
    after.rmdir(ROOT, "many").await.unwrap();
    let dirs = path(&after, "dirs").unwrap();
    for name in names(&after, dirs).await {
        let dir = after.lookup(dirs, &name).unwrap();
        after.remove(dir, "file").await.unwrap();
        after.rmdir(dirs, &name).await.unwrap();
    }
    after.rmdir(ROOT, "dirs").await.unwrap();
    for name in names(&after, ROOT).await {
        after.remove(ROOT, &name).await.unwrap();
    }
    stored(&after, "the changes").await;
    let last = server(&dir, "last").await;
    assert!(
        names(&last, ROOT).await.is_empty(),
        "{:?}",
        names(&last, ROOT).await
    );
}
