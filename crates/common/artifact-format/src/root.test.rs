use agentrun_identity::{ArtifactId, ChainIdentity, CopyId, ObjectDigest};

use super::{
    AgentVersion, ChainRef, ChainedFile, Closure, CopyEntry, PublicationRoot, RawJson,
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
