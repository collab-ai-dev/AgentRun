use std::path::Path;

use super::{GeneratedManifest, label};

#[test]
fn renders_sorted_lines_and_reads_them_back() {
    let mut manifest = GeneratedManifest::new();
    manifest.insert("b.rs".to_string(), b"b");
    manifest.insert("../../build.rs".to_string(), b"build");
    manifest.insert("a.rs".to_string(), b"");
    let text = manifest.render();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].ends_with("  ../../build.rs"));
    assert_eq!(
        lines[1],
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  a.rs"
    );
    assert!(lines[2].ends_with("  b.rs"));
    assert_eq!(GeneratedManifest::parse(&text).unwrap(), manifest);
}

#[test]
fn refuses_malformed_lines_and_disorder() {
    let digest = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    assert!(GeneratedManifest::parse(&format!("{digest} a.rs\n")).is_err());
    assert!(GeneratedManifest::parse(&format!("{}  a.rs\n", &digest[1..])).is_err());
    assert!(GeneratedManifest::parse(&format!("{}  a.rs\n", digest.to_uppercase())).is_err());
    assert!(GeneratedManifest::parse(&format!("{digest}  \n")).is_err());
    assert!(GeneratedManifest::parse(&format!("{digest}  b.rs\n{digest}  a.rs\n")).is_err());
    assert!(GeneratedManifest::parse(&format!("{digest}  a.rs\n{digest}  a.rs\n")).is_err());
}

#[test]
fn labels_are_relative_to_the_generated_directory() {
    let base = Path::new("crates/common/fact-wire/src/generated");
    assert_eq!(
        label(
            base,
            Path::new("crates/common/fact-wire/src/generated/x.rs")
        ),
        "x.rs"
    );
    assert_eq!(
        label(base, Path::new("crates/common/fact-wire/build.rs")),
        "../../build.rs"
    );
    assert_eq!(
        label(base, Path::new("specs/proto/facts.proto")),
        "../../../../../specs/proto/facts.proto"
    );
}
