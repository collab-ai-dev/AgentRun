//! Writing the generated files into the repository, and checking that the checked-in files are
//! byte for byte what the generator writes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use snafu::{ResultExt, ensure};

use crate::error::{DriftSnafu, ReadSnafu, Result, TempDirSnafu, WriteSnafu};
use crate::generate::{CRATES, GENERATED_DIR, OutputFile, generate};

/// What `write` changed.
#[derive(Debug, Default)]
pub struct WriteReport {
    /// Files written because they were missing or differed, relative to the repository root.
    pub written: Vec<PathBuf>,
    /// Stale files removed from a directory of generated files.
    pub removed: Vec<PathBuf>,
}

/// Generates every crate's files and writes those that differ; removes a file of a generated
/// directory that the generator no longer writes.
pub fn write(root: &Path) -> Result<WriteReport> {
    let outputs = generate(root)?;
    let mut report = WriteReport::default();
    for output in &outputs {
        let path = root.join(&output.path);
        if std::fs::read(&path).ok().as_deref() == Some(output.bytes.as_slice()) {
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context(WriteSnafu { path: parent })?;
        }
        std::fs::write(&path, &output.bytes).context(WriteSnafu { path: &path })?;
        report.written.push(output.path.clone());
    }
    for stale in stale_files(root, &outputs)? {
        let path = root.join(&stale);
        std::fs::remove_file(&path).context(WriteSnafu { path: &path })?;
        report.removed.push(stale);
    }
    Ok(report)
}

/// Generates every crate's files into a temporary directory and compares them byte for byte
/// with the checked-in files; a missing, different or unlisted file fails.
pub fn check(root: &Path) -> Result<usize> {
    let outputs = generate(root)?;
    let scratch = tempfile::tempdir().context(TempDirSnafu)?;
    for output in &outputs {
        let path = scratch.path().join(&output.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context(WriteSnafu { path: parent })?;
        }
        std::fs::write(&path, &output.bytes).context(WriteSnafu { path: &path })?;
    }
    let mut drift = Vec::new();
    for output in &outputs {
        let fresh = std::fs::read(scratch.path().join(&output.path))
            .context(ReadSnafu { path: &output.path })?;
        match std::fs::read(root.join(&output.path)) {
            Ok(current) if current == fresh => {}
            Ok(_) => drift.push(format!("{} differs", output.path.display())),
            Err(_) => drift.push(format!("{} is missing", output.path.display())),
        }
    }
    for stale in stale_files(root, &outputs)? {
        drift.push(format!("{} is not generated", stale.display()));
    }
    ensure!(drift.is_empty(), DriftSnafu { files: drift });
    Ok(outputs.len())
}

/// Files of the generated directories that the generator does not write.
fn stale_files(root: &Path, outputs: &[OutputFile]) -> Result<Vec<PathBuf>> {
    let written: BTreeSet<&Path> = outputs.iter().map(|o| o.path.as_path()).collect();
    let mut stale = Vec::new();
    for spec in &CRATES {
        let dir = Path::new(spec.dir).join(GENERATED_DIR);
        let Ok(entries) = std::fs::read_dir(root.join(&dir)) else {
            continue;
        };
        for entry in entries {
            let entry = entry.context(ReadSnafu { path: &dir })?;
            let path = dir.join(entry.file_name());
            if !written.contains(path.as_path()) {
                stale.push(path);
            }
        }
    }
    stale.sort();
    Ok(stale)
}
