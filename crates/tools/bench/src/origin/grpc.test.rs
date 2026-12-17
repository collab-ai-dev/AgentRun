use super::*;

#[test]
fn a_request_goes_to_the_channel_s_origin_in_clear() {
    let channel = CleartextChannel::new("127.0.0.1:2673").unwrap();
    let path: PathAndQuery = "/agentrun.placement.v1.NodePlacement/TryCreate"
        .parse()
        .unwrap();
    assert_eq!(
        channel.uri(Some(&path)).unwrap().to_string(),
        "http://127.0.0.1:2673/agentrun.placement.v1.NodePlacement/TryCreate"
    );
}

#[test]
fn an_origin_without_a_port_or_with_a_path_is_refused() {
    assert!(CleartextChannel::new("127.0.0.1").is_err());
    assert!(CleartextChannel::new("127.0.0.1:2673/x").is_err());
    assert!(CleartextChannel::new("not a host").is_err());
}
