//! Every format of this crate against the `artifacts/` vectors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_artifact_format::json::Reader;
use agentrun_artifact_format::{
    ChunkRecord, DiskChainDocument, FormatError, GenerationBitmap, ImageReads, Manifest,
    MemoryChainDocument, ObjectName, PublicationRoot, root_name,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/artifacts")
        .join(name)
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(path(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn value(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap()
}

/// Drops the whitespace outside strings: a pretty vector's document as its compact text, its
/// keys in their written order.
fn compact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut in_string, mut escaped) = (false, false);
    for c in text.chars() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if !c.is_whitespace() {
            out.push(c);
        }
    }
    out
}

/// The `document` of a valid vector, compact.
fn valid_document(name: &str) -> String {
    let text = compact(std::str::from_utf8(&bytes(name)).unwrap());
    let mut r = Reader::new(text.as_bytes()).unwrap();
    let mut m = r.object().unwrap();
    r.key(&mut m, "document").unwrap();
    r.raw_value().unwrap().to_owned()
}

/// Each `(name, document)` of an invalid vector, compact, its keys in their written order.
fn invalid_documents(name: &str) -> Vec<(String, String)> {
    let text = compact(std::str::from_utf8(&bytes(name)).unwrap());
    let mut r = Reader::new(text.as_bytes()).unwrap();
    let mut out = Vec::new();
    let mut e = r.array().unwrap();
    while r.next_element(&mut e).unwrap() {
        let mut m = r.object().unwrap();
        r.key(&mut m, "name").unwrap();
        let case = r.string().unwrap();
        r.key(&mut m, "document").unwrap();
        let document = r.raw_value().unwrap().to_owned();
        r.end_object(m).unwrap();
        out.push((case, document));
    }
    assert!(!out.is_empty(), "{name} holds no case");
    out
}

#[test]
fn chunk_records() {
    let chunk = bytes("chunk-record.chunk.bin");
    let valid: [u8; 8] = bytes("chunk-record.valid.bin").try_into().unwrap();
    let record = ChunkRecord::decode(&valid).unwrap();
    record.check(&chunk).unwrap();
    assert!(record.is_present());
    assert!(matches!(record, ChunkRecord::Checked { .. }));
    assert_eq!(
        value("chunk-record.valid.expected.json"),
        json!({"present": true, "kind": "CHNK"})
    );
    assert_eq!(ChunkRecord::of_chunk(&chunk).encode(), valid);

    let invalid: [u8; 8] = bytes("chunk-record.invalid-crc.bin").try_into().unwrap();
    let error = ChunkRecord::decode(&invalid)
        .and_then(|record| record.check(&chunk))
        .unwrap_err();
    assert_eq!(
        value("chunk-record.invalid-crc.expected.json"),
        json!({"refused": error.refusal().as_str()})
    );
}

#[test]
fn chunk_records_of_holes_and_self_checked_chunks() {
    assert_eq!(ChunkRecord::decode(&[0; 8]).unwrap(), ChunkRecord::Absent);
    let fmtc = ChunkRecord::FormatChecked.encode();
    assert_eq!(&fmtc[4..], b"FMTC");
    assert_eq!(
        ChunkRecord::decode(&fmtc).unwrap(),
        ChunkRecord::FormatChecked
    );
    let mut other = fmtc;
    other[4..].copy_from_slice(b"XXXX");
    assert_eq!(
        ChunkRecord::decode(&other).unwrap_err().refusal().as_str(),
        "kind"
    );
}

#[test]
fn bitmaps() {
    let expected = value("bitmap.valid.expected.json");
    let pages = expected["pages"].as_u64().unwrap();
    let valid = bytes("bitmap.valid.bin");
    let bitmap = GenerationBitmap::decode(&valid, pages).unwrap();
    let owned: Vec<u64> = bitmap.iter_ones().collect();
    assert_eq!(json!({"pages": pages, "owned": owned}), expected);
    assert_eq!(bitmap.encode(), valid);
    let mut again = GenerationBitmap::new(pages);
    for page in &owned {
        again.set(*page);
    }
    assert_eq!(again.encode(), valid);

    let expected = value("bitmap.invalid-crc.expected.json");
    let pages = expected["pages"].as_u64().unwrap();
    let error = GenerationBitmap::decode(&bytes("bitmap.invalid-crc.bin"), pages).unwrap_err();
    assert_eq!(
        json!({"pages": pages, "refused": error.refusal().as_str()}),
        expected
    );
}

fn check_valid_document<T>(
    stem: &str,
    decode: impl Fn(&[u8]) -> Result<T, FormatError>,
    digest: impl Fn(&T) -> String,
    encode: impl Fn(&T) -> Vec<u8>,
) -> T {
    let vector = value(&format!("{stem}.valid.json"));
    let encoding = vector["encoding"].as_str().unwrap();
    assert_eq!(valid_document(&format!("{stem}.valid.json")), encoding);
    let frozen = decode(encoding.as_bytes()).unwrap();
    assert_eq!(
        digest(&frozen),
        vector["digest"].as_str().unwrap(),
        "{stem}"
    );
    assert_eq!(encode(&frozen), encoding.as_bytes(), "{stem}");
    for (case, document) in invalid_documents(&format!("{stem}.invalid.json")) {
        match decode(document.as_bytes()) {
            Ok(_) => panic!("{stem}: accepted {case}"),
            // Each case breaks a rule of a well-formed document, never its JSON.
            Err(error) => assert_ne!(error.refusal().as_str(), "json", "{stem}: {case}: {error}"),
        }
    }
    frozen
}

#[test]
fn manifests() {
    check_valid_document(
        "manifest",
        Manifest::decode,
        |m| m.digest().to_string(),
        |m| m.document().clone().freeze().unwrap().bytes().to_vec(),
    );
}

#[test]
fn block_manifests() {
    let frozen = check_valid_document(
        "block-manifest",
        DiskChainDocument::decode,
        |d| d.identity().to_string(),
        |d| d.document().clone().freeze().unwrap().bytes().to_vec(),
    );
    let vector = value("block-manifest.valid.json");
    assert_eq!(
        frozen.assembly_digest().to_string(),
        vector["assembly_digest"].as_str().unwrap()
    );
}

#[test]
fn memory_manifests() {
    check_valid_document(
        "memory-manifest",
        MemoryChainDocument::decode,
        |d| d.identity().to_string(),
        |d| d.document().clone().freeze().unwrap().bytes().to_vec(),
    );
}

#[test]
fn image_reads_documents() {
    let frozen = check_valid_document(
        "image-reads",
        ImageReads::decode,
        |d| d.digest().to_string(),
        |d| d.document().clone().freeze().unwrap().bytes().to_vec(),
    );
    assert_eq!(frozen.bytes().len(), 353);
    // The vector's second image is the disk chain of the block manifest vector: its record
    // fits that disk, so the reader keeps each of its runs.
    let vector = value("image-reads.valid.json");
    let reads_of = &vector["reads_of"];
    let chain = value("block-manifest.valid.json");
    let chain = DiskChainDocument::decode(chain["encoding"].as_str().unwrap().as_bytes()).unwrap();
    assert_eq!(
        chain.identity().to_string(),
        format!("sha256:{}", reads_of["image"].as_str().unwrap())
    );
    assert_eq!(
        chain.virtual_size,
        reads_of["virtual_size"].as_u64().unwrap()
    );
    let image = chain.identity();
    let document = chain.document();
    assert_eq!(
        frozen.reads_of(image, document).map(<[_]>::len),
        Some(reads_of["reads"].as_u64().unwrap() as usize)
    );
    // A record that ends past its image's disk is dropped whole, never cut.
    let mut smaller = document.clone();
    smaller.virtual_size = 512 << 20;
    assert_eq!(frozen.reads_of(image, &smaller), None);
    // An image the document names no record of has none.
    assert_eq!(
        frozen.reads_of(
            agentrun_identity::ChainIdentity::of_bytes(b"other"),
            document
        ),
        None
    );
}

fn decode_root(stored: &[u8]) -> Value {
    match PublicationRoot::decode(stored) {
        Err(error) => json!({"refused": error.refusal().as_str()}),
        Ok(decoded) => {
            let matches: Vec<bool> = decoded
                .carried()
                .map(|(object, carried)| match object.name {
                    ObjectName::Content(digest) => {
                        <[u8; 32]>::from(Sha256::digest(carried)) == *digest.as_bytes()
                    }
                    ObjectName::Assigned(_) => false,
                })
                .collect();
            let mut out = json!({
                "name": hex::encode(root_name(stored).as_bytes()),
                "artifact_id": decoded.root().artifact_id.to_string(),
                "bundle_matches": matches,
            });
            if let Some(image_reads) = &decoded.root().image_reads {
                let digest = match image_reads.name {
                    ObjectName::Content(digest) => hex::encode(digest.as_bytes()),
                    ObjectName::Assigned(_) => image_reads.name.to_string(),
                };
                out["image_reads"] = json!({"digest": digest, "size": image_reads.size});
            }
            out
        }
    }
}

#[test]
fn roots() {
    for stem in [
        "root.valid",
        "root.invalid-bundle",
        "root.invalid-bundled",
        "root.invalid-version",
        "root.invalid-copies",
        "root.valid-image-reads",
        "root.valid-base",
        "root.invalid-image-reads-copy",
    ] {
        let stored = bytes(&format!("{stem}.bin"));
        assert_eq!(
            decode_root(&stored),
            value(&format!("{stem}.expected.json")),
            "{stem}"
        );
    }
}

#[test]
fn a_valid_root_re_encodes_to_its_bytes() {
    for stem in ["root.valid", "root.valid-image-reads", "root.valid-base"] {
        let stored = bytes(&format!("{stem}.bin"));
        let decoded = PublicationRoot::decode(&stored).unwrap();
        let carried: Vec<&[u8]> = decoded.carried().map(|(_, bytes)| bytes).collect();
        assert_eq!(decoded.root().encode(&carried).unwrap(), stored, "{stem}");
    }
}
