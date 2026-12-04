use super::*;

#[tokio::test]
async fn every_future_answers_in_order() {
    let futures = (0..5u32).map(|i| async move {
        tokio::task::yield_now().await;
        i * 2
    });
    assert_eq!(join_all(futures).await, vec![0, 2, 4, 6, 8]);
}

#[tokio::test]
async fn chunks_keep_the_order() {
    let futures = (0..7u32).map(|i| async move { i });
    assert_eq!(join_chunked(futures, 3).await, (0..7).collect::<Vec<_>>());
    let none: Vec<std::future::Ready<u32>> = Vec::new();
    assert!(join_chunked(none, 3).await.is_empty());
}
