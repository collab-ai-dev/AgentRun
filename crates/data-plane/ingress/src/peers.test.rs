use super::*;

#[tokio::test(start_paused = true)]
async fn a_mark_ends_with_its_time_or_with_the_node_s_next_answer() {
    let peers = PeerHealth::default();
    let node: Arc<str> = Arc::from("http://node-a.cell:8443");
    assert_eq!(peers.mark(&node), PeerMark::Well);
    peers.unreachable(&node);
    assert_eq!(peers.mark(&node), PeerMark::Unreachable);
    assert_eq!(peers.mark("http://node-b.cell:8443"), PeerMark::Well);
    tokio::time::advance(Duration::from_millis(1_001)).await;
    assert_eq!(peers.mark(&node), PeerMark::Well);
    assert!(peers.is_empty(), "a mark that ended leaves nothing behind");

    peers.silent(&node);
    peers.unreachable(&node);
    assert_eq!(peers.mark(&node), PeerMark::Unreachable);
    tokio::time::advance(Duration::from_millis(1_001)).await;
    assert_eq!(peers.mark(&node), PeerMark::Silent);
    peers.answered(&node);
    assert_eq!(peers.mark(&node), PeerMark::Well);
    assert!(peers.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_sweep_drops_what_ended_and_nodes_that_left() {
    let peers = PeerHealth::default();
    let (a, b): (Arc<str>, Arc<str>) = (Arc::from("http://a"), Arc::from("http://b"));
    peers.unreachable(&a);
    peers.silent(&b);
    tokio::time::advance(Duration::from_secs(2)).await;
    peers.sweep(|_| true);
    assert_eq!(peers.len(), 1);
    assert_eq!(peers.mark(&b), PeerMark::Silent);
    peers.sweep(|origin| origin != "http://b");
    assert!(peers.is_empty());
}
