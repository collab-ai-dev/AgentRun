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
    let (held, truncated) = held_complete(&entries, &dirs);
    let mut want = vec![digest(1), digest(3)];
    want.sort();
    assert_eq!((held, truncated), (want, false));
}

#[test]
fn an_inventory_names_at_most_1024_manifests_and_says_it_is_truncated() {
    let dir = tempfile::tempdir().unwrap();
    let object = digest(0);
    std::fs::write(
        dir.path().join(ObjectName::Content(object).to_string()),
        b"x",
    )
    .unwrap();
    let entries: Vec<_> = (0..1100u32)
        .map(|n| (ObjectDigest::of_bytes(&n.to_le_bytes()), vec![object]))
        .collect();
    let (held, truncated) = held_complete(&entries, &[dir.path().to_owned()]);
    assert_eq!(held.len(), MAX_INVENTORY_MANIFESTS);
    assert!(truncated);
    assert!(held.windows(2).all(|pair| pair[0] < pair[1]));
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

    let mut held = NamedHeld::default();
    let found = held.look(
        Some(&[documents.path().to_path_buf()]),
        &[roots.path().to_path_buf()],
    );
    assert_eq!(found.documents, vec![document]);
    assert_eq!(found.roots, vec![root]);
    assert_eq!(
        found.bindings,
        BTreeMap::from([(
            decoded.root().artifact_id,
            ObjectDigest::of_bytes(decoded.root().manifest.bytes())
        )])
    );
    assert!(!found.truncated);

    // What goes is forgotten.
    std::fs::remove_file(documents.path().join(document.to_string())).unwrap();
    let found = held.look(
        Some(&[documents.path().to_path_buf()]),
        &[roots.path().to_path_buf()],
    );
    assert!(found.documents.is_empty());
    assert_eq!(found.roots, vec![root]);
    // A look at the roots alone keeps the documents' last stand.
    named(documents.path(), chain.text.as_bytes());
    assert!(
        held.look(None, &[roots.path().to_path_buf()])
            .documents
            .is_empty()
    );
    assert_eq!(
        held.look(Some(&[documents.path().to_path_buf()]), &[])
            .documents,
        vec![document]
    );
}
