//! Checks that the crate's two directories of generated files are the ones their inputs produce.
//!
//! - `src/generated`: the protobuf envelopes, written by the protobuf generator, which also writes
//!   `build.rs` (its own check of that directory alone, kept byte for byte as it writes it).
//! - `src/operations`: the control frames and operation payloads with their validation, written
//!   from the operation schema by `npm run codegen:agent-operations`.
//!
//! Each directory holds a manifest, `generated-files.sha256`: one `<sha256>  <label>` line per
//! input and per generated file, sorted by label, each label relative to the directory. Every
//! listed file must hash to its line and every file of the directory must be listed. The script
//! needs no `protoc` and no Node and never writes source: on any difference the build fails and
//! asks for code generation to run again.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const GENERATED_DIRS: [&str; 2] = ["src/generated", "src/operations"];
const MANIFEST_FILE: &str = "generated-files.sha256";

fn main() {
    let Some(crate_dir) = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from) else {
        fail("CARGO_MANIFEST_DIR is not set");
    };
    for dir in GENERATED_DIRS {
        println!("cargo::rerun-if-changed={dir}");
        match verify(&crate_dir.join(dir), dir) {
            Ok(labels) => {
                for label in labels {
                    println!("cargo::rerun-if-changed={dir}/{label}");
                }
            }
            Err(problem) => fail(&format!(
                "{problem}: the generated code is out of date; run code generation (npm run codegen)"
            )),
        }
    }
}

fn fail(message: &str) -> ! {
    eprintln!("error: {message}");
    std::process::exit(1);
}

/// Checks the manifest of `dir` and answers its labels.
fn verify(dir: &Path, name: &str) -> Result<Vec<String>, String> {
    let manifest_path = dir.join(MANIFEST_FILE);
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|error| format!("cannot read {}: {error}", manifest_path.display()))?;
    let mut labels: Vec<String> = Vec::new();
    for line in text.lines() {
        let Some((digest, label)) = line.split_once("  ") else {
            return Err(format!("{name}: a manifest line is malformed: {line:?}"));
        };
        if labels.last().is_some_and(|last| last.as_str() >= label) {
            return Err(format!("{name}: the manifest is not sorted at {label}"));
        }
        let path = dir.join(label);
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        if hex(&Sha256::digest(&bytes)) != digest {
            return Err(format!("{name}: {label} differs from the manifest"));
        }
        labels.push(label.to_string());
    }
    let entries = std::fs::read_dir(dir)
        .map_err(|error| format!("cannot list {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot list {}: {error}", dir.display()))?;
        let file = entry.file_name().to_string_lossy().into_owned();
        if file != MANIFEST_FILE && !labels.contains(&file) {
            return Err(format!("{name}/{file} is not in the manifest"));
        }
    }
    Ok(labels)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    text
}
