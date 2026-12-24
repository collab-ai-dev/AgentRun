use super::*;
use crate::testkit::{Rig, node_record};

#[tokio::test]
async fn the_registry_follows_the_feed_and_starts_over_where_it_went_back() {
    let rig = Rig::new();
    let set = |records: Vec<NodeRecord>| rig.store.state.lock().registry = records;
    set(vec![
        node_record("n1", 1, true),
        node_record("n2", 2, false),
    ]);
    let feed = RegistryFeed::default();
    let first = feed.refresh(&rig.store).await.unwrap();
    assert_eq!(first.admitted_records().count(), 1);
    assert_eq!(first.withdrawn_records().count(), 1);
    // Nothing changed: the same registry, with nothing copied.
    let again = feed.refresh(&rig.store).await.unwrap();
    assert!(Arc::ptr_eq(&first, &again));
    // The feed answers a revision below the one held: a row that is gone from it is gone here.
    set(vec![node_record("n1", 3, true)]);
    let restored = feed.refresh(&rig.store).await.unwrap();
    assert_eq!(restored.records().count(), 1);
    assert_eq!(first.records().count(), 2, "a registry given out stays");
    rig.store.state.lock().unavailable.insert("node_changes");
    assert!(feed.refresh(&rig.store).await.is_err());
    rig.store.state.lock().unavailable.clear();
    let after = feed.refresh(&rig.store).await.unwrap();
    assert!(Arc::ptr_eq(&restored, &after));
}
