//! Peers that go wrong: what a node or the store does with a call is scripted by the call's name,
//! and every body a peer is sent is checked against the contract.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use agentrun_cp_api::transport::ANSWER_MAX_BYTES;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use parking_lot::Mutex;
use tokio::sync::Notify;

use super::contract::{Operation, operations};
use super::life::{refusing, what};
use super::{Cell, STORE};

/// Words of a peer or a proxy that no caller may read.
pub const MARKER: &str = "marker-of-10.1.2.3";

/// What a peer does with one call.
#[derive(Clone, Debug)]
pub enum Act {
    /// It refuses by the contract: status, code and retryability.
    Refuse(StatusCode, &'static str, bool),
    /// A proxy before it answers with a page of its own.
    Page(StatusCode),
    /// It ends the connection before it did anything.
    Drop,
    /// It does what it was asked, and nothing of its answer arrives.
    EffectThenDrop,
    /// It does what it was asked, and half of its answer arrives.
    EffectThenCut,
    /// It does what it was asked, and answers more than a replica reads.
    EffectThenFlood,
    /// It takes the call and never answers.
    Hang,
    /// It answers this body, whatever was asked.
    Say(serde_json::Value),
    /// It waits for the test before it does anything.
    Hold(Arc<Notify>),
}

/// The scripts of a cell's peers, and the calls they were sent.
#[derive(Clone)]
pub struct Acts {
    contract: Arc<Vec<Operation>>,
    scripts: Arc<Mutex<BTreeMap<String, VecDeque<Act>>>>,
    calls: Arc<Mutex<Vec<String>>>,
}

impl Acts {
    /// Puts itself before every peer of `cell`. A call's name is `peer METHOD what`.
    pub fn over(cell: &Cell) -> Self {
        let acts = Acts {
            contract: Arc::new(operations("internal")),
            scripts: Arc::default(),
            calls: Arc::default(),
        };
        for node in &cell.nodes {
            acts.before(cell, &node.origin, node.router());
        }
        acts.before(cell, STORE, cell.store.clone());
        acts
    }

    fn before(&self, cell: &Cell, origin: &str, router: Router) {
        let (acts, peer) = (
            self.clone(),
            origin.trim_start_matches("http://").to_owned(),
        );
        let layer = from_fn(move |request: Request, next: Next| {
            let (acts, peer) = (acts.clone(), peer.clone());
            async move { acts.act(&peer, request, next).await }
        });
        cell.transport.serve(origin, router.layer(layer));
    }

    /// The next call of this name goes so.
    pub fn next(&self, call: &str, act: Act) {
        let mut scripts = self.scripts.lock();
        scripts.entry(call.to_owned()).or_default().push_back(act);
    }

    /// The calls since the last time.
    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock())
    }

    /// Whether every scripted call was made.
    pub fn played(&self) -> bool {
        self.scripts.lock().values().all(VecDeque::is_empty)
    }

    async fn act(&self, peer: &str, request: Request, next: Next) -> Response {
        let call = format!("{peer} {} {}", request.method(), what(request.uri().path()));
        self.calls.lock().push(call.clone());
        let request = self.checked(&call, request).await;
        let act = self
            .scripts
            .lock()
            .get_mut(&call)
            .and_then(VecDeque::pop_front);
        match act {
            None => next.run(request).await,
            Some(Act::Refuse(status, code, retryable)) => refusing(status, code, retryable),
            Some(Act::Page(status)) => (
                status,
                [(header::CONTENT_TYPE, "text/html")],
                format!("<html>{MARKER}</html>"),
            )
                .into_response(),
            Some(Act::Drop) => cut(Bytes::new()),
            Some(Act::EffectThenDrop) => {
                next.run(request).await;
                cut(Bytes::new())
            }
            Some(Act::EffectThenCut) => {
                let answer = next.run(request).await.into_body();
                let answer = to_bytes(answer, ANSWER_MAX_BYTES).await.unwrap();
                cut(answer.slice(..answer.len() / 2))
            }
            Some(Act::EffectThenFlood) => {
                next.run(request).await;
                vec![b' '; ANSWER_MAX_BYTES + 1].into_response()
            }
            Some(Act::Hang) => std::future::pending().await,
            Some(Act::Say(body)) => axum::Json(body).into_response(),
            Some(Act::Hold(gate)) => {
                gate.notified().await;
                next.run(request).await
            }
        }
    }

    /// The request, whose body is one its operation takes.
    async fn checked(&self, call: &str, request: Request) -> Request {
        let (parts, body) = request.into_parts();
        let body = to_bytes(body, 64 << 20).await.unwrap();
        let schema = self
            .contract
            .iter()
            .filter(|o| o.method == parts.method && o.serves(parts.uri.path()))
            .max_by_key(|o| o.path.contains("}:"))
            .and_then(|o| o.body.as_deref());
        if let Some(schema) = schema {
            let value = serde_json::from_slice(&body)
                .unwrap_or_else(|error| panic!("{call}: the body is no JSON: {error}"));
            let verdict = agentrun_internal_api::validate::validate(schema, &value);
            assert!(
                matches!(verdict, Some(Ok(()))),
                "{call}: {schema}: {verdict:?}: {value}"
            );
        }
        Request::from_parts(parts, Body::from(body))
    }
}

/// A success of which `sent` arrives before the connection ends.
fn cut(sent: Bytes) -> Response {
    let pieces = [Ok(sent), Err(std::io::Error::other("the connection ended"))];
    Body::from_stream(tokio_stream::iter(pieces)).into_response()
}
