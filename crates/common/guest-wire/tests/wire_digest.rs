//! The wire's recorded digest: one SHA-256 over the frames' protobuf schema, the operation
//! schema and every hand-written source of this crate, recorded in `wire-digest.sha256` with the
//! version it was recorded at. When any of them changes, this test fails until the digest is
//! recorded again: a change that only adds a frame, a field or a value raises the minor, any
//! other change of the encoding raises the major, and a change of text that changes no frame,
//! field or value keeps the version.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use agentrun_guest_wire::GuestWireVersion;
use sha2::{Digest, Sha256};

const RECORD: &str = "wire-digest.sha256";
const SCHEMAS: [&str; 2] = [
    "../../../specs/proto/agent.proto",
    "../../../specs/json/agent-operations.schema.json",
];

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The crate's hand-written sources: every `.rs` file under `src/` but the generated
/// directories and the unit tests, relative to the crate.
fn sources(dir: &Path, rel: &str, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        let path = format!("{rel}/{name}");
        if entry.file_type().unwrap().is_dir() {
            if path != "src/generated" && path != "src/operations" {
                sources(&entry.path(), &path, out);
            }
        } else if name.ends_with(".rs") && !name.ends_with(".test.rs") {
            out.push(path);
        }
    }
}

fn wire_digest() -> String {
    let dir = crate_dir();
    let mut files: Vec<String> = SCHEMAS.iter().map(|s| s.to_string()).collect();
    let mut own = Vec::new();
    sources(&dir.join("src"), "src", &mut own);
    own.sort();
    files.extend(own);
    let mut digest = Sha256::new();
    for file in files {
        let bytes = std::fs::read(dir.join(&file)).unwrap();
        digest.update(format!("{file}\0{}\n", hex::encode(Sha256::digest(&bytes))));
    }
    hex::encode(digest.finalize())
}

#[test]
fn the_recorded_digest_covers_the_wire_as_it_is() {
    let actual = wire_digest();
    let text = std::fs::read_to_string(crate_dir().join(RECORD)).unwrap();
    let (recorded, version) = text.trim_end().split_once("  ").unwrap();
    assert_eq!(
        version,
        GuestWireVersion::CURRENT.to_string(),
        "{RECORD} records another version than the crate's"
    );
    assert_eq!(
        recorded,
        actual,
        "the wire's inputs changed: decide the version (a new frame, field or value raises the \
         minor; any other change of the encoding the major; a change of text alone keeps it), \
         then record `{actual}  {}` in {RECORD}",
        GuestWireVersion::CURRENT
    );
}
