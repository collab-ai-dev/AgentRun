//! The checked-in generated code is byte for byte what the generator writes from the schemas.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_codegen::generate::{CRATES, GENERATED_DIR};
use agentrun_codegen::manifest::{GeneratedManifest, MANIFEST_FILE};
use agentrun_codegen::output;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

#[test]
fn the_checked_in_code_is_what_generation_writes() {
    let files = output::check(&root()).unwrap();
    assert!(files > CRATES.len());
}

#[test]
fn each_manifest_covers_schemas_generator_and_outputs() {
    for spec in CRATES {
        let dir = root().join(spec.dir).join(GENERATED_DIR);
        let text = std::fs::read_to_string(dir.join(MANIFEST_FILE)).unwrap();
        let manifest = GeneratedManifest::parse(&text).unwrap();
        let labels: Vec<_> = manifest.labels().collect();
        assert!(labels.iter().any(|l| l.ends_with(".proto")), "{}", spec.dir);
        assert!(labels.contains(&"../../build.rs"), "{}", spec.dir);
        assert!(
            labels
                .iter()
                .any(|l| l.ends_with("tools/codegen/src/generate.rs")),
            "{}",
            spec.dir
        );
        assert!(
            labels
                .iter()
                .any(|l| l.ends_with(".rs") && !l.contains('/'))
        );
    }
}
