use agentrun_artifact_format::root_name;

use super::{READ_ROOTS_BYTES, ReadRoots};

fn at(bytes: &[u8]) -> String {
    format!("origin://drill/roots/{}.01", root_name(bytes))
}

#[test]
fn a_root_is_kept_under_its_digest_and_a_file_of_other_bytes_is_none() {
    let dir = tempfile::tempdir().unwrap();
    let roots = ReadRoots::new(dir.path().join("read-roots"), READ_ROOTS_BYTES);
    let location = at(b"root");
    assert_eq!(roots.get(&location), None);
    roots.keep(&location, b"root");
    assert_eq!(roots.get(&location).as_deref(), Some(&b"root"[..]));
    // Another process of the node finds it, and by every copy the origin holds of it.
    let later = ReadRoots::new(dir.path().join("read-roots"), READ_ROOTS_BYTES);
    let copy = location.replace(".01", ".02");
    assert_eq!(later.get(&copy).as_deref(), Some(&b"root"[..]));

    // What does not hash to the name is neither kept nor read.
    roots.keep(&at(b"another"), b"root");
    assert_eq!(roots.get(&at(b"another")), None);
    let file = dir
        .path()
        .join("read-roots")
        .join(root_name(b"root").to_string());
    std::fs::write(file, b"ro").unwrap();
    assert_eq!(roots.get(&location), None);
    roots.keep(&location, b"root");
    assert!(roots.get(&location).is_some());
    // A location that names no root is none.
    roots.keep("nowhere", b"root");
    assert_eq!(roots.get("nowhere"), None);
}

#[test]
fn kept_roots_stay_within_their_bytes_the_first_written_out() {
    let dir = tempfile::tempdir().unwrap();
    let all: Vec<Vec<u8>> = (0..10u8).map(|n| vec![n; 100]).collect();
    for (n, root) in all.iter().enumerate() {
        // Every second one by another process of the node, which counts what is there.
        let roots = ReadRoots::new(dir.path().to_path_buf(), 400);
        roots.keep(&at(root), root);
        let file = dir.path().join(root_name(root).to_string());
        let written = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1000 + n as u64);
        std::fs::File::open(file)
            .unwrap()
            .set_modified(written)
            .unwrap();
    }
    let roots = ReadRoots::new(dir.path().to_path_buf(), 400);
    let held: Vec<bool> = all
        .iter()
        .map(|root| roots.get(&at(root)).is_some())
        .collect();
    assert!(held[9] && held[8] && !held[0] && !held[5], "{held:?}");
    let bytes: u64 = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .sum();
    assert!(bytes <= 400);
}
