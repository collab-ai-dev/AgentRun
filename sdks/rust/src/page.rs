//! Pagination: every list answers a page and `next_cursor`, `null` at the end.

use std::collections::VecDeque;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use crate::endpoint::Query;
use crate::error::{InvalidArgumentSnafu, Result};

/// The page bounds of a list: an opaque cursor from `next_cursor`, and a limit of 1 to 1,000
/// (the server's default is 100).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageQuery {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
}

impl PageQuery {
    /// The first page, of at most `limit` items.
    pub fn limit(limit: u32) -> Self {
        PageQuery {
            cursor: None,
            limit: Some(limit),
        }
    }

    /// The encoded query of the bounds, checked.
    pub(crate) fn encoded(&self) -> Result<String> {
        self.check()?;
        let mut query = Query::default();
        query.push_opt("cursor", self.cursor.as_deref());
        query.push_opt("limit", self.limit);
        Ok(query.as_str().to_string())
    }

    /// Checks the bounds the server would refuse.
    pub(crate) fn check(&self) -> Result<()> {
        if let Some(limit) = self.limit
            && !(1..=1000).contains(&limit)
        {
            return InvalidArgumentSnafu {
                what: "limit",
                reason: format!("a limit is 1 to 1,000, not {limit}"),
            }
            .fail();
        }
        if let Some(cursor) = &self.cursor
            && !(1..=4096).contains(&cursor.len())
        {
            return InvalidArgumentSnafu {
                what: "cursor",
                reason: "a cursor is 1 to 4,096 bytes".to_string(),
            }
            .fail();
        }
        Ok(())
    }
}

/// One page of a list.
#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// The cursor of the next page; `None` at the end.
    pub next_cursor: Option<String>,
    /// The nodes whose answer a sandbox list did not get; empty for every other list.
    pub unreached_nodes: Vec<String>,
    /// Whether a sandbox list could not read the archived sandboxes.
    pub anchors_unread: bool,
}

impl<T> Page<T> {
    /// A page of a list that is never partial.
    pub(crate) fn whole(items: Vec<T>, next_cursor: Option<String>) -> Self {
        Page {
            items,
            next_cursor,
            unreached_nodes: Vec::new(),
            anchors_unread: false,
        }
    }
}

type PageFuture<T> = Pin<Box<dyn Future<Output = Result<Page<T>>> + Send>>;
type Fetch<T> = Box<dyn FnMut(Option<String>) -> PageFuture<T> + Send>;

/// Walks a list page by page, or item by item, following `next_cursor`.
///
/// After an error the pager ends: a new pager from the last cursor resumes it.
pub struct Pager<T> {
    fetch: Fetch<T>,
    cursor: Option<String>,
    done: bool,
    buffer: VecDeque<T>,
    unreached_nodes: Vec<String>,
    anchors_unread: bool,
}

impl<T> fmt::Debug for Pager<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pager")
            .field("cursor", &self.cursor)
            .field("done", &self.done)
            .field("buffered", &self.buffer.len())
            .finish()
    }
}

impl<T: Send + 'static> Pager<T> {
    /// A pager that fetches each page with `fetch`, from `cursor`.
    pub(crate) fn new<F, Fut>(cursor: Option<String>, mut fetch: F) -> Self
    where
        F: FnMut(Option<String>) -> Fut + Send + 'static,
        Fut: Future<Output = Result<Page<T>>> + Send + 'static,
    {
        Pager {
            fetch: Box::new(move |cursor| Box::pin(fetch(cursor))),
            cursor,
            done: false,
            buffer: VecDeque::new(),
            unreached_nodes: Vec::new(),
            anchors_unread: false,
        }
    }

    /// The next page, or `None` after the last one.
    pub async fn next_page(&mut self) -> Option<Result<Page<T>>> {
        if self.done {
            return None;
        }
        match (self.fetch)(self.cursor.clone()).await {
            Ok(page) => {
                self.cursor.clone_from(&page.next_cursor);
                self.done = page.next_cursor.is_none();
                for node in &page.unreached_nodes {
                    if !self.unreached_nodes.contains(node) {
                        self.unreached_nodes.push(node.clone());
                    }
                }
                self.anchors_unread |= page.anchors_unread;
                Some(Ok(page))
            }
            Err(error) => {
                self.done = true;
                Some(Err(error))
            }
        }
    }

    /// The next item, fetching the next page when the current one is used up.
    pub async fn next(&mut self) -> Option<Result<T>> {
        loop {
            if let Some(item) = self.buffer.pop_front() {
                return Some(Ok(item));
            }
            match self.next_page().await? {
                Ok(page) => self.buffer.extend(page.items),
                Err(error) => return Some(Err(error)),
            }
        }
    }

    /// Every remaining item.
    pub async fn collect(mut self) -> Result<Vec<T>> {
        let mut items: Vec<T> = self.buffer.drain(..).collect();
        while let Some(page) = self.next_page().await {
            items.extend(page?.items);
        }
        Ok(items)
    }

    /// The cursor the next page is fetched from; `None` before the first page and at the end.
    pub fn cursor(&self) -> Option<&str> {
        self.cursor.as_deref()
    }

    /// The nodes any page so far could not reach (sandbox lists only).
    pub fn unreached_nodes(&self) -> &[String] {
        &self.unreached_nodes
    }

    /// Whether any page so far could not read the archived sandboxes (sandbox lists only).
    pub fn anchors_unread(&self) -> bool {
        self.anchors_unread
    }
}

#[cfg(test)]
#[path = "page.test.rs"]
mod tests;
