//! Processes: executions and sessions belong to the sandbox, not to a connection.
//!
//! - Each output stream is read whether or not a client is attached, into a ring addressed by
//!   offset, so a detached process never blocks; an attached client more than its ring's window
//!   behind stops the stream's reader, so a slow client slows its process as a pipe would.
//! - Input carries its offset: bytes already accepted are skipped and a gap is refused.
//! - A leader stays unreaped until its output drains. What an execution leaves running may write on
//!   through the streams it inherited, so its exit waits until each has ended, as a shell's pipe
//!   does. Streams get 2 s to end once the process is killed, and after the leader of a session or
//!   of a supervised execution, whose end is what others wait for; the time counts only while no
//!   attached client holds them back.
//! - One connection is attached at a time; it receives each stream from the offset it named,
//!   then live output, then the exit frame after every byte.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_agent_state::{
    ByteBudget, InputLedger, InputOffer, OutputRing, ProcessKind, ProcessRef, RingLimits,
};
use agentrun_guest_wire::operations::{
    ExecResult, ExitFrame, GuestFrame, OutputStream, SessionExitFrame, StreamOffset, StreamReplay,
};
use bytes::{Bytes, BytesMut};
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until};

use crate::frames::{execution_output, session_output, stream_name};
use crate::platform::{ExitInfo, ProcessControl, ProcessInput, ProcessOutput, Signal};
use crate::writer::{Frame, Outbox};

/// Bytes read from a stream at once.
const READ_CHUNK: u64 = 32 * 1024;
/// The least room of a block that another read goes into. A ring keeps slices of the blocks it was
/// read into, so a block holds the reads that fit it: one block for each short read would hold
/// many times what the ring counts. With this rest a block is used for three quarters at least.
const BLOCK_REST: u64 = READ_CHUNK / 4;
/// The most bytes of one output frame.
const FRAME_DATA: usize = 64 * 1024;
/// The time a stream gets to end after its leader, where it is given one.
const STREAM_GRACE: Duration = Duration::from_secs(2);
/// The longest grace of a kill.
const KILL_GRACE_MAX: Duration = Duration::from_secs(60);

/// One process: its streams, its input, its end and the connection attached to it.
pub(crate) struct Process {
    pub(crate) reference: ProcessRef,
    pub(crate) name: Option<String>,
    pub(crate) pid: u32,
    control: Box<dyn ProcessControl>,
    state: Mutex<State>,
    changes: watch::Sender<u64>,
    oom_killed: AtomicBool,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

impl std::fmt::Debug for Process {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Process")
            .field("reference", &self.reference)
            .field("name", &self.name)
            .field("pid", &self.pid)
            .finish()
    }
}

struct Stream {
    kind: OutputStream,
    ring: OutputRing,
}

struct Attachment {
    generation: u64,
    offsets: Vec<u64>,
}

struct State {
    streams: Vec<Stream>,
    input: InputLedger,
    queue: VecDeque<Bytes>,
    queued: u64,
    input_closed: bool,
    leader: Option<ExitInfo>,
    finished: Option<ExitInfo>,
    attachment: Option<Attachment>,
    generations: u64,
    killed: bool,
    /// A kill gave the leader time: its group gets SIGKILL when that is over, or once the leader
    /// ended, before it is reaped.
    kill_due: bool,
}

/// What an input frame came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InputResult {
    /// Taken; `accepted` is the input's offset now.
    Taken { accepted: u64 },
    /// Room ended: the bytes from `accepted` on were refused.
    Short { accepted: u64 },
    /// The frame starts past `accepted`.
    Gap { accepted: u64 },
    /// The input ended before these bytes.
    Closed { accepted: u64 },
}

/// The next thing an attached connection receives.
enum Next {
    Output {
        index: usize,
        offset: u64,
        data: Bytes,
    },
    Exit(ExitInfo),
    Wait,
    Detached,
}

/// What a process's feeder does next.
enum Feed {
    Chunk(Bytes),
    End,
    Wait,
    Done,
}

/// The limits and budgets the processes share.
#[derive(Debug)]
pub(crate) struct Budgets {
    pub(crate) rings: RingLimits,
    pub(crate) output: ByteBudget,
    pub(crate) input: ByteBudget,
    pub(crate) process_input: u64,
}

impl Process {
    pub(crate) fn new(
        reference: ProcessRef,
        name: Option<String>,
        pid: u32,
        streams: &[OutputStream],
        control: Box<dyn ProcessControl>,
    ) -> Process {
        Process {
            reference,
            name,
            pid,
            control,
            state: Mutex::new(State {
                streams: streams
                    .iter()
                    .map(|kind| Stream {
                        kind: *kind,
                        ring: OutputRing::new(),
                    })
                    .collect(),
                input: InputLedger::new(),
                queue: VecDeque::new(),
                queued: 0,
                input_closed: false,
                leader: None,
                finished: None,
                attachment: None,
                generations: 0,
                killed: false,
                kill_due: false,
            }),
            changes: watch::channel(0).0,
            oom_killed: AtomicBool::new(false),
            tasks: Mutex::new(Vec::new()),
        }
    }

    fn bump(&self) {
        self.changes
            .send_modify(|version| *version = version.wrapping_add(1));
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    pub(crate) fn add_task(&self, task: JoinHandle<()>) {
        self.tasks.lock().push(task);
    }

    /// Whether the guest's OOM handling ended the leader.
    pub(crate) fn oom_killed(&self) -> bool {
        self.oom_killed.load(Ordering::Acquire)
    }

    /// The guest's OOM handling ended the leader; marks it only while it is unreaped.
    pub(crate) fn mark_oom_killed(&self) -> bool {
        let state = self.state.lock();
        if state.finished.is_some() {
            return false;
        }
        self.oom_killed.store(true, Ordering::Release);
        true
    }

    /// Marks the leader, which ended as `ended`, where the platform knows it ended for memory.
    fn look_for_memory_end(&self, ended: &ExitInfo) {
        if !self.oom_killed() && self.control.oom_killed(ended) {
            self.mark_oom_killed();
        }
    }

    /// The process's end, once its output drained.
    pub(crate) fn finished(&self) -> Option<ExitInfo> {
        self.state.lock().finished.clone()
    }

    /// Whether a kill or close ended it on purpose.
    pub(crate) fn killed(&self) -> bool {
        self.state.lock().killed
    }

    /// Offers input of `len` bytes at `offset`; bytes taken are queued for the feeder.
    pub(crate) fn offer_input(
        &self,
        offset: u64,
        data: Bytes,
        eof: bool,
        budgets: &Budgets,
    ) -> InputResult {
        let mut state = self.state.lock();
        if state.input_closed && data.is_empty() && !eof {
            return InputResult::Taken {
                accepted: state.input.accepted(),
            };
        }
        // The room is held before the ledger accepts a byte: what another process takes meanwhile
        // is not promised twice.
        let own_room = budgets.process_input.saturating_sub(state.queued);
        let held = (budgets.input).take_up_to(own_room.min(data.len() as u64));
        let offer = state.input.offer(offset, data.len(), eof, held);
        let taken = match &offer {
            InputOffer::Take(take) => take.take as u64,
            InputOffer::Gap { .. } | InputOffer::Closed { .. } => 0,
        };
        budgets.input.give(held.saturating_sub(taken));
        let result = match offer {
            InputOffer::Gap { accepted } => return InputResult::Gap { accepted },
            InputOffer::Closed { accepted } => return InputResult::Closed { accepted },
            InputOffer::Take(take) => {
                if take.take > 0 {
                    let chunk = data.slice(take.skip..take.skip + take.take);
                    state.queued += taken;
                    state.queue.push_back(chunk);
                }
                if take.short {
                    InputResult::Short {
                        accepted: take.accepted,
                    }
                } else {
                    InputResult::Taken {
                        accepted: take.accepted,
                    }
                }
            }
        };
        drop(state);
        self.bump();
        result
    }

    fn next_feed(&self) -> Feed {
        let mut state = self.state.lock();
        if state.finished.is_some() || state.input_closed {
            return Feed::Done;
        }
        if let Some(chunk) = state.queue.pop_front() {
            return Feed::Chunk(chunk);
        }
        if state.input.ended() {
            state.input_closed = true;
            return Feed::End;
        }
        Feed::Wait
    }

    fn fed(&self, bytes: u64, budgets: &Budgets) {
        let mut state = self.state.lock();
        state.queued = state.queued.saturating_sub(bytes);
        budgets.input.give(bytes);
    }

    fn input_broken(&self, budgets: &Budgets) {
        let mut state = self.state.lock();
        state.input_closed = true;
        budgets.input.give(state.queued);
        state.queued = 0;
        state.queue.clear();
    }

    /// Signals the group: SIGKILL at once, or SIGTERM and SIGKILL once the leader ends or the
    /// grace (at most 60 s) passes. Of a process that ended, it ends what that left running.
    pub(crate) fn kill(self: &Arc<Self>, grace: Option<Duration>) {
        let finished = {
            let mut state = self.state.lock();
            if state.finished.is_none() {
                state.killed = true;
                state.kill_due = grace.is_some();
            }
            state.finished.is_some()
        };
        if finished {
            self.end_left();
            return;
        }
        // A leader that ended already waits for its streams: they have their time from now.
        self.bump();
        match grace {
            None => {
                let _ = self.control.signal(Signal::Kill);
            }
            Some(grace) => {
                let _ = self.control.signal(Signal::Terminate);
                let process = Arc::clone(self);
                let deadline = Instant::now() + grace.min(KILL_GRACE_MAX);
                tokio::spawn(async move {
                    let mut changes = process.subscribe();
                    let waits = || {
                        let state = process.state.lock();
                        state.kill_due && state.leader.is_none()
                    };
                    while waits() {
                        tokio::select! {
                            changed = changes.changed() => if changed.is_err() { break },
                            () = sleep_until(deadline) => break,
                        }
                    }
                    process.kill_what_is_left();
                });
            }
        }
    }

    /// Ends what this process left running after its end. Answers whether there was anything.
    pub(crate) fn end_left(&self) -> bool {
        self.control.end_left()
    }

    /// Ends what a kill with a grace left of the group, once.
    fn kill_what_is_left(&self) {
        let due = std::mem::take(&mut self.state.lock().kill_due);
        if due {
            let _ = self.control.signal(Signal::Kill);
        }
    }

    /// Sets a PTY's size.
    pub(crate) fn resize(&self, rows: u16, columns: u16) -> std::io::Result<()> {
        self.control.resize(rows, columns)
    }

    /// Whether this process has a PTY.
    pub(crate) fn has_pty(&self) -> bool {
        self.state
            .lock()
            .streams
            .iter()
            .any(|stream| stream.kind == OutputStream::Pty)
    }

    /// Attaches a connection: each stream from the offset it names (or its first retained
    /// byte). Answers the replays, the input offset, the exit code if it exited, and the
    /// attachment's generation.
    pub(crate) fn attach(
        &self,
        held: &[StreamOffset],
    ) -> (Vec<StreamReplay>, u64, Option<i64>, u64) {
        let mut state = self.state.lock();
        state.generations += 1;
        let generation = state.generations;
        let mut offsets = Vec::with_capacity(state.streams.len());
        let mut replays = Vec::with_capacity(state.streams.len());
        for stream in &state.streams {
            let name = stream_name(stream.kind);
            let asked = held
                .iter()
                .find(|offset| offset.stream == name)
                .map_or(0, |offset| offset.offset);
            let from = asked.max(stream.ring.start()).min(stream.ring.end());
            offsets.push(from);
            replays.push(StreamReplay {
                stream: name,
                from,
                to: stream.ring.end(),
            });
        }
        state.attachment = Some(Attachment {
            generation,
            offsets,
        });
        let input = state.input.accepted();
        let exit = state.finished.as_ref().map(|finished| finished.code);
        drop(state);
        self.bump();
        (replays, input, exit, generation)
    }

    fn detach(&self, generation: u64) {
        let mut state = self.state.lock();
        if state
            .attachment
            .as_ref()
            .is_some_and(|attachment| attachment.generation == generation)
        {
            state.attachment = None;
            drop(state);
            self.bump();
        }
    }

    /// The bytes stream `index` may read now: unbounded with no client attached, else what the
    /// client's ring window leaves.
    fn room(&self, index: usize, budgets: &Budgets) -> u64 {
        let state = self.state.lock();
        let Some(stream) = state.streams.get(index) else {
            return 0;
        };
        match &state.attachment {
            Some(attachment) => {
                let client = attachment.offsets.get(index).copied().unwrap_or(0);
                (stream.ring).room_for(client, budgets.rings, &budgets.output)
            }
            None => READ_CHUNK,
        }
    }

    fn held_back(&self, budgets: &Budgets) -> bool {
        let state = self.state.lock();
        let Some(attachment) = &state.attachment else {
            return false;
        };
        state.streams.iter().enumerate().any(|(index, stream)| {
            let client = attachment.offsets.get(index).copied().unwrap_or(0);
            !stream.ring.is_closed()
                && (stream.ring).room_for(client, budgets.rings, &budgets.output) == 0
        })
    }

    fn budget_need(&self, index: usize, bytes: u64, limits: RingLimits) -> u64 {
        let state = self.state.lock();
        state
            .streams
            .get(index)
            .map_or(0, |stream| stream.ring.budget_need(bytes, limits))
    }

    fn push(&self, index: usize, data: Bytes, budgets: &Budgets) {
        let mut state = self.state.lock();
        let client = (state.attachment.as_ref())
            .map(|attachment| attachment.offsets.get(index).copied().unwrap_or(0));
        if let Some(stream) = state.streams.get_mut(index) {
            (stream.ring).push(data, client, budgets.rings, &budgets.output);
        }
        drop(state);
        self.bump();
    }

    fn close_stream(&self, index: usize) {
        let mut state = self.state.lock();
        if let Some(stream) = state.streams.get_mut(index) {
            stream.ring.close();
        }
        drop(state);
        self.bump();
    }

    fn all_closed(&self) -> bool {
        self.state
            .lock()
            .streams
            .iter()
            .all(|stream| stream.ring.is_closed())
    }

    /// Drops every byte of an exited process's output past its floor; answers the budget given
    /// back.
    pub(crate) fn shrink_output(&self, budgets: &Budgets) -> u64 {
        let mut state = self.state.lock();
        state
            .streams
            .iter_mut()
            .map(|stream| stream.ring.shrink_to_floor(budgets.rings, &budgets.output))
            .sum()
    }

    /// Drops the output of a record the table pushed out.
    pub(crate) fn release_output(&self, budgets: &Budgets) {
        let mut state = self.state.lock();
        for stream in &mut state.streams {
            stream.ring.release(&budgets.output);
        }
        budgets.input.give(state.queued);
        state.queued = 0;
        state.queue.clear();
    }

    fn next_for(&self, generation: u64) -> Next {
        let state = self.state.lock();
        let Some(attachment) = &state.attachment else {
            return Next::Detached;
        };
        if attachment.generation != generation {
            return Next::Detached;
        }
        for (index, stream) in state.streams.iter().enumerate() {
            let client = attachment.offsets.get(index).copied().unwrap_or(0);
            if let Some((offset, data)) = stream.ring.read(client, FRAME_DATA) {
                return Next::Output {
                    index,
                    offset,
                    data,
                };
            }
        }
        match &state.finished {
            Some(finished) => Next::Exit(finished.clone()),
            None => Next::Wait,
        }
    }

    fn advance(&self, generation: u64, index: usize, to: u64) {
        let mut state = self.state.lock();
        if let Some(attachment) = &mut state.attachment
            && attachment.generation == generation
            && let Some(offset) = attachment.offsets.get_mut(index)
        {
            *offset = (*offset).max(to);
        }
        drop(state);
        self.bump();
    }

    fn exit_frame(&self, info: &ExitInfo) -> GuestFrame {
        let oom = self.oom_killed.load(Ordering::Acquire).then_some(true);
        match self.reference.kind {
            ProcessKind::Execution => GuestFrame::Exit(ExitFrame {
                result: ExecResult {
                    execution_id: self.reference.id,
                    exit_code: info.code,
                    setup_error: info.setup_error.clone(),
                    oom_killed: oom,
                },
            }),
            ProcessKind::Session => GuestFrame::SessionExit(SessionExitFrame {
                session_id: self.reference.id,
                exit_code: info.code,
                setup_error: info.setup_error.clone(),
                oom_killed: oom,
            }),
        }
    }

    fn output_frame(&self, index: usize, offset: u64, data: Bytes) -> Option<Frame> {
        let kind = self.state.lock().streams.get(index)?.kind;
        let frame = match self.reference.kind {
            ProcessKind::Execution => execution_output(self.reference.id, kind, offset, data),
            ProcessKind::Session => session_output(self.reference.id, kind, offset, data),
        };
        frame.ok().map(Frame::Split)
    }
}

/// Reads stream `index` into its ring until it ends.
pub(crate) async fn pump(
    process: Arc<Process>,
    index: usize,
    mut output: ProcessOutput,
    budgets: Arc<Budgets>,
    reclaim: impl Fn(u64) + Send + 'static,
) {
    let mut changes = process.subscribe();
    let mut buffer = BytesMut::new();
    loop {
        let room = loop {
            let mut room = process.room(index, &budgets);
            if room < READ_CHUNK {
                // What exited processes keep goes before a running one waits for its client.
                let need = process.budget_need(index, READ_CHUNK, budgets.rings);
                if need > budgets.output.available() {
                    reclaim(need);
                    room = process.room(index, &budgets);
                }
            }
            if room > 0 {
                break room;
            }
            if changes.changed().await.is_err() {
                return;
            }
        };
        let want = room.min(READ_CHUNK);
        if (buffer.capacity() as u64) < want.min(BLOCK_REST) {
            buffer.reserve(READ_CHUNK as usize);
        }
        let read = (&mut output).take(want).read_buf(&mut buffer).await;
        match read {
            Ok(0) | Err(_) => {
                process.close_stream(index);
                return;
            }
            Ok(_) => {}
        }
        let data = buffer.split().freeze();
        let need = process.budget_need(index, data.len() as u64, budgets.rings);
        if need > budgets.output.available() {
            reclaim(need);
        }
        process.push(index, data, &budgets);
    }
}

/// Writes queued input to the process until the input ends or the process does.
pub(crate) async fn feed(process: Arc<Process>, mut input: ProcessInput, budgets: Arc<Budgets>) {
    let mut changes = process.subscribe();
    loop {
        match process.next_feed() {
            Feed::Chunk(chunk) => {
                let len = chunk.len() as u64;
                let written = input.write_all(&chunk).await;
                process.fed(len, &budgets);
                if written.is_err() {
                    process.input_broken(&budgets);
                    return;
                }
            }
            Feed::End => {
                let _ = input.shutdown().await;
                return;
            }
            Feed::Done => return,
            Feed::Wait => {
                if changes.changed().await.is_err() {
                    return;
                }
            }
        }
    }
}

/// What a process's exit waits for beyond the end of its leader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Drain {
    /// The end of every stream, however long what the leader left running holds it; once the
    /// process is killed, no longer than [`STREAM_GRACE`].
    Whole,
    /// The streams' end within [`STREAM_GRACE`].
    Bounded,
}

/// Waits for the leader's end and its streams' as `drain` says, then publishes the end and
/// releases the leader. Answers the end.
pub(crate) async fn wait_exit(
    process: Arc<Process>,
    budgets: Arc<Budgets>,
    drain: Drain,
) -> ExitInfo {
    let info = process.control.exited().await;
    process.look_for_memory_end(&info);
    {
        let mut state = process.state.lock();
        state.leader = Some(info.clone());
    }
    process.kill_what_is_left();
    process.bump();
    let mut changes = process.subscribe();
    let mut deadline = None;
    loop {
        if process.all_closed() {
            break;
        }
        if process.held_back(&budgets) {
            deadline = None;
        }
        if deadline.is_none() && (drain == Drain::Bounded || process.killed()) {
            deadline = Some(Instant::now() + STREAM_GRACE);
        }
        tokio::select! {
            changed = changes.changed() => if changed.is_err() { break },
            () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => break,
        }
    }
    // Streams that did not end are cut: their readers stop and their rings close.
    let index_count = process.state.lock().streams.len();
    for task in process.tasks.lock().drain(..) {
        task.abort();
    }
    for index in 0..index_count {
        process.close_stream(index);
    }
    // Asked again: what tells of the kill may have come after the first look.
    process.look_for_memory_end(&info);
    {
        let mut state = process.state.lock();
        state.finished = Some(info.clone());
        state.input_closed = true;
        budgets.input.give(state.queued);
        state.queued = 0;
        state.queue.clear();
    }
    process.bump();
    process.control.reap();
    info
}

/// Sends an attached connection each stream's bytes from its offset, then the exit frame, until
/// another connection attaches or this one ends.
pub(crate) async fn forward(process: Arc<Process>, generation: u64, outbox: Outbox) {
    let mut changes = process.subscribe();
    loop {
        match process.next_for(generation) {
            Next::Detached => return,
            Next::Wait => {
                let changed = tokio::select! {
                    changed = changes.changed() => changed.is_ok(),
                    () = outbox.closed() => false,
                };
                if !changed {
                    process.detach(generation);
                    return;
                }
            }
            Next::Output {
                index,
                offset,
                data,
            } => {
                let end = offset + data.len() as u64;
                let Some(frame) = process.output_frame(index, offset, data) else {
                    process.detach(generation);
                    return;
                };
                if outbox.send_data(frame).await.is_err() {
                    process.detach(generation);
                    return;
                }
                process.advance(generation, index, end);
            }
            Next::Exit(info) => {
                let frame = process.exit_frame(&info);
                let _ = outbox.send_control(&frame).await;
                process.detach(generation);
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "process.test.rs"]
mod tests;
