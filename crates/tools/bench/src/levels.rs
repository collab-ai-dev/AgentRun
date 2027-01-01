//! The levels bench: the latencies a lab measures against one running node, a level at a time.
//!
//! Each level runs `--warmup` unmeasured rounds and its measured ones, by the reference's
//! defaults (30 samples, 3 warm-up, 2 vCPU / 2 GiB, a 60 s create timeout, the node's native
//! network on every create). A span starts just before its request is sent and ends once its
//! answer is decoded; deletes, stock builds, scrapes and waits fall outside it. The client
//! retries nothing and the first error aborts the run: a refusal is not retried and a failure is
//! not tolerated. No level runs beside warm stock it does not take.
//!
//! - `warm`: takes of a warm stock of `--pool-size`, built in rounds outside the spans, each build
//!   timed apart; every take served from the stock.
//! - `snapshot`: restores of the template's startup snapshot, or of `--from-snapshot` (`take`: a
//!   checkpoint the level builds, a boot of the template whose snapshot is timed apart before the
//!   guest is deleted); every restore served from the snapshot. With `--concurrency` above one, a
//!   closed-loop burst of `--samples` restores kept `--concurrency` deep: a completion is a
//!   restore and its kill, and the rate window runs from the first completion to the last.
//! - `template`: boots of `--template` that take no stock, each served from the template, each
//!   attributed to the process pool's hit, miss, both or neither; with `--concurrency` above one,
//!   a closed-loop burst of them.
//! - `exec`: one exec of `--exec-argv` per sample in one guest.
//! - `supply`: synchronous batches of `--batch-size` (20) boots sent at once, in sandboxes a
//!   second.
//! - `density`: the host's `MemAvailable` each idle sandbox gives up: batches of `--batch-size`
//!   (16) creates at once, `--density-settle-secs` before each and of idle after it, `--warmup`
//!   unmeasured batches, the p50 of the measured ones; it counts only at 2 vCPUs and 2 GiB.
//! - `arrival`: takes of a warm stock of `--pool-size` at each of `--arrival-rates` (25, 50, 100,
//!   200 and 400 a second), open loop, each rate after the stock refilled.
//! - `fanout`: restores of one checkpoint the level takes (or of `--from-snapshot`) up to
//!   `--samples`, none torn down until all are built.
//! - `churn`: `--population` slots that each boot a guest, run `--exec-argv` in it, keep it for
//!   `--dwell-ms` and up to `--dwell-spread-ms` more, and end it, for `--duration-secs`. Its
//!   creates and commands after `--warmup-secs`, and the line through every gauge of the node
//!   that counts something: one that grows, or stays above its start after the end, fails it.
//! - `pause`: one guest paused with its memory, left for `--paused-secs`, resumed, and asked for
//!   `--exec-argv` at once, a sample at a time: the pause, the resume (the level's own figure) and
//!   the first command, each apart. It names no shape of its own, so a guest of another system
//!   is measured with `--template`, `--vcpus`, `--mem-mib`, `--create-timeout-secs` and a command
//!   of that system.
//!
//! The node answers no phase timing on a create, so a sequential level's phases come from the
//! deltas of the node's `/metrics` around each measured create; a burst has none. A report
//! carries its authority, its host and the host's pressure stall, and is judged by a baseline's
//! bands and by the level's target.

pub mod args;
pub mod baseline;
pub mod churn;
pub mod error;
pub mod metrics;
pub mod node;
pub mod pause;
pub mod report;
pub mod run;
pub mod stock;
