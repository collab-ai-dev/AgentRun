//! The bounds a client can make an agent hold. Each is a design goal, not measured; together
//! they size the agent's descriptor limit.

/// Every bound of one agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgentBounds {
    /// Connections that take every class of work.
    pub connections: usize,
    /// Connections past those that take only lifecycle, control and recovery work.
    pub recovery_connections: usize,
    /// Forwarded TCP connections.
    pub forwards: usize,
    /// Ordinary jobs at once, over every connection.
    pub jobs: usize,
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
    /// Input bytes queued to one process.
    pub process_input_bytes: u64,
    /// Input bytes queued to every process.
    pub all_input_bytes: u64,
    /// Transfers open at once.
    pub open_transfers: usize,
    /// The credit an upload is granted ahead of what is written.
    pub upload_window: u64,
    /// Upload bytes credited and not yet written, over every upload.
    pub upload_unwritten_bytes: u64,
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
        connections: 64,
        recovery_connections: 4,
        forwards: 256,
        jobs: 256,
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
        all_input_bytes: 32 << 20,
        open_transfers: 16,
        upload_window: 4 << 20,
        upload_unwritten_bytes: 32 << 20,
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

    /// The descriptors the bounds need when every one is full: a process holds its pidfd, its
    /// three pipe ends, the child's three ends while it starts and the status pipe of its
    /// launcher; a forward its vsock stream and a dial of each family; and one each for a
    /// watch, a transfer, the two listeners, the kernel log and the guard's events file.
    pub fn descriptor_need(&self) -> u64 {
        let processes = self.live_processes as u64 * 8;
        let forwards = self.forwards as u64 * 3;
        processes + forwards + self.watches as u64 + self.open_transfers as u64 + 4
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
