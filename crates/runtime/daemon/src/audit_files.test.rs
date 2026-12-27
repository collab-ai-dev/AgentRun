use super::*;

const MIB: usize = 1 << 20;

fn group(number: u128) -> Uuid {
    Uuid::from_bytes(number.to_be_bytes())
}

/// The files `left` under a directory of their own, each `(group, suffix, MiB, days old)`.
fn files(left: &[(u128, &str, usize, u64)]) -> (tempfile::TempDir, AuditFiles, SystemTime) {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("audit.jsonl");
    let now = SystemTime::now();
    for (number, suffix, mib, days) in left {
        let name = format!("audit.jsonl.{}{suffix}", group(*number));
        write(
            &directory.path().join(name),
            mib * MIB,
            now - Duration::from_secs(days * 86_400),
        );
    }
    let settings = AuditSettings {
        file: Some(file),
        keep_mib: 4,
        keep_days: 7,
        ..AuditSettings::default()
    };
    (directory, AuditFiles::of(&settings).unwrap(), now)
}

fn write(path: &Path, bytes: usize, written: SystemTime) {
    let file = std::fs::File::create(path).unwrap();
    file.set_len(bytes as u64).unwrap();
    file.set_modified(written).unwrap();
}

/// The files of `directory`, each as the last two digits of its group and its suffix.
fn names(directory: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(directory).unwrap();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .map(|name| name.replace("audit.jsonl.000000000000000000000000000000", ""))
        .collect();
    names.sort();
    names
}

#[test]
fn the_files_of_ended_workers_go_by_age_and_then_by_size_oldest_first() {
    let (directory, files, now) = files(&[
        (1, "", 1, 8),
        (2, ".1", 2, 5),
        (2, "", 2, 4),
        (3, ".1", 2, 3),
        (3, "", 1, 1),
    ]);
    let swept = files.sweep(|| Ok(BTreeSet::new()), now).unwrap();
    assert_eq!(names(directory.path()), ["03", "03.1"]);
    assert_eq!((swept.removed, swept.kept_bytes), (3, 3 * MIB as u64));
    assert_eq!(swept.removed_bytes, 5 * MIB as u64);
    // What is within both bounds stays.
    let again = files.sweep(|| Ok(BTreeSet::new()), now).unwrap();
    assert_eq!((again.removed, again.kept_bytes), (0, 3 * MIB as u64));
}

#[test]
fn no_file_of_a_group_that_is_there_goes_and_none_that_is_no_worker_s() {
    let (directory, files, now) = files(&[(1, "", 9, 30), (1, ".1", 9, 40), (2, "", 1, 1)]);
    let old = now - Duration::from_secs(90 * 86_400);
    let others = [
        "audit.jsonl",
        "audit.jsonl.gz",
        "audit.jsonl.1",
        "audit.jsonl.00000000-0000-0000-0000-000000000009",
        "audit.jsonl.0000000000000000000000000000000A",
        "audit.jsonl-00000000000000000000000000000009",
        "other.00000000000000000000000000000009",
    ];
    for name in others {
        write(&directory.path().join(name), MIB, old);
    }
    let link = format!("audit.jsonl.{}", group(8));
    let link = directory.path().join(link);
    std::os::unix::fs::symlink(directory.path().join("audit.jsonl"), link).unwrap();
    let before = names(directory.path());
    let standing = || Ok(BTreeSet::from([group(1)]));
    let swept = files.sweep(standing, now).unwrap();
    assert_eq!((swept.removed, swept.kept_bytes), (0, MIB as u64));
    assert_eq!(names(directory.path()), before);
}

#[test]
fn nothing_goes_while_the_groups_are_not_known() {
    let (directory, files, now) = files(&[(1, "", 9, 30)]);
    let unknown = || Err(io::ErrorKind::PermissionDenied.into());
    assert!(files.sweep(unknown, now).is_err());
    assert_eq!(names(directory.path()), ["01"]);
}

#[test]
fn a_node_that_audits_nothing_has_no_files_and_a_directory_that_is_not_there_is_empty() {
    assert_eq!(AuditFiles::of(&AuditSettings::default()), None);
    let settings = AuditSettings {
        file: Some("/nonexistent/audit".into()),
        ..AuditSettings::default()
    };
    let files = AuditFiles::of(&settings).unwrap();
    let swept = files.sweep(|| Ok(BTreeSet::new()), SystemTime::now());
    assert_eq!(swept.unwrap(), Swept::default());
}
