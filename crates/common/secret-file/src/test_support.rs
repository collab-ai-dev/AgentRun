//! For the tests of a process that reads secret files.

#![allow(clippy::unwrap_used)]

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Output;

/// Starts a process with one of the secret files of `dir` spoiled at a time: readable by its
/// group, and then empty. Each has to end the start with an error that names the file and repeats
/// nothing that any of them holds. The files named in `public` are none. Answers how many were
/// spoiled.
///
/// Every process reads its secrets under the one rule; this finds the setting that does not.
pub fn refuses_each_spoiled_secret(
    dir: &Path,
    public: &[&str],
    start: impl Fn() -> Output,
) -> usize {
    let files = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap());
    let files = files.map(|f| (f.file_name().into_string().unwrap(), f.path()));
    let mut files: Vec<_> = files
        .filter(|(name, _)| !public.contains(&name.as_str()))
        .collect();
    files.sort();
    let held: Vec<Vec<u8>> = files
        .iter()
        .map(|(_, path)| std::fs::read(path).unwrap())
        .collect();
    let mode = |path: &Path, bits| std::fs::set_permissions(path, Permissions::from_mode(bits));
    for ((name, path), bytes) in files.iter().zip(&held) {
        for (how, bits, content) in [
            ("open to its group", 0o640, &bytes[..]),
            ("empty", 0o600, b""),
        ] {
            // An installed file is read-only.
            mode(path, 0o600).unwrap();
            std::fs::write(path, content).unwrap();
            mode(path, bits).unwrap();
            let output = start();
            let said = [output.stdout, output.stderr].concat();
            let said = String::from_utf8_lossy(&said);
            assert!(!output.status.success(), "{name} is {how}: {said}");
            assert!(said.contains(name.as_str()), "{name} is {how}: {said}");
            for secret in held.iter().map(|bytes| String::from_utf8_lossy(bytes)) {
                let mut lines = secret.lines().filter(|line| line.len() >= 16);
                assert!(!lines.any(|line| said.contains(line)), "{name}: {said}");
            }
        }
        mode(path, 0o600).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    files.len()
}
