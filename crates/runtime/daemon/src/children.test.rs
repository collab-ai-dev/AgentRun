#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::Uuid;

use super::{BUILD_ACCOUNT, build_account, layer_encode, open_encode, tar_of, toolkit_build};
use crate::command::SourceForm;

fn source() -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Regular);
    header.set_mode(0o755);
    header.set_size(5);
    builder
        .append_data(&mut header, "bin/tool", &b"hello"[..])
        .unwrap();
    builder.into_inner().unwrap()
}

#[test]
fn a_toolkit_build_reports_its_image_and_builds_the_same_bytes_again() {
    let operation: Uuid = "0190f3a27c4e7d1a9a7b2f1c3d4e5f60".parse().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let work = |name: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        path
    };
    let first = toolkit_build(
        &mut source().as_slice(),
        operation,
        &dir.path().join("one"),
        &work("w1"),
        (1000, 1000),
        None,
    )
    .unwrap();
    let second = toolkit_build(
        &mut source().as_slice(),
        operation,
        &dir.path().join("two"),
        &work("w2"),
        (1000, 1000),
        None,
    )
    .unwrap();
    assert_eq!(first.digest, second.digest);
    assert!(first.digest.starts_with("sha256:"));
    // A bound below the image refuses it.
    assert!(
        toolkit_build(
            &mut source().as_slice(),
            operation,
            &dir.path().join("three"),
            &work("w3"),
            (0, 0),
            Some(4096),
        )
        .is_err()
    );
}

#[test]
fn a_layer_encode_refuses_a_plan_it_cannot_read() {
    let dir = tempfile::tempdir().unwrap();
    let plan = dir.path().join("plan.json");
    std::fs::write(&plan, b"{\"disk\": {}}").unwrap();
    let out = dir.path().join("layer.tar");
    let direct = dir.path().join("direct.tar");
    assert!(open_encode(&plan, &out, &direct).is_err());
    assert!(!out.exists());
    // A base that is no ext4 disk.
    let base = dir.path().join("base");
    std::fs::write(&base, vec![0u8; 8192]).unwrap();
    std::fs::write(
        &plan,
        serde_json::to_vec(&serde_json::json!({
            "disk": {"dir": dir.path(), "base": base},
            "lower": base,
            "devices": []
        }))
        .unwrap(),
    )
    .unwrap();
    // Every file is open before the child is confined, and the guest's bytes are read after.
    let files = open_encode(&plan, &out, &direct).unwrap();
    assert!(out.exists() && direct.exists());
    assert!(layer_encode(files).is_err());
}

#[test]
fn each_form_of_a_source_becomes_one_tar_stream() {
    let read = |bytes: &[u8], form: SourceForm| {
        let mut tar = Vec::new();
        tar_of(bytes, &form)
            .and_then(|mut stream| {
                std::io::Read::read_to_end(&mut stream, &mut tar)
                    .map_err(|error| crate::error::DaemonError::refused(error.to_string()))
            })
            .map(|_| tar)
    };
    let entries = |tar: Vec<u8>| -> Vec<(String, Vec<u8>)> {
        tar::Archive::new(tar.as_slice())
            .entries()
            .unwrap()
            .map(|entry| {
                let mut entry = entry.unwrap();
                let name = entry.path().unwrap().display().to_string();
                let mut bytes = Vec::new();
                std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
                (name, bytes)
            })
            .collect()
    };
    let tar = source();
    assert_eq!(read(&tar, SourceForm::Tar).unwrap(), tar);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, &tar).unwrap();
    let gz = gz.finish().unwrap();
    assert_eq!(read(&gz, SourceForm::TarGz).unwrap(), tar);
    // An archive that is not extracted is one file, as it came.
    assert_eq!(
        entries(read(&gz, SourceForm::File("kit.tar.gz".to_owned())).unwrap()),
        [("kit.tar.gz".to_owned(), gz.clone())]
    );
    assert!(read(b"not gzip", SourceForm::TarGz).is_err());
    assert!(read(b"", SourceForm::Zip).is_err(), "an empty zip archive");
}

#[test]
fn a_host_with_no_account_for_its_builds_is_refused() {
    let passwd = format!("root:x:0:0::/root:/bin/sh\n{BUILD_ACCOUNT}:x:990:991::/:/bin/false\n");
    assert_eq!(build_account(&passwd).unwrap(), (990, 991));
    let refused = build_account("root:x:0:0::/root:/bin/sh\n").unwrap_err();
    assert!(refused.to_string().contains(BUILD_ACCOUNT), "{refused}");
}
