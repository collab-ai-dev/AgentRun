use super::{BackingEvents, BackingKey, BackingKind, BackingPaths};
use crate::testkit::sandbox;

#[test]
fn a_key_names_its_records_directory_and_parses_back() {
    let key = BackingKey {
        kind: BackingKind::Rootfs,
        sandbox: sandbox(),
        execution: 12,
    };
    let name = key.dir_name();
    assert_eq!(name, format!("{}-12", sandbox()));
    assert_eq!(
        BackingKey::parse_dir(BackingKind::Rootfs, &name),
        Some(key.clone())
    );
    assert_eq!(BackingKey::parse_dir(BackingKind::Rootfs, "junk"), None);
    assert_eq!(BackingKey::parse_dir(BackingKind::Rootfs, "junk-1"), None);
    let paths = BackingPaths::new(std::path::Path::new("/sys"));
    assert_eq!(
        paths.dir(&key),
        std::path::Path::new("/sys/root-backings").join(name)
    );
}

#[test]
fn an_end_is_kept_once() {
    let (events, mut watch) = BackingEvents::new();
    assert_eq!(events.ended(), None);
    events.end("the device failed");
    events.end("closed");
    assert_eq!(events.ended().as_deref(), Some("the device failed"));
    assert!(watch.has_changed().unwrap());
    assert_eq!(
        watch.borrow_and_update().as_deref(),
        Some("the device failed")
    );
}
