//! The bounds a client can make an agent hold. Each is a design goal, not measured; together
//! they size the agent's descriptor limit.

use agentrun_guest_wire::transport::AGENT_CONNECTIONS;

/// Every bound of one agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentBounds {
    /// Connections that take every class of work.
    pub connections: usize,
    /// Connections past those that take only hooks and lifecycle, control and recovery work.
    pub recovery_connections: usize,
    /// Connections to the node's own port that take every class of work.
    pub node_connections: usize,
    /// Connections to it past those that take only hooks and lifecycle, control and recovery work.
    pub node_recovery_connections: usize,
    /// Forwarded TCP connections.
    pub forwards: usize,
    /// Ordinary jobs at once, over every connection.
    pub jobs: usize,
    /// Hooks at once beside those jobs: the one that runs, and one that waits for its turn. A guest
    /// whose clients hold every job still closes its application for a capture.
    pub hook_jobs: usize,
    /// Requests in flight on one connection.
    pub in_flight_per_connection: usize,
    /// Control jobs at once.
    pub control_jobs: usize,
    /// Lifecycle jobs at once, each on a dedicated thread.
    pub lifecycle_jobs: usize,
    /// Recovery jobs at once, each on a dedicated thread.
    pub recovery_jobs: usize,
    /// Write-backs of a disk at once, each on a dedicated thread: for each of the two disks
    /// that may keep versions, one that runs and one that waits for it.
    pub write_back_jobs: usize,
    /// Processes that have not exited.
    pub live_processes: usize,
    /// File watches.
    pub watches: usize,
    /// Requests waiting for the outcome of another with the same key.
    pub duplicate_waiters: usize,
    /// Keys whose outcome may never be known.
    pub uncertain_keys: usize,
    /// Bytes queued to one connection.
    pub connection_queue_bytes: usize,
    /// Control frames the reader may queue to one connection.
    pub reader_control_frames: usize,
    /// Input bytes granted to one process and not written to it.
    pub process_input_bytes: u64,
    /// The input a process may have in flight whatever the budget.
    pub input_floor: u64,
    /// Input granted to every process past each one's floor.
    pub input_past_floor: u64,
    /// Transfers open at once.
    pub open_transfers: usize,
    /// The credit an upload is granted ahead of what is written: with every transfer open, as
    /// many times this wait for a disk.
    pub upload_window: u64,
    /// Download bytes queued to one connection.
    pub download_queue_bytes: usize,
    /// Output over every stream past each stream's floor.
    pub output_past_floor: u64,
    /// The output a stream keeps whatever the budget.
    pub ring_floor: u64,
    /// The most output a stream keeps.
    pub ring_max: u64,
    /// Answers remembered.
    pub remembered_answers: usize,
    /// Bytes of answers remembered.
    pub remembered_bytes: usize,
    /// The largest answer remembered.
    pub remembered_answer_max: usize,
    /// Exited processes kept with their output and status.
    pub exited_kept: usize,
    /// Upload keys remembered after their end.
    pub completed_uploads: usize,
    /// Frames queued on a connection's data lane.
    pub data_lane_slots: usize,
    /// Frames queued on a connection's file lane.
    pub file_lane_slots: usize,
}

impl AgentBounds {
    /// The defaults.
    pub const DEFAULT: AgentBounds = AgentBounds {
        connections: AGENT_CONNECTIONS,
        recovery_connections: 4,
        node_connections: 6,
        node_recovery_connections: 2,
        forwards: 256,
        jobs: 256,
        hook_jobs: 2,
        in_flight_per_connection: 32,
        control_jobs: 16,
        lifecycle_jobs: 2,
        recovery_jobs: 2,
        write_back_jobs: 4,
        live_processes: 1024,
        watches: 64,
        duplicate_waiters: 256,
        uncertain_keys: 256,
        connection_queue_bytes: 4 << 20,
        reader_control_frames: 64,
        process_input_bytes: 1 << 20,
        input_floor: 16 << 10,
        input_past_floor: 16 << 20,
        open_transfers: 16,
        upload_window: 2 << 20,
        download_queue_bytes: 1 << 20,
        output_past_floor: 16 << 20,
        ring_floor: 64 << 10,
        ring_max: 256 << 10,
        remembered_answers: 4096,
        remembered_bytes: 16 << 20,
        remembered_answer_max: 4 << 10,
        exited_kept: 64,
        completed_uploads: 256,
        data_lane_slots: 256,
        file_lane_slots: 16,
    };

    /// The descriptors the bounds need when every one is full and `threads` of the agent work on
    /// files: a process holds its pidfd, its three pipe ends, the child's three ends while it
    /// starts and the status pipe of its launcher; a forward its vsock stream and a dial of each
    /// family; a thread a file, its directory and the end of a pipe; and one each for a
    /// connection, a watch and a transfer. The rest is the runtime's own, the listeners, the
    /// kernel log, the guard's events file and what a library opens for a moment.
    pub fn descriptor_need(&self, threads: usize) -> u64 {
        const REST: usize = 128;
        let processes = self.live_processes * 8;
        let forwards = self.forwards * 3;
        let clients = self.connections + self.recovery_connections;
        let node = self.node_connections + self.node_recovery_connections;
        let one_each = clients + node + self.watches + self.open_transfers;
        (processes + forwards + one_each + threads * 3 + REST) as u64
    }

    /// The threads that a full agent of `blocking` threads for files and `births` for new
    /// processes has beside those that move bytes: a lifecycle, a recovery and a write-back job
    /// each has one of its own.
    pub fn threads(&self, blocking: usize, births: usize) -> usize {
        blocking + births + self.lifecycle_jobs + self.recovery_jobs + self.write_back_jobs
    }
}

impl Default for AgentBounds {
    fn default() -> AgentBounds {
        AgentBounds::DEFAULT
    }
}

#[cfg(test)]
#[path = "bounds.test.rs"]
mod tests;
