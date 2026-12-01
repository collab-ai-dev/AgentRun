//! Every protobuf vector through the compiled schemas alone: peer transport's, which no
//! generated crate covers yet, and those of the fact plane, placement and the node channels as a
//! decoder independent of the generated code.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_codegen::generate::compile_schemas;
use agentrun_codegen::protobuf_vectors::{
    PROTOBUF_VECTOR_DIRS, ProtobufVectorReport, check_dir, check_protobuf_vectors,
};
use agentrun_codegen::wire_json::Schema;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/vectors")
}

#[test]
fn every_protobuf_vector_decodes_encodes_or_is_refused() {
    let report = check_protobuf_vectors(&root()).unwrap();
    assert_eq!(report.files.len(), 2 * PROTOBUF_VECTOR_DIRS.len());
    for dir in PROTOBUF_VECTOR_DIRS {
        assert!(report.files.contains(&format!("{dir}/messages.valid.json")));
        assert!(
            report
                .files
                .contains(&format!("{dir}/messages.invalid.json"))
        );
    }
    assert!(report.decoded > 0 && report.refused > 0);
}

#[test]
fn peer_transport_vectors_check_through_the_schema() {
    let schema = Schema::new(&compile_schemas(&root()).unwrap()).unwrap();
    let mut report = ProtobufVectorReport::default();
    check_dir(&vectors(), "peer-transport", &schema, &mut report).unwrap();
    assert_eq!(report.decoded, 2);
    assert_eq!(report.refused, 3);
}

#[test]
fn every_vector_directory_of_messages_is_checked() {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(vectors()).unwrap() {
        let path = entry.unwrap().path();
        if path.join("messages.valid.json").is_file() {
            found.push(path.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    found.sort();
    assert_eq!(found, PROTOBUF_VECTOR_DIRS);
}
