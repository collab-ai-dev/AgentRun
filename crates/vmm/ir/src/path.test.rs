use super::*;

#[test]
fn a_normal_absolute_path_is_a_host_path() {
    let path = HostPath::new("/var/lib/agentrun/vms/fc-1/drive-0.cow").unwrap();
    assert_eq!(path.as_str(), "/var/lib/agentrun/vms/fc-1/drive-0.cow");
    assert_eq!(
        path.join("x").unwrap().as_str(),
        "/var/lib/agentrun/vms/fc-1/drive-0.cow/x"
    );
}

#[test]
fn every_other_spelling_is_refused() {
    for bad in [
        "",
        "/",
        "relative/path",
        "/a//b",
        "/a/./b",
        "/a/../b",
        "/a/",
        "/a\0b",
    ] {
        assert!(HostPath::new(bad).is_err(), "{bad:?}");
    }
    assert!(HostPath::new(format!("/{}", "a".repeat(4095))).is_err());
    assert!(HostPath::new(format!("/{}", "a".repeat(4094))).is_ok());
    assert!(HostPath::new("/a").unwrap().join("../b").is_err());
}

#[test]
fn serde_goes_through_the_check() {
    let path: HostPath = serde_json::from_str("\"/srv/x\"").unwrap();
    assert_eq!(serde_json::to_string(&path).unwrap(), "\"/srv/x\"");
    assert!(serde_json::from_str::<HostPath>("\"srv/x\"").is_err());
}
