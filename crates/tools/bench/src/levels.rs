//! The levels bench: the latencies a lab measures against one running node, a level at a time.
//!
//! Each level runs `--warmup` unmeasured rounds and `--samples` measured ones, by the reference's
//! defaults (30 samples, 3 warm-up, 2 vCPU / 2 GiB, the node's native network on every create).
//! A span starts just before its request is sent and ends once its answer is decoded; deletes,
//! stock builds and waits fall outside it. The first error aborts the run: a refusal is not
//! retried and a failure is not tolerated.
//!
//! - `warm`: takes of a warm stock of `--pool-size`, built in rounds outside the spans, each build
//!   timed apart.
//! - `snapshot`: restores of the template's startup snapshot, or of `--from-snapshot`; with
//!   `--concurrency` above one, a burst of `--samples` restores kept `--concurrency` deep, whose
//!   rate window opens at the first completion.
//! - `template`: boots of `--template` that take no stock.
//! - `exec`: one exec of `--exec-argv` per sample in one guest.
//! - `supply`: how long the warm stock takes to refill after `--pool-size` takes.
//! - `density`: batches of `--batch-size` creates at once, `--warmup` unmeasured batches first,
//!   `--density-settle-secs` between batches; the batch time is the slowest create's answer.
//! - `arrival`: creates at each of `--arrival-rates` a second, open loop.
//!
//! The node answers no phase timing on a create, so a level's phases come from the deltas of the
//! node's `/metrics` around one create alone; a burst has none. Each level fails a create its own
//! way (`template`, `snapshot`, `warm`) did not serve.

pub mod args;
pub mod baseline;
pub mod error;
pub mod metrics;
pub mod node;
pub mod report;
pub mod run;
pub mod stock;
