#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn the_origins_are_stated_sorted_once_and_never_empty() {
    let settings = NodeApiSettings {
        origins: vec![
            "origin-b".to_owned(),
            String::new(),
            "origin-a".to_owned(),
            "origin-b".to_owned(),
        ],
        ..NodeApiSettings::default()
    };
    assert_eq!(origins(&settings), ["origin-a", "origin-b"]);
}

#[test]
fn a_node_without_a_mount_plane_states_no_provider() {
    assert!(mount_providers(None).is_empty());
}

#[test]
fn the_realizations_and_backends_map_to_the_fact_enums() {
    assert_eq!(
        root_realization(internal::RootfsRealization::Assembled),
        facts::RootRealization::Assembled
    );
    assert_eq!(
        root_realization(internal::RootfsRealization::Served),
        facts::RootRealization::Served
    );
    assert_eq!(
        memory_backend(internal::RemoteMemoryBackend::Device),
        facts::MemoryBackend::Device
    );
    assert_eq!(
        NodeApiSettings::default().root_realizations,
        [internal::RootfsRealization::Assembled]
    );
}
