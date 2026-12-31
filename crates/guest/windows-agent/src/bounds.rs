//! The service's bounds. The first group is the Windows profile's own; the second fixes what the
//! profile leaves open, each at the smallest value that keeps its bound of the first group whole.

use std::time::Duration;

/// Every bound of the agent service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    /// Agent wire connections, the management port's included.
    pub connections: usize,
    /// Executions running at once.
    pub running_executions: usize,
    /// Exited executions kept with their output and status (`MAX_EXITED`).
    pub exited_kept: usize,
    /// Upload records: open uploads and ended uploads' results (`MAX_RECORDS`).
    pub upload_records: usize,
    /// Output chunks queued to one connection.
    pub output_chunks: usize,
    /// The bytes of those chunks.
    pub output_bytes: usize,
    /// The credit an upload is granted ahead of what is written.
    pub upload_window: u64,
    /// The step the credit moves by: the window is four of them.
    pub upload_chunk: u64,
    /// The deadline of one socket read or write (`IO_TIMEOUT`).
    pub io_timeout: Duration,
    /// How long a peer may take to say hello.
    pub hello_timeout: Duration,
    /// How long the reader waits for the peer to read what the reader answered it.
    pub answer_timeout: Duration,
    /// How long startup retries a listener (`LISTEN_TIMEOUT`).
    pub listen_timeout: Duration,
    /// The pause between two startup attempts.
    pub listen_retry: Duration,
    /// The silence after which a connection sends a keepalive.
    pub keepalive_after: Duration,

    /// Management connections, apart from the work connections so that a node always reaches
    /// the bootstrap and the resume.
    pub management_connections: usize,
    /// Forwarded TCP connections; a forward at the bound waits for its prelude, then is refused.
    pub forwards: usize,
    /// Requests running at once over every connection, one thread each.
    pub jobs: usize,
    /// Control frames the reader queues to one connection; a peer that stops reading them is
    /// dropped.
    pub control_frames: usize,
    /// The output each stream of an execution keeps for a replay by offset.
    pub stream_replay_bytes: u64,
    /// The largest read of a process's pipe, and so of one output frame's bytes.
    pub output_read_bytes: usize,
    /// Input bytes that one execution holds until its process reads them: the credit its client is
    /// granted ahead of what the process read.
    pub process_input_bytes: u64,
    /// Connections that wait for the exit of one execution, beside the one that has its output.
    pub exit_watches: usize,
    /// Transfers open at once.
    pub open_transfers: usize,
    /// The bytes of one download frame.
    pub download_chunk: usize,
    /// The stack of each thread the service starts.
    pub thread_stack: usize,
}

impl Bounds {
    /// The service's bounds.
    pub const DEFAULT: Bounds = Bounds {
        connections: 32,
        running_executions: 32,
        exited_kept: 64,
        upload_records: 1024,
        output_chunks: 32,
        output_bytes: 4 << 20,
        upload_window: 1 << 20,
        upload_chunk: 256 << 10,
        io_timeout: Duration::from_secs(40),
        hello_timeout: Duration::from_secs(10),
        answer_timeout: Duration::from_secs(5),
        listen_timeout: Duration::from_secs(120),
        listen_retry: Duration::from_secs(1),
        keepalive_after: agentrun_guest_wire::handshake::KEEPALIVE_AFTER,

        management_connections: 4,
        forwards: 32,
        jobs: 32,
        control_frames: 64,
        stream_replay_bytes: 128 << 10,
        output_read_bytes: 64 << 10,
        process_input_bytes: 1 << 20,
        exit_watches: 8,
        open_transfers: 32,
        download_chunk: 256 << 10,
        thread_stack: 256 << 10,
    };
}

impl Default for Bounds {
    fn default() -> Bounds {
        Bounds::DEFAULT
    }
}

#[cfg(test)]
#[path = "bounds.test.rs"]
mod tests;
