use super::*;

const TABLE: &str = r#"{"nodes":[
    {"node_tag":"tagaaaaa","data_plane_address":"http://10.0.0.1:8443"},
    {"node_tag":"tagbbbbb","data_plane_address":"https://node-b.example.net:8443"}
]}"#;

fn has(endpoints: &OwnerEndpoints, endpoint: &str) -> bool {
    endpoints.find(endpoint).is_some()
}

#[test]
fn the_ingress_table_names_the_owners() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nodes.json");
    let source = OwnerSource::Table(path.clone());
    assert_eq!(source.read().unwrap(), None, "the ingress starts later");
    std::fs::write(&path, TABLE).unwrap();
    let endpoints = source.read().unwrap().unwrap();
    assert_eq!(endpoints.len(), 2);
    assert!(has(&endpoints, "http://10.0.0.1:8443"));
    assert!(has(&endpoints, "https://node-b.example.net:8443"));
    assert!(!has(&endpoints, "http://10.0.0.9:8443"));

    std::fs::write(&path, "{").unwrap();
    assert!(source.read().is_err());
}

#[test]
fn a_change_is_taken_whole() {
    let list = |text: &str| OwnerEndpoints::parse(&[text]).unwrap();
    let owners = Owners::new(OwnerEndpoints::default());
    let before = owners.now();
    assert!(owners.replace(list("http://10.0.0.1:8443")));
    assert!(!owners.replace(list("http://10.0.0.1:8443")));
    assert!(before.is_empty() && has(&owners.now(), "http://10.0.0.1:8443"));
}
