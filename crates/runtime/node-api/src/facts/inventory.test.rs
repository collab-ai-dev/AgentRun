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

fn remote_settings() -> NodeApiSettings {
    NodeApiSettings {
        memory_backends: vec![internal::RemoteMemoryBackend::Device],
        root_realizations: vec![
            internal::RootfsRealization::Served,
            internal::RootfsRealization::Assembled,
            internal::RootfsRealization::Served,
        ],
        ..NodeApiSettings::default()
    }
}

/// A remote process that presents devices, or none.
fn serves(roots: bool, memory: bool) -> RemoteServes {
    RemoteServes { roots, memory }
}

#[test]
fn a_serving_remote_process_states_its_root_and_memory_served() {
    let stated = sources(&remote_settings(), serves(true, true));
    assert_eq!(
        stated.memory_backends,
        [facts::MemoryBackend::Device as i32]
    );
    assert!(stated.withdrawn_memory_backends.is_empty());
    let mut roots = vec![
        facts::RootRealization::Served as i32,
        facts::RootRealization::Assembled as i32,
    ];
    roots.sort_unstable();
    assert_eq!(stated.root_realizations, roots);
    assert!(stated.withdrawn_root_realizations.is_empty());
}

#[test]
fn a_remote_process_that_is_down_withdraws_its_root_and_memory_alone() {
    let stated = sources(&remote_settings(), serves(false, false));
    assert!(stated.memory_backends.is_empty());
    assert_eq!(
        stated.withdrawn_memory_backends,
        [facts::MemoryBackend::Device as i32]
    );
    assert_eq!(
        stated.root_realizations,
        [facts::RootRealization::Assembled as i32]
    );
    assert_eq!(
        stated.withdrawn_root_realizations,
        [facts::RootRealization::Served as i32]
    );
}

#[test]
fn a_remote_process_that_pages_guests_without_devices_serves_their_memory_alone() {
    let stated = sources(&remote_settings(), serves(false, true));
    assert_eq!(
        stated.memory_backends,
        [facts::MemoryBackend::Device as i32]
    );
    assert!(stated.withdrawn_memory_backends.is_empty());
    assert_eq!(
        stated.root_realizations,
        [facts::RootRealization::Assembled as i32]
    );
    assert_eq!(
        stated.withdrawn_root_realizations,
        [facts::RootRealization::Served as i32]
    );
}

#[test]
fn a_node_that_states_nothing_remote_is_never_moved_by_the_remote_process() {
    assert!(!states_remote(&NodeApiSettings::default()));
    assert!(states_remote(&remote_settings()));
    assert_eq!(
        sources(&NodeApiSettings::default(), serves(false, false)),
        sources(&NodeApiSettings::default(), serves(true, true))
    );
}

#[test]
fn the_revision_moves_once_for_each_change_of_the_remote_process_and_of_the_network() {
    let revision = Revision::default();
    let v4 = || vec![internal::NodeNetworkRequirement::EgressConnectV4];
    let at = |up, reached| {
        let away = Vec::new();
        let standing = Standing {
            remote: serves(up, up),
            reached,
            away,
        };
        revision.at(100, &standing)
    };
    assert_eq!(at(true, v4()), 100);
    assert_eq!(at(true, v4()), 100);
    assert_eq!(at(false, v4()), 101);
    assert_eq!(at(false, v4()), 101);
    assert_eq!(at(true, v4()), 102);
    assert_eq!(at(true, Vec::new()), 103);
    assert_eq!(at(true, Vec::new()), 103);
    assert_eq!(Revision::default().at(0, &Standing::default()), 1);
}

#[test]
fn a_node_states_a_backend_and_a_root_by_the_names_a_tenant_s_policy_has() {
    use internal::{RemoteMemoryBackend, RootfsRealization};
    // One of each, so a new one does not compile until it is listed here.
    let backends = [RemoteMemoryBackend::Device].map(|backend| match backend {
        RemoteMemoryBackend::Device => backend,
    });
    for backend in backends {
        let stated =
            agentrun_fact_wire::convert::memory_backend_name(memory_backend(backend) as i32);
        assert_eq!(stated.unwrap(), backend.to_string());
    }
    let roots = [RootfsRealization::Served, RootfsRealization::Assembled].map(|root| match root {
        RootfsRealization::Served | RootfsRealization::Assembled => root,
    });
    for root in roots {
        let stated =
            agentrun_fact_wire::convert::root_realization_name(root_realization(root) as i32);
        assert_eq!(stated.unwrap(), root.to_string());
    }
}
