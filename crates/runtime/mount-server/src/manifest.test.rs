use super::*;

fn manifest(name: &str, port: u16) -> SessionManifest {
    SessionManifest {
        session: SessionName::parse(name).unwrap(),
        port,
        cookie: u64::MAX,
        store: StoreSpec {
            endpoint: "http://127.0.0.1:9".into(),
            region: Some("r".into()),
            product: None,
            bucket: "b".into(),
            prefix: String::new(),
        },
        read_only: false,
        cache_max_bytes: None,
    }
}

#[test]
fn the_layout_is_private_and_lists_its_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout::new(dir.path().join("mount-server"));
    layout.make().unwrap();
    let mode =
        std::os::unix::fs::PermissionsExt::mode(&fs::metadata(layout.dir()).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o700);
    assert!(layout.session_manifests().unwrap().is_empty());
    for (name, port) in [("prov-b", 2), ("prov-a", 1)] {
        let m = manifest(name, port);
        write_json(&layout.session(&m.session), &m).unwrap();
    }
    // A torn temporary and a stranger are skipped.
    fs::write(layout.sessions().join("prov-c.tmp-1"), b"{").unwrap();
    fs::write(layout.sessions().join("prov-d.json"), b"{").unwrap();
    let listed = layout.session_manifests().unwrap();
    assert_eq!(listed, vec![manifest("prov-a", 1), manifest("prov-b", 2)]);
}

#[test]
fn a_manifest_names_no_credential() {
    let text = serde_json::to_string(&manifest("prov-a", 1)).unwrap();
    assert!(
        !text.contains("credential") && !text.contains("secret"),
        "{text}"
    );
}

#[test]
#[cfg(target_os = "linux")] // Only Linux has `/proc/<pid>/stat`.
fn a_live_process_has_a_start_time() {
    assert!(process_start_time(std::process::id()) > 0);
    assert_eq!(process_start_time(u32::MAX), 0);
}
