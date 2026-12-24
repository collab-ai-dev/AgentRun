//! Awaiting several calls at once, without a task each: a step's calls borrow its context.

use std::future::Future;
use std::pin::Pin;
use std::task::Poll;

/// Awaits the futures, at most `limit` at a time, and hands each answer to `ended` as it comes.
/// The next future starts as soon as one ends, so one that is slow holds one place. What was
/// handed over stands where the caller stops waiting.
pub async fn each<F: Future>(
    futures: impl IntoIterator<Item = F>,
    limit: usize,
    mut ended: impl FnMut(F::Output),
) {
    let mut waiting = futures.into_iter().fuse();
    let mut places: Vec<Pin<Box<F>>> = Vec::new();
    std::future::poll_fn(|cx| {
        loop {
            while places.len() < limit.max(1) {
                match waiting.next() {
                    Some(next) => places.push(Box::pin(next)),
                    None => break,
                }
            }
            let before = places.len();
            places.retain_mut(|running| match running.as_mut().poll(cx) {
                Poll::Ready(answer) => {
                    ended(answer);
                    false
                }
                Poll::Pending => true,
            });
            if places.len() == before {
                return if before == 0 {
                    Poll::Ready(())
                } else {
                    Poll::Pending
                };
            }
        }
    })
    .await;
}

/// Awaits the futures, at most `limit` at a time, answering in their order.
pub async fn join_limited<F: Future>(
    futures: impl IntoIterator<Item = F>,
    limit: usize,
) -> Vec<F::Output> {
    let mut out: Vec<(usize, F::Output)> = Vec::new();
    let mut numbered = Vec::new();
    for (at, future) in futures.into_iter().enumerate() {
        numbered.push(async move { (at, future.await) });
    }
    each(numbered, limit, |answer| out.push(answer)).await;
    out.sort_by_key(|(at, _)| *at);
    out.into_iter().map(|(_, answer)| answer).collect()
}

/// Calls that run side by side, to which more are added as they end.
#[derive(Debug)]
pub struct Running<F> {
    places: Vec<Pin<Box<F>>>,
}

impl<F> Default for Running<F> {
    fn default() -> Self {
        Running { places: Vec::new() }
    }
}

impl<F: Future> Running<F> {
    /// Adds a call. It starts at the next wait.
    pub fn push(&mut self, call: F) {
        self.places.push(Box::pin(call));
    }

    /// The answer of the next call that ends; none where none runs.
    pub async fn next(&mut self) -> Option<F::Output> {
        std::future::poll_fn(|cx| {
            for at in 0..self.places.len() {
                if let Poll::Ready(answer) = self.places[at].as_mut().poll(cx) {
                    drop(self.places.swap_remove(at));
                    return Poll::Ready(Some(answer));
                }
            }
            if self.places.is_empty() {
                Poll::Ready(None)
            } else {
                Poll::Pending
            }
        })
        .await
    }
}

#[cfg(test)]
#[path = "join.test.rs"]
mod tests;
