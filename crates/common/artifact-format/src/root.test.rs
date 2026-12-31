use agentrun_identity::{ArtifactId, ChainIdentity, CopyId, ObjectDigest};

use super::{
    AgentVersion, ChainRef, ChainedFile, Closure, CopyEntry, PublicationRoot, RawJson, RootfsBase,
    parse_hyphenated_v7, root_name,
};
use crate::error::Refusal;
use crate::manifest::{ArtifactKind, Blob, Manifest};
use crate::names::{ObjectName, SizedObject};

const COPY: &str = "01890a5d-ac96-774b-bcce-b302099a8057";

fn root(carried: &[u8]) -> PublicationRoot {
    let artifact_id = ArtifactId::parse("art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    let manifest = Manifest {
        artifact_id,
        kind: ArtifactKind::Snapshot,
        parent: None,
        blobs: vec![Blob {
            name: "memory/state".into(),
            digest: ObjectDigest::of_bytes(b"state"),
            size: 4096,
            media_type: "application/octet-stream".into(),
        }],
    }
    .freeze()
    .unwrap();
    let document = ChainIdentity::of_bytes(carried);
    let pages = ObjectName::Content(ObjectDigest::of_bytes(b"pages"));
    let bitmap = ObjectName::parse("uuid7:t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d").unwrap();
    let mut copies: Vec<CopyEntry> = [
        ObjectName::Content(ObjectDigest::from_bytes(*document.as_bytes())),
        pages,
        bitmap,
    ]
    .into_iter()
    .map(|name| CopyEntry {
        name,
        copy: parse_hyphenated_v7(COPY).unwrap(),
    })
    .collect();
    copies.sort_by_key(|a| a.name);
    PublicationRoot {
        artifact_id,
        manifest,
        template: "t0a1b2c3/python@3".into(),
        agent_version: AgentVersion { major: 1, minor: 2 },
        closure: Closure::Directory {
            manifest: "manifest.json".into(),
            memory_image: Some(ChainedFile {
                name: "memory.bin".into(),
                size: 1 << 29,
            }),
            rootfs: None,
        },
        memory_chain: Some(ChainRef {
            document,
            objects: vec![
                SizedObject {
                    name: pages,
                    size: 1 << 29,
                },
                SizedObject {
                    name: bitmap,
                    size: 32772,
                },
            ],
        }),
        rootfs_chain: None,
        rootfs_base: None,
        tools: None,
        toolkits: Some(RawJson::parse(r#"{"mounts":[{"slot":1}]}"#).unwrap()),
        image_reads: None,
        bundle: vec![SizedObject {
            name: ObjectName::Content(ObjectDigest::from_bytes(*document.as_bytes())),
            size: carried.len() as u64,
        }],
        copies,
    }
}

#[test]
fn a_root_round_trips_and_carries_its_bundle() {
    let doc = br#"{"major":2}"#;
    let root = root(doc);
    let stored = root.encode(&[doc]).unwrap();
    let decoded = PublicationRoot::decode(&stored).unwrap();
    assert_eq!(decoded.root(), &root);
    let carried: Vec<_> = decoded.carried().collect();
    assert_eq!(carried.len(), 1);
    assert_eq!(carried[0].1, doc);
    assert_eq!(decoded.body().len() + 1 + doc.len(), stored.len());
    assert_eq!(
        root_name(&stored),
        ObjectDigest::of_bytes(&stored),
        "a root's name is the SHA-256 of all its bytes"
    );
    let text = std::str::from_utf8(decoded.body()).unwrap();
    assert!(text.contains(COPY), "{text}");
}

#[test]
fn an_unnamed_object_refuses_the_root() {
    let doc = br#"{"major":2}"#;
    let mut root = root(doc);
    root.copies.remove(0);
    assert_eq!(root.encode(&[doc]).unwrap_err().refusal(), Refusal::Copies);
}

#[test]
fn copies_are_hyphenated_lower_case_uuidv7() {
    let copy = parse_hyphenated_v7(COPY).unwrap();
    assert_eq!(
        copy,
        CopyId::parse("01890a5dac96774bbcceb302099a8057").unwrap()
    );
    for bad in [
        "01890a5dac96774bbcceb302099a8057",
        "01890A5D-AC96-774B-BCCE-B302099A8057",
        "01890a5d-ac96-474b-bcce-b302099a8057",
        "01890a5d-ac96-774b-0cce-b302099a8057",
    ] {
        assert!(parse_hyphenated_v7(bad).is_none(), "{bad}");
    }
    let entry = CopyEntry {
        name: ObjectName::parse(&format!("sha256:{}", "ab".repeat(32))).unwrap(),
        copy,
    };
    assert_eq!(
        entry.object_key(),
        format!(
            "objects/sha256:{}.01890a5dac96774bbcceb302099a8057",
            "ab".repeat(32)
        )
    );
}

#[test]
fn the_body_holds_no_newline_and_the_version_comes_first() {
    let doc = b"x\ny";
    let root = root(doc);
    let stored = root.encode(&[doc]).unwrap();
    assert!(stored.starts_with(b"{\"version\":4,"));
    let decoded = PublicationRoot::decode(&stored).unwrap();
    assert_eq!(decoded.carried().next().unwrap().1, doc);
}

/// The root with an image-reads document of `reads` bytes, its copy bound.
fn with_image_reads(mut root: PublicationRoot, reads: &[u8]) -> PublicationRoot {
    let name = ObjectName::Content(ObjectDigest::of_bytes(reads));
    root.image_reads = Some(SizedObject {
        name,
        size: reads.len() as u64,
    });
    root.copies.push(CopyEntry {
        name,
        copy: parse_hyphenated_v7(COPY).unwrap(),
    });
    root.copies.sort_by_key(|a| a.name);
    root
}

#[test]
fn a_root_names_its_image_reads_after_its_toolkits_and_binds_their_copy() {
    let doc = br#"{"major":2}"#;
    let root = with_image_reads(root(doc), b"{\"major\":1}");
    let stored = root.encode(&[doc]).unwrap();
    let text = std::str::from_utf8(PublicationRoot::decode(&stored).unwrap().body())
        .unwrap()
        .to_owned();
    let toolkits = text.find("\"toolkits\":").unwrap();
    let image_reads = text.find("\"image_reads\":{\"digest\":").unwrap();
    let bundle = text.find("\"bundle\":").unwrap();
    assert!(toolkits < image_reads && image_reads < bundle, "{text}");
    assert_eq!(PublicationRoot::decode(&stored).unwrap().root(), &root);
    assert!(root.referenced().contains(&root.image_reads.unwrap().name));

    let mut unbound = root.clone();
    let name = unbound.image_reads.unwrap().name;
    unbound.copies.retain(|entry| entry.name != name);
    assert_eq!(
        unbound.encode(&[doc]).unwrap_err().refusal(),
        Refusal::Copies
    );
}

#[test]
fn a_root_without_image_reads_writes_no_key() {
    let doc = br#"{"major":2}"#;
    let mut root = root(doc);
    let stored = root.encode(&[doc]).unwrap();
    let decoded = PublicationRoot::decode(&stored).unwrap();
    let text = std::str::from_utf8(decoded.body()).unwrap();
    assert!(!text.contains("image_reads"), "{text}");
    assert_eq!(decoded.root().image_reads, None);
    // Nor does a root without toolkits: the document follows the tools directly.
    root.toolkits = None;
    let root = with_image_reads(root, b"reads");
    let stored = root.encode(&[doc]).unwrap();
    let decoded = PublicationRoot::decode(&stored).unwrap();
    let text = std::str::from_utf8(decoded.body()).unwrap();
    assert!(text.contains("\"tools\":null,\"image_reads\":{"), "{text}");
    assert_eq!(decoded.root(), &root);
}

#[test]
fn an_image_reads_document_is_never_bundled_nor_assigned_a_name() {
    let doc = br#"{"major":2}"#;
    let reads = b"{\"major\":1}";
    let mut bundled = with_image_reads(root(doc), reads);
    let named = bundled.image_reads.unwrap();
    bundled.bundle.push(named);
    let error = bundled.encode(&[doc, reads]).unwrap_err();
    assert_eq!(error.refusal(), Refusal::Invalid);
    assert!(error.to_string().contains("in the bundle"), "{error}");

    let mut assigned = root(doc);
    let name = ObjectName::parse("uuid7:t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9e").unwrap();
    assigned.image_reads = Some(SizedObject { name, size: 11 });
    assigned.copies.push(CopyEntry {
        name,
        copy: parse_hyphenated_v7(COPY).unwrap(),
    });
    assigned.copies.sort_by_key(|a| a.name);
    let error = assigned.encode(&[doc]).unwrap_err();
    assert_eq!(error.refusal(), Refusal::Invalid);
    assert!(
        error.to_string().contains("not named by its content"),
        "{error}"
    );
}

#[test]
fn a_reader_refuses_a_key_it_does_not_know_where_the_bundle_belongs() {
    let doc = br#"{"major":2}"#;
    let root = with_image_reads(root(doc), b"{\"major\":1}");
    let stored = root.encode(&[doc]).unwrap();
    let text = std::str::from_utf8(&stored).unwrap();
    // Another name in the document's place.
    let renamed = text.replacen("\"image_reads\":", "\"first_reads\":", 1);
    assert_eq!(
        PublicationRoot::decode(renamed.as_bytes())
            .unwrap_err()
            .refusal(),
        Refusal::Key
    );
    // The document after the bundle, out of its order.
    let start = text.find(",\"image_reads\":").unwrap();
    let end = start + text[start..].find("},").unwrap() + 1;
    let member = text[start..end].to_owned();
    let mut moved = text.replacen(&member, "", 1);
    let copies = moved.find(",\"copies\":").unwrap();
    moved.insert_str(copies, &member);
    assert_eq!(
        PublicationRoot::decode(moved.as_bytes())
            .unwrap_err()
            .refusal(),
        Refusal::Key
    );
}

/// The base says which layers other chains share: no origin holds its image, so the root binds no
/// copy of it.
#[test]
fn a_root_names_its_base_image_without_a_copy() {
    let mut based = root(b"{}");
    let base = RootfsBase {
        layers: 2,
        image: SizedObject {
            name: ObjectName::Content(ObjectDigest::of_bytes(b"the lowest layers")),
            size: 6 << 30,
        },
    };
    based.rootfs_chain = based.memory_chain.clone();
    based.rootfs_base = Some(base);
    assert!(!based.referenced().contains(&base.image.name));
    let stored = based.encode(&[b"{}"]).unwrap();
    let read = PublicationRoot::decode(&stored).unwrap().into_root();
    assert_eq!(read.rootfs_base, Some(base));

    let refused = |change: &dyn Fn(&mut PublicationRoot)| {
        let mut wrong = based.clone();
        change(&mut wrong);
        assert!(wrong.encode(&[b"{}"]).is_err());
    };
    refused(&|root| root.rootfs_chain = None);
    refused(&|root| root.rootfs_base = Some(RootfsBase { layers: 0, ..base }));
    refused(&|root| {
        let mut unnamed = base;
        unnamed.image.name =
            ObjectName::parse("uuid7:t0a1b2c3-01a22be779c07d9d9d9d9d9d9d9d9d9d").unwrap();
        root.rootfs_base = Some(unnamed);
    });
}

#[test]
fn a_bundle_holds_what_the_root_names_and_each_object_once() {
    let doc = br#"{"major":2}"#;
    let refused = |bundle: Vec<SizedObject>, carried: &[&[u8]]| {
        let root = PublicationRoot {
            bundle,
            ..root(doc)
        };
        let error = root.encode(carried).unwrap_err();
        assert_eq!(error.refusal(), Refusal::Invalid, "{error}");
        assert!(error.to_string().contains("a bundle of"), "{error}");
    };
    let named = root(doc).bundle[0];
    refused(vec![named, named], &[doc, doc]);
    let foreign = SizedObject {
        name: ObjectName::Content(ObjectDigest::of_bytes(b"foreign")),
        size: 7,
    };
    refused(vec![named, foreign], &[doc, b"foreign"]);
    // The manifest's blob, at its size and at another.
    let blob = |size: u64| SizedObject {
        name: ObjectName::Content(ObjectDigest::of_bytes(b"state")),
        size,
    };
    refused(vec![blob(5)], &[b"state"]);
    let whole = PublicationRoot {
        bundle: vec![blob(4096), named],
        ..root(doc)
    };
    let stored = whole.encode(&[&[0; 4096], doc]).unwrap();
    assert_eq!(PublicationRoot::decode(&stored).unwrap().root(), &whole);
}

#[test]
fn an_object_has_a_largest_size() {
    let doc = br#"{"major":2}"#;
    let sized = |size: u64| {
        let mut root = root(doc);
        root.memory_chain.as_mut().unwrap().objects[0].size = size;
        root.encode(&[doc])
    };
    sized(crate::MAX_OBJECT_BYTES).unwrap();
    let error = sized(crate::MAX_OBJECT_BYTES + 1).unwrap_err();
    assert_eq!(error.refusal(), Refusal::Size, "{error}");
}
