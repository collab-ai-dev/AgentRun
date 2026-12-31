use super::*;

fn digest(n: u8) -> ObjectDigest {
    ObjectDigest::of_bytes(&[n])
}

#[test]
fn a_manifest_is_stated_once_any_of_its_objects_is_complete_in_a_directory() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let complete = |dir: &Path, object: ObjectDigest| {
        std::fs::write(dir.join(ObjectName::Content(object).to_string()), b"x").unwrap();
    };
    complete(second.path(), digest(11));
    // A name that is a directory is not a complete object.
    std::fs::create_dir(
        first
            .path()
            .join(ObjectName::Content(digest(21)).to_string()),
    )
    .unwrap();
    let entries = vec![
        (digest(1), vec![digest(10), digest(11)]),
        (digest(2), vec![digest(21)]),
        (digest(3), vec![digest(11)]),
    ];
    let dirs = vec![first.path().to_owned(), second.path().to_owned()];
    let mut want = vec![digest(1), digest(3)];
    want.sort();
    assert_eq!(held_complete(&entries, &dirs), want);
}

#[test]
fn a_node_that_holds_more_than_a_statement_names_states_each_of_them_in_turn() {
    let held = |manifests: usize| Held {
        manifests: (0..manifests as u32)
            .map(|n| ObjectDigest::of_bytes(&n.to_le_bytes()))
            .collect(),
        ..Held::default()
    };
    let all = held(MAX_INVENTORY_MANIFESTS);
    let statement = all.statement(7);
    assert_eq!(statement.manifests, all.manifests);
    assert!(!statement.truncated);

    let more = held(3_000);
    let mut stated = std::collections::BTreeSet::new();
    // Each is named again within the time its last statement is valid: four statements of 30 s.
    for turn in 100..106 {
        let statement = more.statement(turn);
        assert_eq!(statement.manifests.len(), MAX_INVENTORY_MANIFESTS);
        assert!(statement.truncated);
        stated.extend(statement.manifests);
    }
    assert_eq!(stated.len(), 3_000);
}

#[test]
fn a_statement_binds_the_roots_it_names() {
    let tenant = agentrun_identity::TenantId::parse("t0a1b2c3").unwrap();
    let roots: Vec<_> = (0..1_500u32)
        .map(|n| {
            let digest = ObjectDigest::of_bytes(&n.to_le_bytes());
            (digest, (ArtifactId::new_v7(false, tenant), digest))
        })
        .collect();
    let held = Held {
        roots,
        ..Held::default()
    };
    for turn in 0..3 {
        let statement = held.statement(turn);
        assert_eq!(statement.roots.len(), MAX_INVENTORY_MANIFESTS);
        let bound: std::collections::BTreeSet<_> = statement.bindings.values().copied().collect();
        assert_eq!(bound, statement.roots.into_iter().collect());
    }
}

/// The stored root of the vectors.
fn vector_root() -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/vectors/artifacts/root.valid.bin"),
    )
    .unwrap()
}

#[test]
fn chain_documents_and_roots_are_told_from_the_objects_beside_them_and_each_root_binds_its_artifact()
 {
    let documents = tempfile::tempdir().unwrap();
    let roots = tempfile::tempdir().unwrap();
    let named = |dir: &Path, bytes: &[u8]| {
        let digest = ObjectDigest::of_bytes(bytes);
        std::fs::write(dir.join(digest.to_string()), bytes).unwrap();
        digest
    };
    let chain = crate::testkit::memory_chain(1);
    let document = named(documents.path(), chain.text.as_bytes());
    // An object beside it, and a file that does not hash to its name.
    named(documents.path(), b"not a document");
    std::fs::write(
        documents
            .path()
            .join(ObjectDigest::of_bytes(b"other").to_string()),
        chain.text.as_bytes(),
    )
    .unwrap();
    let stored = vector_root();
    let root = agentrun_artifact_format::root_name(&stored);
    std::fs::write(roots.path().join(root.to_string()), &stored).unwrap();
    named(roots.path(), b"no root");
    let decoded = PublicationRoot::decode(&stored).unwrap();

    let dirs = [documents.path().to_path_buf()];
    let root_dirs = [roots.path().to_path_buf()];
    let bound = (
        decoded.root().artifact_id,
        ObjectDigest::of_bytes(decoded.root().manifest.bytes()),
    );
    let (mut looks, mut root_looks) = (DocumentLooks::default(), RootLooks::default());
    assert_eq!(looks.look(&dirs), vec![document]);
    assert_eq!(root_looks.look(&root_dirs), BTreeMap::from([(root, bound)]));

    // What goes is forgotten, and what comes back is found again.
    std::fs::remove_file(documents.path().join(document.to_string())).unwrap();
    assert!(looks.look(&dirs).is_empty());
    named(documents.path(), chain.text.as_bytes());
    assert_eq!(looks.look(&dirs), vec![document]);
    std::fs::remove_file(roots.path().join(root.to_string())).unwrap();
    assert!(root_looks.look(&root_dirs).is_empty());
}

#[test]
fn a_look_for_documents_reads_the_first_bytes_of_every_other_object_and_only_once() {
    let store = tempfile::tempdir().unwrap();
    for n in 0..40u8 {
        let bytes = vec![n; 256 * 1024];
        let digest = ObjectDigest::of_bytes(&bytes);
        std::fs::write(store.path().join(digest.to_string()), bytes).unwrap();
    }
    let chain = crate::testkit::memory_chain(1);
    let document = ObjectDigest::of_bytes(chain.text.as_bytes());
    std::fs::write(store.path().join(document.to_string()), &chain.text).unwrap();
    let dirs = [store.path().to_path_buf()];
    let mut looks = DocumentLooks::default();
    assert_eq!(looks.look(&dirs), vec![document]);
    let read = looks.bytes_read();
    assert_eq!(read, (40 * DOCUMENT_START.len() + chain.text.len()) as u64);
    assert_eq!(looks.look(&dirs), vec![document]);
    assert_eq!(looks.bytes_read(), read);
}

#[test]
fn both_kinds_of_chain_document_start_as_the_look_expects() {
    let memory = crate::testkit::memory_chain(1).text;
    let (disk, _) = crate::testkit::disk_chain(2 << 20, &[]);
    for document in [memory, disk] {
        assert!(
            document.as_bytes().starts_with(DOCUMENT_START),
            "{document}"
        );
    }
}

/// A look costs a node that holds much a `stat` for each object: while nothing came or went, the last
/// one stands.
#[tokio::test(start_paused = true)]
async fn directories_that_did_not_change_are_not_looked_through_again() {
    let dir = tempfile::tempdir().unwrap();
    let (kept, gone) = (dir.path().join("objects"), dir.path().join("absent"));
    std::fs::create_dir(&kept).unwrap();
    let dirs = [kept.clone(), gone.clone()];
    let changed = |long: Duration| {
        let at = std::time::SystemTime::now() - long;
        std::fs::File::open(&kept)
            .unwrap()
            .set_modified(at)
            .unwrap();
    };
    // A name that comes within the tick of the last change does not show.
    changed(Duration::ZERO);
    assert!(!Seen::now(&dirs).says_the_same(&Seen::now(&dirs)));
    changed(TIME_SETTLES * 2);
    let seen = Seen::now(&dirs);
    assert!(seen.says_the_same(&Seen::now(&dirs)));
    assert!(!Seen::default().says_the_same(&Seen::now(&dirs)));

    std::fs::write(kept.join("object"), b"").unwrap();
    assert!(!seen.says_the_same(&Seen::now(&dirs)));
    changed(TIME_SETTLES * 2);
    let seen = Seen::now(&dirs);
    std::fs::create_dir(&gone).unwrap();
    assert!(!seen.says_the_same(&Seen::now(&dirs)), "one that came");
    std::fs::remove_dir(&gone).unwrap();
    assert!(seen.says_the_same(&Seen::now(&dirs)));
    tokio::time::advance(LOOK_AGAIN).await;
    assert!(!seen.says_the_same(&Seen::now(&dirs)), "a minute later");
}
