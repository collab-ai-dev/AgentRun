//! Awaiting several calls at once, without a task each: a step's calls borrow its context.

use std::future::Future;
use std::pin::Pin;
use std::task::Poll;

/// Awaits every future, concurrently, answering in order.
pub async fn join_all<F: Future>(futures: impl IntoIterator<Item = F>) -> Vec<F::Output> {
    let mut pinned: Vec<Pin<Box<F>>> = futures.into_iter().map(Box::pin).collect();
    let mut out: Vec<Option<F::Output>> = (0..pinned.len()).map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for (i, f) in pinned.iter_mut().enumerate() {
            if out[i].is_some() {
                continue;
            }
            match f.as_mut().poll(cx) {
                Poll::Ready(v) => out[i] = Some(v),
                Poll::Pending => pending = true,
            }
        }
        if pending {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await;
    out.into_iter().flatten().collect()
}

/// Awaits the futures `limit` at a time, answering in order.
pub async fn join_chunked<F: Future>(
    futures: impl IntoIterator<Item = F>,
    limit: usize,
) -> Vec<F::Output> {
    let mut out = Vec::new();
    let mut batch = Vec::new();
    for f in futures {
        batch.push(f);
        if batch.len() >= limit.max(1) {
            out.extend(join_all(std::mem::take(&mut batch)).await);
        }
    }
    if !batch.is_empty() {
        out.extend(join_all(batch).await);
    }
    out
}

#[cfg(test)]
#[path = "join.test.rs"]
mod tests;
