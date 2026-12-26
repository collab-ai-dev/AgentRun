use agentrun_identity::NodeTag;
use agentrun_internal_api::models::{DataPlaneNode, DataPlaneNodeTable};

use super::*;

fn wire(nodes: &[(&str, &str)]) -> DataPlaneNodeTable {
    DataPlaneNodeTable::new(
        nodes
            .iter()
            .map(|(tag, address)| DataPlaneNode::new((*tag).to_owned(), (*address).to_owned()))
            .collect(),
    )
}

#[test]
fn origins_have_one_spelling() {
    assert_eq!(
        normalize_origin("HTTP://Node-A.Cell:8443/").as_deref(),
        Some("http://node-a.cell:8443")
    );
    assert_eq!(
        normalize_origin("https://10.0.0.5:8443").as_deref(),
        Some("https://10.0.0.5:8443")
    );
    assert_eq!(normalize_origin("10.0.0.5:8443"), None);
    assert_eq!(normalize_origin("http://a/b"), None);
}

#[test]
fn the_table_maps_tags_and_origins_both_ways() {
    let table = NodeTable::new(&wire(&[
        ("tagaaaaa", "http://10.0.0.5:8443/"),
        ("tagbbbbb", "https://node-b.cell:8443"),
        ("BAD", "http://x:1"),
        ("tagccccc", "not a url"),
    ]));
    assert_eq!(table.len(), 2);
    assert_eq!(table.skipped(), 2);
    let a = NodeTag::parse("tagaaaaa").unwrap();
    assert_eq!(
        table.origin(a).map(AsRef::as_ref),
        Some("http://10.0.0.5:8443")
    );
    assert_eq!(table.tag("http://10.0.0.5:8443"), Some(a));
    assert_eq!(table.origin(NodeTag::parse("tagzzzzz").unwrap()), None);
    assert!(!table.is_empty());
    assert_eq!(table.to_wire().nodes.len(), 2);
}

#[test]
fn the_table_is_kept_in_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = NodeTableFile::new(dir.path().join("state").join("nodes.json"));
    assert_eq!(file.load(), None, "no file yet");
    let table = NodeTable::new(&wire(&[("tagaaaaa", "http://10.0.0.5:8443")]));
    file.store(&table).unwrap();
    assert_eq!(file.load(), Some(table.clone()));
    let next = NodeTable::new(&wire(&[("tagbbbbb", "http://10.0.0.6:8443")]));
    file.store(&next).unwrap();
    let mode = std::fs::metadata(dir.path().join("state/nodes.json"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o640, "the gateway of the host reads it");
    assert_eq!(file.load(), Some(next));
    assert!(file.path().ends_with("nodes.json"));
}

#[test]
fn an_unreadable_file_is_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nodes.json");
    std::fs::write(&path, b"{not json").unwrap();
    assert_eq!(NodeTableFile::new(path.clone()).load(), None);
    std::fs::write(&path, br#"{"nodes": [{"node_tag": 7}]}"#).unwrap();
    assert_eq!(NodeTableFile::new(path).load(), None);
}
