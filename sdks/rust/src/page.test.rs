use std::sync::Arc;

use parking_lot::Mutex;

use super::*;
use crate::error::Error;

/// A pager over `pages`, each answered for the cursor of the page before; records each cursor.
fn pager(pages: Vec<Page<u32>>, seen: Arc<Mutex<Vec<Option<String>>>>) -> Pager<u32> {
    let pages = Arc::new(Mutex::new(pages.into_iter()));
    Pager::new(None, move |cursor| {
        seen.lock().push(cursor);
        let page = pages.lock().next();
        async move {
            page.ok_or_else(|| {
                InvalidArgumentSnafu {
                    what: "page",
                    reason: "no more pages".to_string(),
                }
                .build()
            })
        }
    })
}

fn page(items: &[u32], next: Option<&str>) -> Page<u32> {
    Page::whole(items.to_vec(), next.map(str::to_string))
}

#[tokio::test]
async fn items_follow_the_cursors_to_the_end() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut pager = pager(
        vec![
            page(&[1, 2], Some("c1")),
            page(&[], Some("c2")),
            page(&[3], None),
        ],
        Arc::clone(&seen),
    );
    let mut items = Vec::new();
    while let Some(item) = pager.next().await {
        items.push(item.unwrap());
    }
    assert_eq!(items, vec![1, 2, 3]);
    assert_eq!(
        *seen.lock(),
        vec![None, Some("c1".to_string()), Some("c2".to_string())]
    );
    assert!(pager.next().await.is_none());
    assert!(pager.next_page().await.is_none());
    assert_eq!(pager.cursor(), None);
}

#[tokio::test]
async fn collect_gathers_every_page() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let pager = pager(vec![page(&[1], Some("a")), page(&[2, 3], None)], seen);
    assert_eq!(pager.collect().await.unwrap(), vec![1, 2, 3]);
}

#[tokio::test]
async fn collect_keeps_items_already_fetched() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut pager = pager(vec![page(&[1, 2], Some("a")), page(&[3], None)], seen);
    assert_eq!(pager.next().await.unwrap().unwrap(), 1);
    assert_eq!(pager.collect().await.unwrap(), vec![2, 3]);
}

#[tokio::test]
async fn an_error_ends_the_pager_and_keeps_its_cursor() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut pager = pager(vec![page(&[1], Some("c1"))], seen);
    assert!(pager.next_page().await.unwrap().is_ok());
    assert_eq!(pager.cursor(), Some("c1"));
    let error = pager.next_page().await.unwrap().unwrap_err();
    assert!(matches!(error, Error::InvalidArgument { .. }));
    assert!(pager.next_page().await.is_none());
    assert_eq!(pager.cursor(), Some("c1"));
}

#[tokio::test]
async fn partial_pages_are_remembered() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut first = page(&[1], Some("c"));
    first.unreached_nodes = vec!["n1".to_string()];
    let mut second = page(&[2], None);
    second.unreached_nodes = vec!["n1".to_string(), "n2".to_string()];
    second.anchors_unread = true;
    let mut pager = pager(vec![first, second], seen);
    while pager.next().await.is_some() {}
    assert_eq!(pager.unreached_nodes(), ["n1", "n2"]);
    assert!(pager.anchors_unread());
    assert!(format!("{pager:?}").contains("done: true"));
}

#[test]
fn the_page_bounds_are_checked_before_sending() {
    assert_eq!(PageQuery::default().encoded().unwrap(), "");
    assert_eq!(PageQuery::limit(5).encoded().unwrap(), "limit=5");
    let query = PageQuery {
        cursor: Some("a b".to_string()),
        limit: Some(1000),
    };
    assert_eq!(query.encoded().unwrap(), "cursor=a%20b&limit=1000");
    assert!(PageQuery::limit(0).encoded().is_err());
    assert!(PageQuery::limit(1001).encoded().is_err());
    let long = PageQuery {
        cursor: Some("c".repeat(4097)),
        limit: None,
    };
    assert!(long.encoded().is_err());
    let empty = PageQuery {
        cursor: Some(String::new()),
        limit: None,
    };
    assert!(empty.encoded().is_err());
}
