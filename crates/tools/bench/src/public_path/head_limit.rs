//! `agentrun-bench-head-limit`: what the HTTP/1.1 parser's limit on the number of headers costs.
//! Without a limit the parser keeps its arrays for 100 headers on the stack; with one it allocates
//! two arrays of that length for each request. The bench serves requests of `--headers` headers and
//! answers of 1 KiB over one kept connection in memory, so that nothing but the library is counted.
//!
//! It prints one JSON report. The rounds of the limits are interleaved, so that a change of the
//! host's load meets each alike.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::convert::Infallible;
use std::pin::Pin;
use std::process::ExitCode;
use std::task::{Context, Poll};
use std::time::Instant;

use agentrun_allocator as _;
use agentrun_bench::head::{Figures, Head, Metrics};
use agentrun_bench::stats::Summary;
use bytes::Bytes;
use clap::Parser;
use http_body_util::Full;
use hyper::rt::ReadBufCursor;
use hyper::service::service_fn;
use hyper::{Request, Response};
use serde::Serialize;

/// The flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-head-limit", version)]
struct Flags {
    /// The headers of each request.
    #[arg(long, default_value_t = 10)]
    headers: usize,
    /// The limits compared; 0 for none.
    #[arg(long, value_delimiter = ',', default_value = "0,128,264,512")]
    limits: Vec<usize>,
    /// The requests of a round.
    #[arg(long, default_value_t = 200_000)]
    requests: usize,
    /// The rounds of each limit.
    #[arg(long, default_value_t = 9)]
    rounds: usize,
}

/// One limit.
#[derive(Debug, Serialize)]
struct Limit {
    /// The headers the parser takes; 0 where no limit is set.
    limit: usize,
    /// The headers of each request.
    headers: usize,
    /// Nanoseconds for one request, by round.
    ns: Vec<f64>,
    /// Their median.
    median_ns: Option<f64>,
}

impl Figures for Limit {
    fn figures(&self, metrics: &mut Metrics) {
        let name = format!("limit {}/{}/ns", self.limit, self.headers);
        metrics.lower(name, self.median_ns, "ns");
    }
}

/// A client in memory: the same request again and again, and no eye for the answers.
struct Client {
    request: Bytes,
    left: usize,
}

impl hyper::rt::Read for Client {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        mut buf: ReadBufCursor<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.left > 0 {
            self.left -= 1;
            buf.put_slice(&self.request);
        }
        Poll::Ready(Ok(()))
    }
}

impl hyper::rt::Write for Client {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn is_write_vectored(&self) -> bool {
        true
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        Poll::Ready(Ok(bufs.iter().map(|b| b.len()).sum()))
    }
}

fn request(headers: usize) -> Bytes {
    let mut text = String::from("GET /sandbox/x/8080/ HTTP/1.1\r\nHost: ingress.example.test\r\n");
    for n in 1..headers {
        text.push_str(&format!(
            "x-header-number-{n}: a value of common length\r\n"
        ));
    }
    text.push_str("\r\n");
    text.into()
}

/// The nanoseconds of one request of a round, if every one was answered.
async fn round(limit: usize, client: Client) -> Option<f64> {
    let requests = client.left;
    let body = Bytes::from(vec![b'a'; 1024]);
    let answered = Cell::new(0);
    let mut builder = hyper::server::conn::http1::Builder::new();
    if limit > 0 {
        builder.max_headers(limit);
    }
    let started = Instant::now();
    // The client leaves with its last request, which the library calls an incomplete message.
    let _ = builder
        .serve_connection(
            client,
            service_fn(|_: Request<_>| {
                answered.set(answered.get() + 1);
                let answer = Response::new(Full::new(body.clone()));
                async move { Ok::<_, Infallible>(answer) }
            }),
        )
        .await;
    let time = started.elapsed().as_secs_f64() * 1e9 / requests as f64;
    (answered.get() == requests).then_some(time)
}

fn main() -> ExitCode {
    let flags = Flags::parse();
    let head = Head::open("head-limit", false);
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() else {
        return ExitCode::FAILURE;
    };
    let mut times = vec![Vec::new(); flags.limits.len()];
    for _ in 0..flags.rounds {
        for (limit, times) in flags.limits.iter().zip(&mut times) {
            let client = Client {
                request: request(flags.headers),
                left: flags.requests,
            };
            let Some(time) = runtime.block_on(round(*limit, client)) else {
                eprintln!("agentrun-bench-head-limit: limit {limit}: a request had no answer");
                return ExitCode::FAILURE;
            };
            times.push(time);
        }
    }
    let cells: Vec<Limit> = flags
        .limits
        .iter()
        .zip(times)
        .map(|(limit, ns)| Limit {
            limit: *limit,
            headers: flags.headers,
            median_ns: Summary::of(&ns).map(|summary| summary.p50),
            ns,
        })
        .collect();
    if let Err(error) = head.print(&cells) {
        eprintln!("agentrun-bench-head-limit: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
