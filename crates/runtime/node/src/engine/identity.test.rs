use std::os::unix::fs::PermissionsExt;

use agentrun_node_store::{NodeStore, RowCountBook, StoreConfig, StoreIdentity};

use super::*;
use crate::testing::sandbox;

#[test]
fn the_owner_key_is_created_once_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let first = load_or_create_owner_key(dir.path()).unwrap();
    let path = dir.path().join(OWNER_KEY_FILE);
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let second = load_or_create_owner_key(dir.path()).unwrap();
    let claim = OwnerClaim::sign(&first, sandbox(), None, 1, [3; 32]);
    claim.verify(&second).unwrap();
    assert_eq!(
        fs::read_dir(dir.path()).unwrap().count(),
        1,
        "no staged file stays"
    );
}

#[test]
fn an_owner_key_open_to_others_or_of_another_length_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(OWNER_KEY_FILE);
    fs::write(&path, [1u8; 32]).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(load_or_create_owner_key(dir.path()).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    load_or_create_owner_key(dir.path()).unwrap();
    fs::write(&path, [1u8; 31]).unwrap();
    assert!(load_or_create_owner_key(dir.path()).is_err());
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(dir.path().join("elsewhere"), &path).unwrap();
    assert!(load_or_create_owner_key(dir.path()).is_err());
}

#[test]
fn the_node_tag_is_drawn_once_for_the_node_id() {
    let dir = tempfile::tempdir().unwrap();
    let store_identity = StoreIdentity {
        instance: InstanceId::from_uuid(agentrun_identity::Uuid::now_v7()),
        boot_id: "b".into(),
    };
    let open = || {
        NodeStore::open(
            StoreConfig::new(dir.path()),
            store_identity.clone(),
            Box::new(RowCountBook::default()),
        )
        .unwrap()
    };
    let key = OwnerKey::from_bytes([9; 32]);
    let node = NodeId::parse("node1").unwrap();
    let store = open();
    let first =
        NodeIdentity::establish(&store, node.clone(), store_identity.instance, key.clone())
            .unwrap();
    let tag = first.node_tag();
    assert!(!first.tag_accepted());
    drop(store);
    let store = open();
    let again = NodeIdentity::establish(&store, node.clone(), store_identity.instance, key.clone())
        .unwrap();
    assert_eq!(again.node_tag(), tag);
    assert_ne!(again.process_epoch(), first.process_epoch());
    let redrawn = first.redraw_tag(&store).unwrap();
    first.accept_tag(&store).unwrap();
    assert!(
        first.redraw_tag(&store).is_err(),
        "an accepted tag is never drawn again"
    );
    let accepted = NodeIdentity::establish(&store, node, store_identity.instance, key).unwrap();
    assert_eq!(accepted.node_tag(), redrawn);
    assert!(accepted.tag_accepted());
    let claim = accepted.sign_claim(sandbox(), None, 4).unwrap();
    claim.verify(accepted.owner_key()).unwrap();
    assert_eq!(claim.generation, 4);
}

#[test]
fn a_tag_drawn_again_is_the_tag_of_every_copy_of_the_identity() {
    let dir = tempfile::tempdir().unwrap();
    let store_identity = StoreIdentity {
        instance: InstanceId::from_uuid(agentrun_identity::Uuid::now_v7()),
        boot_id: "b".into(),
    };
    let store = NodeStore::open(
        StoreConfig::new(dir.path()),
        store_identity.clone(),
        Box::new(RowCountBook::default()),
    )
    .unwrap();
    let identity = NodeIdentity::establish(
        &store,
        NodeId::parse("node1").unwrap(),
        store_identity.instance,
        OwnerKey::from_bytes([9; 32]),
    )
    .unwrap();
    let engine_copy = identity.clone();
    let redrawn = identity.redraw_tag(&store).unwrap();
    assert_eq!(engine_copy.node_tag(), redrawn);
    engine_copy.accept_tag(&store).unwrap();
    assert!(identity.tag_accepted());
    engine_copy.accept_tag(&store).unwrap();
    assert!(identity.redraw_tag(&store).is_err());
}
