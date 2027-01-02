#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::atomic::Ordering;

use super::chain_over_layers;
use crate::testing::FakeNode;

/// Only Linux: the pages that a guest wrote into a layer of its memory are those that the layer's
/// file has blocks for, which no other system tells page by page.
#[cfg(target_os = "linux")]
#[test]
fn the_layers_of_a_checkpoint_are_one_more_generation_of_the_chain_its_pager_serves() {
    use agentrun_artifact_format::MemoryChainDocument;

    use crate::entry::publish::tests::served_layers;

    let node = FakeNode::served_layered();
    let engine = node.engine();
    let (artifact, below) = served_layers(&node, None);
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let directory = Path::new(&record.directory);
    // A device's restore maps the layers over the device: nothing is encoded for it.
    node.backings.pages.store(true, Ordering::SeqCst);
    assert_eq!(
        chain_over_layers(&engine.core, directory, &artifact).unwrap(),
        None
    );
    node.backings.no_devices.store(true, Ordering::SeqCst);
    let chain = chain_over_layers(&engine.core, directory, &artifact)
        .unwrap()
        .unwrap();
    let document = MemoryChainDocument::decode(chain.manifest.as_bytes()).unwrap();
    let parents = &below.document().generations;
    assert_eq!(document.generations.len(), parents.len() + 1);
    assert_eq!(document.generations[..parents.len()], parents[..]);
    // The remote process finds the generation whole in the node's store, which lets go of it once
    // nothing stands on it.
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let held = agentrun_publication::memory::holds_whole(&store, document.identity());
    assert!(held.unwrap());
    let names = super::newest_objects(&chain).unwrap();
    let rows = engine.core.store.node().read(|view| {
        let rows = names.iter().map(|name| view.rootfs_object(name));
        rows.collect::<Result<Vec<_>, _>>()
    });
    assert!(rows.unwrap().iter().all(Option::is_some));
    // Asked again, it is the same chain.
    let again = chain_over_layers(&engine.core, directory, &artifact).unwrap();
    assert_eq!(again, Some(chain));
}

/// A checkpoint that stands on no served chain has its memory here.
#[test]
fn a_checkpoint_over_no_served_chain_has_nothing_to_page() {
    let node = FakeNode::served_layered();
    node.backings.pages.store(true, Ordering::SeqCst);
    node.backings.no_devices.store(true, Ordering::SeqCst);
    let engine = node.engine();
    let id = crate::testing::sandbox();
    engine.create(node.boot_request(id)).unwrap();
    let request = crate::SnapshotRequest {
        mutation: crate::testing::mutation(),
        hook_timeout_ms: None,
    };
    let artifact = engine.snapshot(id, request).unwrap().artifact_id;
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let chain = chain_over_layers(&engine.core, Path::new(&record.directory), &artifact);
    assert_eq!(chain.unwrap(), None);
}
