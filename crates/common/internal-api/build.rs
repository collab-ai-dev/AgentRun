//! Checks the generated-file manifest. A plain build never runs a generator and never writes source:
//! when the document, the generator's configuration or scripts, the lock file or a generated file no
//! longer match `generated-files.sha256`, the build fails and names what drifted.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const MANIFEST: &str = "generated-files.sha256";
const GENERATED: &str = "src/generated";
const REMEDY: &str = "the generated code is stale: run code generation (npm ci && npm run codegen)";

fn main() {
    println!("cargo::rerun-if-changed={MANIFEST}");
    println!("cargo::rerun-if-changed={GENERATED}");
    let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from) else {
        println!("cargo::error=CARGO_MANIFEST_DIR is not set");
        return;
    };
    let problems = check(&dir);
    if !problems.is_empty() {
        for problem in &problems {
            println!("cargo::error={problem}");
        }
        println!("cargo::error={REMEDY}");
    }
}

fn check(dir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let text = match fs::read_to_string(dir.join(MANIFEST)) {
        Ok(text) => text,
        Err(error) => return vec![format!("cannot read {MANIFEST}: {error}")],
    };
    let mut labels: Vec<&str> = Vec::new();
    for line in text.lines() {
        let Some((digest, label)) = line.split_once("  ") else {
            problems.push(format!("{MANIFEST}: a malformed line: {line}"));
            continue;
        };
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            problems.push(format!("{MANIFEST}: a malformed digest for {label}"));
            continue;
        }
        if labels.last().is_some_and(|last| *last >= label) {
            problems.push(format!("{MANIFEST}: {label} is out of order"));
        }
        labels.push(label);
        println!("cargo::rerun-if-changed={label}");
        match fs::read(dir.join(label)) {
            Ok(bytes) => {
                let actual = hex(&Sha256::digest(&bytes));
                if actual != digest {
                    problems.push(format!("{label} changed since code generation"));
                }
            }
            Err(error) => problems.push(format!("cannot read {label}: {error}")),
        }
    }
    let mut files = Vec::new();
    list(&dir.join(GENERATED), GENERATED, &mut files, &mut problems);
    for file in files {
        if !labels.contains(&file.as_str()) {
            problems.push(format!("{file} is not in {MANIFEST}"));
        }
    }
    problems
}

fn list(dir: &Path, label: &str, out: &mut Vec<String>, problems: &mut Vec<String>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            problems.push(format!("cannot list {label}: {error}"));
            return;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let child = format!("{label}/{name}");
        if path.is_dir() {
            list(&path, &child, out, problems);
        } else {
            out.push(child);
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}
