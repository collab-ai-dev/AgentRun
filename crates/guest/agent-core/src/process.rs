//! Processes: executions and sessions belong to the sandbox, not to a connection.
//!
//! - Each output stream is read whether or not a client is attached, into a ring addressed by
//!   offset, so a detached process never blocks; an attached client more than its ring's window
//!   behind stops the stream's reader, so a slow client slows its process as a pipe would.
//! - Input carries its offset: bytes already accepted are skipped and a gap is refused. A client may
//!   send as far as its credit, which rises as the process reads.
//! - A leader stays unreaped until its output drains. What an execution leaves running may write on
//!   through the streams it inherited, so its exit waits until each has ended, as a shell's pipe
//!   does. Streams get 2 s to end once the process is killed, and after the leader of a session or
//!   of a supervised execution, whose end is what others wait for; the time counts only while no
//!   attached client holds them back.
//! - One connection is attached at a time; it receives each stream from the offset it named, then
//!   live output, the streams in turn and each as far as the connection granted, then the exit frame
//!   after every byte. A connection that another one takes the process from is told. One that asked
//!   for the exit alone takes nobody's place.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agentrun_agent_state::{
    ByteBudget, InputCredit, InputLedger, InputLimits, InputOffer, OutputRing, ProcessKind,
    ProcessRef, RingLimits,
};
use agentrun_guest_wire::operations::{
    DetachedFrame, ExecResult, ExitFrame, GuestFrame, OutputStream, ProcessKind as WireProcessKind,
    SessionExitFrame, StreamOffset, StreamReplay,
};
use bytes::{Bytes, BytesMut};
use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until};

use crate::frames::{encode_guest, execution_output, session_output, stream_name};
use crate::platform::{ExitInfo, ProcessControl, ProcessInput, ProcessOutput, Signal};
use crate::writer::{Credit, CreditOf, Frame, Outbox, Place};

/// Bytes read from a stream at once.
const READ_CHUNK: u64 = 32 * 1024;
/// The least room of a block that another read goes into. A ring keeps slices of the blocks it was
/// read into, so a block holds the reads that fit it: one block for each short read would hold
/// many times what the ring counts. With this rest a block is used for three quarters at least.
const BLOCK_REST: u64 = READ_CHUNK / 4;
/// The most bytes of one output frame: what one read of the stream brings.
const FRAME_DATA: usize = READ_CHUNK as usize;
/// The most bytes written to a process before its client hears that they were.
const FEED_CHUNK: usize = 64 * 1024;
/// The records of exited processes, past those the agent keeps, whose client still reads them.
const LINGERING_MOST: usize = 64;
/// The time a stream gets to end after its leader, where it is given one.
const STREAM_GRACE: Duration = Duration::from_secs(2);
/// The longest grace of a kill.
const KILL_GRACE_MAX: Duration = Duration::from_secs(60);

/// Wakes what waits for one kind of change of a process.
struct Bell(watch::Sender<()>);

impl Bell {
    fn new() -> Bell {
        Bell(watch::Sender::new(()))
    }

    fn ring(&self) {
        self.0.send_replace(());
    }

    fn listen(&self) -> watch::Receiver<()> {
        self.0.subscribe()
    }
}

/// One process: its streams, its input, its end and the connection attached to it.
pub(crate) struct Process {
    pub(crate) reference: ProcessRef,
    pub(crate) name: Option<String>,
    pub(crate) pid: u32,
    control: Box<dyn ProcessControl>,
    budgets: Arc<Budgets>,
    state: Mutex<State>,
    /// Something may go to the attached connection.
    output: Bell,
    /// A stream may be read on.
    room: Bell,
    /// Input came, or no more will.
    input: Bell,
    /// The leader or a stream ended, or a kill came.
    life: Bell,
    oom_killed: AtomicBool,
    /// What a whole tree used until its leader was reaped.
    cpu_time: OnceLock<Duration>,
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
    connection: u64,
    outbox: Outbox,
    input: Arc<Credit>,
    /// For each stream, the offset of the next byte the connection gets, and the one it granted.
    streams: Vec<(u64, u64)>,
    /// The stream that comes first for the next frame.
    turn: usize,
}

impl Attachment {
    /// The offset of the next byte of stream `index` that the connection gets.
    fn at(&self, index: usize) -> u64 {
        self.streams.get(index).map_or(0, |(at, _)| *at)
    }
}

struct State {
    streams: Vec<Stream>,
    input: InputLedger,
    credit: InputCredit,
    queue: VecDeque<Bytes>,
    input_closed: bool,
    leader: Option<ExitInfo>,
    finished: Option<ExitInfo>,
    attachment: Option<Attachment>,
    generations: u64,
    killed: bool,
    /// A kill gave the leader time: its group gets SIGKILL when that is over, or once the leader
    /// ended, before it is reaped.
    kill_due: bool,
    /// The agent keeps this record no longer than its client reads it.
    lingers: bool,
}

impl State {
    /// The bytes of stream `index` that go to its client now: the offset they start at, and how
    /// many it granted. None where there are none.
    fn due(&self, attachment: &Attachment, index: usize) -> Option<(u64, u64)> {
        let ring = &self.streams.get(index)?.ring;
        let (at, granted) = attachment.streams.get(index)?;
        let from = (*at).max(ring.start());
        let may = (*granted).min(ring.end()).saturating_sub(from);
        (may > 0).then_some((from, may))
    }

    /// The process's end, once its client has every byte.
    fn exit_due(&self, attachment: &Attachment) -> Option<&ExitInfo> {
        let info = self.finished.as_ref()?;
        self.has_all(attachment).then_some(info)
    }

    fn has_all(&self, attachment: &Attachment) -> bool {
        let mut streams = self.streams.iter().enumerate();
        streams.all(|(index, stream)| attachment.at(index) >= stream.ring.end())
    }

    /// Nobody reads the input any more: what is queued is dropped.
    fn close_input(&mut self, pool: &ByteBudget) {
        self.input_closed = true;
        self.queue.clear();
        self.credit.release(pool);
    }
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

/// What an attached connection's task does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// Something goes to the connection.
    Send,
    Wait,
    /// The process has another client, or none; `told` where the connection does not know it.
    Detached {
        told: bool,
    },
}

/// What went to an attached connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sent {
    Output,
    /// The exit frame: nothing follows it.
    Last,
    /// Another client took the process meanwhile.
    Nothing,
}

/// An attach of `connection`: where its copy of each stream ends, and how far past what it granted
/// each stream may go to it (as far as there is, where it does not say).
pub(crate) struct Attach<'a> {
    pub(crate) connection: u64,
    pub(crate) outbox: &'a Outbox,
    pub(crate) held: &'a [StreamOffset],
    pub(crate) window: Option<u64>,
}

/// What an attach found.
pub(crate) struct Found {
    pub(crate) attached: Attached,
    pub(crate) output: Vec<StreamReplay>,
    pub(crate) input_offset: u64,
    pub(crate) input_credit: u64,
    pub(crate) exit_code: Option<i64>,
}

/// A process's attachment to a connection, which ends with this.
pub(crate) struct Attached {
    process: Arc<Process>,
    generation: u64,
    pub(crate) input: Arc<Credit>,
}

impl Drop for Attached {
    fn drop(&mut self) {
        self.process.detach(self.generation);
    }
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
    pub(crate) inputs: InputLimits,
    pub(crate) input: ByteBudget,
    /// Records past those the agent keeps, whose clients still read them.
    pub(crate) lingering: AtomicUsize,
}

impl Process {
    pub(crate) fn new(
        reference: ProcessRef,
        name: Option<String>,
        pid: u32,
        streams: &[OutputStream],
        control: Box<dyn ProcessControl>,
        budgets: Arc<Budgets>,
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
                credit: InputCredit::new(budgets.inputs),
                queue: VecDeque::new(),
                input_closed: false,
                leader: None,
                finished: None,
                attachment: None,
                generations: 0,
                killed: false,
                kill_due: false,
                lingers: false,
            }),
            budgets,
            output: Bell::new(),
            room: Bell::new(),
            input: Bell::new(),
            life: Bell::new(),
            oom_killed: AtomicBool::new(false),
            cpu_time: OnceLock::new(),
            tasks: Mutex::new(Vec::new()),
        }
    }

    /// Hears of the leader's end, of each stream's and of a kill.
    pub(crate) fn subscribe(&self) -> watch::Receiver<()> {
        self.life.listen()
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

    /// Offers input at `offset`; bytes taken are queued for the feeder. A client that knows of no
    /// credit sends past it, and gets what the agent has room for.
    pub(crate) fn offer_input(&self, offset: u64, data: Bytes, eof: bool) -> InputResult {
        let pool = &self.budgets.input;
        let mut state = self.state.lock();
        if state.input_closed && !state.input.ended() {
            return InputResult::Closed {
                accepted: state.input.accepted(),
            };
        }
        if !state.input.ended() && offset <= state.input.accepted() {
            let end = offset.saturating_add(data.len() as u64);
            state.credit.sent_past(end, pool);
        }
        let room = (state.credit.granted()).saturating_sub(state.input.accepted());
        let take = match state.input.offer(offset, data.len(), eof, room) {
            InputOffer::Gap { accepted } => return InputResult::Gap { accepted },
            InputOffer::Closed { accepted } => return InputResult::Closed { accepted },
            InputOffer::Take(take) => take,
        };
        if take.take > 0 {
            let chunk = data.slice(take.skip..take.skip + take.take);
            state.queue.push_back(chunk);
        }
        if take.eof {
            state.credit.ended(take.accepted, pool);
        }
        drop(state);
        self.input.ring();
        let accepted = take.accepted;
        match take.short {
            true => InputResult::Short { accepted },
            false => InputResult::Taken { accepted },
        }
    }

    fn next_feed(&self) -> Feed {
        let mut state = self.state.lock();
        if state.input_closed {
            return Feed::Done;
        }
        if let Some(mut chunk) = state.queue.pop_front() {
            if chunk.len() > FEED_CHUNK {
                let rest = chunk.split_off(FEED_CHUNK);
                state.queue.push_front(rest);
            }
            return Feed::Chunk(chunk);
        }
        if state.input.ended() {
            state.input_closed = true;
            return Feed::End;
        }
        Feed::Wait
    }

    /// The process took `bytes` of its input: its client may send more.
    fn fed(&self, bytes: u64) {
        let mut state = self.state.lock();
        let accepted = state.input.accepted();
        if (state.credit).wrote(bytes, accepted, &self.budgets.input)
            && let Some(client) = &state.attachment
        {
            client.outbox.raise(&client.input, state.credit.granted());
        }
    }

    /// The process closed its input. A client that waits for credit gets all there is: what it
    /// sends is refused then, as a write to a broken pipe is.
    fn input_broken(&self) {
        let mut state = self.state.lock();
        state.close_input(&self.budgets.input);
        if let Some(client) = &state.attachment {
            client.outbox.raise(&client.input, u64::MAX);
        }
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
        self.life.ring();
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

    /// Attaches a connection: each stream from the offset it names (or its first retained byte).
    pub(crate) fn attach(self: &Arc<Self>, client: Attach<'_>) -> Found {
        let mut state = self.state.lock();
        state.generations += 1;
        let generation = state.generations;
        let input_credit = match state.input_closed {
            true => u64::MAX,
            false => state.credit.granted(),
        };
        let of = match self.reference.kind {
            ProcessKind::Execution => CreditOf::Execution(self.reference.id),
            ProcessKind::Session => CreditOf::Session(self.reference.id),
        };
        let input = Credit::new(of, input_credit);
        let mut streams = Vec::with_capacity(state.streams.len());
        let mut output = Vec::with_capacity(state.streams.len());
        for stream in &state.streams {
            let name = stream_name(stream.kind);
            let asked = (client.held.iter())
                .find(|offset| offset.stream == name)
                .map_or(0, |offset| offset.offset);
            let from = asked.max(stream.ring.start()).min(stream.ring.end());
            let granted = (client.window).map_or(u64::MAX, |window| from.saturating_add(window));
            streams.push((from, granted));
            output.push(StreamReplay {
                stream: name,
                from,
                to: stream.ring.end(),
            });
        }
        state.attachment = Some(Attachment {
            generation,
            connection: client.connection,
            outbox: client.outbox.clone(),
            input: Arc::clone(&input),
            streams,
            turn: 0,
        });
        let input_offset = state.input.accepted();
        let exit_code = state.finished.as_ref().map(|finished| finished.code);
        drop(state);
        // The task of the client before hears that it is detached; the streams have a new reader.
        self.output.ring();
        self.room.ring();
        Found {
            attached: Attached {
                process: Arc::clone(self),
                generation,
                input,
            },
            output,
            input_offset,
            input_credit,
            exit_code,
        }
    }

    fn detach(&self, generation: u64) {
        let mut state = self.state.lock();
        if (state.attachment.as_ref()).is_none_or(|client| client.generation != generation) {
            return;
        }
        state.attachment = None;
        if std::mem::take(&mut state.lingers) {
            self.budgets.lingering.fetch_sub(1, Ordering::AcqRel);
            self.release(&mut state);
        }
        drop(state);
        self.room.ring();
    }

    /// The client `connection` takes stream `kind` as far as `up_to`.
    pub(crate) fn grant_output(&self, connection: u64, kind: OutputStream, up_to: u64) {
        self.raise_output(connection, |stream| (stream == kind).then_some(up_to));
    }

    /// The client `connection` ended its side and can grant no more: it gets what there is, as fast
    /// as it reads.
    pub(crate) fn grant_all(&self, connection: u64) {
        self.raise_output(connection, |_| Some(u64::MAX));
    }

    fn raise_output(&self, connection: u64, to: impl Fn(OutputStream) -> Option<u64>) {
        let mut state = self.state.lock();
        let State {
            streams,
            attachment,
            ..
        } = &mut *state;
        let Some(client) = attachment.as_mut().filter(|at| at.connection == connection) else {
            return;
        };
        for (stream, (_, granted)) in streams.iter().zip(&mut client.streams) {
            if let Some(up_to) = to(stream.kind) {
                *granted = (*granted).max(up_to);
            }
        }
        drop(state);
        self.output.ring();
    }

    /// The bytes stream `index` may read now: unbounded with no client attached, else what the
    /// client's ring window leaves.
    fn room_of(&self, index: usize) -> u64 {
        let state = self.state.lock();
        let Some(stream) = state.streams.get(index) else {
            return 0;
        };
        match &state.attachment {
            Some(client) => {
                (stream.ring).room_for(client.at(index), self.budgets.rings, &self.budgets.output)
            }
            None => READ_CHUNK,
        }
    }

    fn held_back(&self) -> bool {
        let state = self.state.lock();
        let Some(client) = &state.attachment else {
            return false;
        };
        state.streams.iter().enumerate().any(|(index, stream)| {
            let room = || {
                let budgets = &self.budgets;
                (stream.ring).room_for(client.at(index), budgets.rings, &budgets.output)
            };
            !stream.ring.is_closed() && room() == 0
        })
    }

    /// Whether `bytes` more of stream `index` want more of the budget than it has: how much.
    fn budget_short(&self, index: usize, bytes: u64) -> Option<u64> {
        let state = self.state.lock();
        let need = (state.streams.get(index)?.ring).budget_need(bytes, self.budgets.rings);
        (need > self.budgets.output.available()).then_some(need)
    }

    fn push(&self, index: usize, data: Bytes) {
        let mut state = self.state.lock();
        let client = (state.attachment.as_ref()).map(|client| client.at(index));
        if let Some(stream) = state.streams.get_mut(index) {
            (stream.ring).push(data, client, self.budgets.rings, &self.budgets.output);
        }
        drop(state);
        self.output.ring();
    }

    fn close_stream(&self, index: usize) {
        let mut state = self.state.lock();
        if let Some(stream) = state.streams.get_mut(index) {
            stream.ring.close();
        }
        drop(state);
        self.life.ring();
    }

    fn all_closed(&self) -> bool {
        self.state
            .lock()
            .streams
            .iter()
            .all(|stream| stream.ring.is_closed())
    }

    /// Drops every byte of an exited process's output past its floor, but none that a client has
    /// not read; answers the budget given back.
    pub(crate) fn shrink_output(&self) -> u64 {
        let mut state = self.state.lock();
        let State {
            streams,
            attachment,
            ..
        } = &mut *state;
        let budgets = &self.budgets;
        (streams.iter_mut().enumerate())
            .map(|(index, stream)| {
                let client = attachment.as_ref().map(|client| client.at(index));
                (stream.ring).shrink_to_floor(client, budgets.rings, &budgets.output)
            })
            .sum()
    }

    /// The agent keeps the record of this exited process no longer. A client that did not read all
    /// of its output reads it first.
    pub(crate) fn forgotten(&self) {
        let mut state = self.state.lock();
        let unread = (state.attachment.as_ref()).is_some_and(|client| !state.has_all(client));
        if unread {
            let lingering = &self.budgets.lingering;
            if lingering.fetch_add(1, Ordering::AcqRel) < LINGERING_MOST {
                state.lingers = true;
                return;
            }
            lingering.fetch_sub(1, Ordering::AcqRel);
        }
        self.release(&mut state);
    }

    /// Drops the output and the input that are held.
    fn release(&self, state: &mut State) {
        for stream in &mut state.streams {
            stream.ring.release(&self.budgets.output);
        }
        state.close_input(&self.budgets.input);
    }

    /// The input's offset, and the exit code of a process that ended.
    pub(crate) fn standing(&self) -> (u64, Option<i64>) {
        let state = self.state.lock();
        let exit_code = state.finished.as_ref().map(|finished| finished.code);
        (state.input.accepted(), exit_code)
    }

    /// What the task of the attachment `generation` of `connection` does next.
    fn next_for(&self, generation: u64, connection: u64) -> Next {
        let state = self.state.lock();
        let client = match &state.attachment {
            Some(client) if client.generation == generation => client,
            // A connection that attached again has the process still.
            other => {
                return Next::Detached {
                    told: (other.as_ref()).is_none_or(|now| now.connection != connection),
                };
            }
        };
        let output = (0..state.streams.len()).any(|index| state.due(client, index).is_some());
        match output || state.exit_due(client).is_some() {
            true => Next::Send,
            false => Next::Wait,
        }
    }

    /// Queues the next frame of the attachment `generation` in its `place`. It does so under the
    /// process's lock: once another attach is made, nothing of this one follows.
    fn send_next(&self, generation: u64, place: Place<'_>) -> Sent {
        let mut state = self.state.lock();
        let Some(client) = (state.attachment.as_ref()).filter(|at| at.generation == generation)
        else {
            return Sent::Nothing;
        };
        let count = state.streams.len();
        let next = (0..count)
            .map(|turn| (client.turn + turn) % count)
            .find_map(|index| Some((index, state.due(client, index)?)));
        let Some((index, (from, may))) = next else {
            let Some(info) = state.exit_due(client) else {
                return Sent::Nothing;
            };
            let Ok(frame) = encode_guest(&self.exit_frame(info)) else {
                return Sent::Last;
            };
            place.send(Frame::Whole(frame));
            return Sent::Last;
        };
        let most = usize::try_from(may).unwrap_or(FRAME_DATA).min(FRAME_DATA);
        let read = (state.streams.get(index))
            .and_then(|stream| Some((stream.kind, stream.ring.read(from, most)?)));
        let Some((kind, (offset, data))) = read else {
            return Sent::Last;
        };
        let end = offset + data.len() as u64;
        let Some(frame) = self.output_frame(kind, offset, data) else {
            return Sent::Last;
        };
        place.send(frame);
        if let Some(client) = &mut state.attachment {
            client.turn = index + 1;
            if let Some((at, _)) = client.streams.get_mut(index) {
                *at = end;
            }
        }
        drop(state);
        self.room.ring();
        Sent::Output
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
                    sentry_end: self.control.sentry_end(),
                    cpu_time_us: (self.cpu_time.get())
                        .map(|used| u64::try_from(used.as_micros()).unwrap_or(u64::MAX)),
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

    fn output_frame(&self, kind: OutputStream, offset: u64, data: Bytes) -> Option<Frame> {
        let frame = match self.reference.kind {
            ProcessKind::Execution => execution_output(self.reference.id, kind, offset, data),
            ProcessKind::Session => session_output(self.reference.id, kind, offset, data),
        };
        frame.ok().map(Frame::Split)
    }

    /// Tells a connection that another one has the process.
    fn detached_frame(&self) -> GuestFrame {
        GuestFrame::Detached(DetachedFrame {
            kind: match self.reference.kind {
                ProcessKind::Execution => WireProcessKind::Execution,
                ProcessKind::Session => WireProcessKind::Session,
            },
            id: self.reference.id,
        })
    }
}

/// Reads stream `index` into its ring until it ends.
pub(crate) async fn pump(
    process: Arc<Process>,
    index: usize,
    mut output: ProcessOutput,
    reclaim: impl Fn(u64) + Send + 'static,
) {
    let mut rooms = process.room.listen();
    let mut buffer = BytesMut::new();
    loop {
        let room = loop {
            let mut room = process.room_of(index);
            // What exited processes keep goes before a running one waits for its client.
            if room < READ_CHUNK
                && let Some(need) = process.budget_short(index, READ_CHUNK)
            {
                reclaim(need);
                room = process.room_of(index);
            }
            if room > 0 {
                break room;
            }
            if rooms.changed().await.is_err() {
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
        if let Some(need) = process.budget_short(index, data.len() as u64) {
            reclaim(need);
        }
        process.push(index, data);
    }
}

/// Writes queued input to the process until the input ends or the process does.
pub(crate) async fn feed(process: Arc<Process>, mut input: ProcessInput) {
    let mut changes = process.input.listen();
    loop {
        match process.next_feed() {
            Feed::Chunk(chunk) => {
                if input.write_all(&chunk).await.is_err() {
                    process.input_broken();
                    return;
                }
                process.fed(chunk.len() as u64);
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
pub(crate) async fn wait_exit(process: Arc<Process>, drain: Drain) -> ExitInfo {
    let info = process.control.exited().await;
    process.look_for_memory_end(&info);
    {
        let mut state = process.state.lock();
        state.leader = Some(info.clone());
    }
    process.kill_what_is_left();
    process.life.ring();
    let mut changes = process.subscribe();
    let mut rooms = process.room.listen();
    let mut deadline = None;
    loop {
        if process.all_closed() {
            break;
        }
        if process.held_back() {
            deadline = None;
        }
        if deadline.is_none() && (drain == Drain::Bounded || process.killed()) {
            deadline = Some(Instant::now() + STREAM_GRACE);
        }
        tokio::select! {
            changed = changes.changed() => if changed.is_err() { break },
            changed = rooms.changed() => if changed.is_err() { break },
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
    if let Some(used) = process.control.cpu_time() {
        let _ = process.cpu_time.set(used);
    }
    {
        let mut state = process.state.lock();
        state.finished = Some(info.clone());
        state.close_input(&process.budgets.input);
    }
    process.life.ring();
    process.output.ring();
    process.control.reap();
    info
}

/// Sends an attached connection each stream's bytes from its offset, then the exit frame, until
/// another connection attaches or this one ends.
pub(crate) async fn forward(attached: Attached, connection: u64, outbox: Outbox) {
    let process = &attached.process;
    let mut changes = process.output.listen();
    loop {
        match process.next_for(attached.generation, connection) {
            Next::Detached { told } => {
                if told {
                    let _ = outbox.send_control(&process.detached_frame()).await;
                }
                return;
            }
            Next::Wait => {
                let changed = tokio::select! {
                    changed = changes.changed() => changed.is_ok(),
                    () = outbox.closed() => false,
                };
                if !changed {
                    return;
                }
            }
            Next::Send => {
                let Ok(place) = outbox.place_for(FRAME_DATA).await else {
                    return;
                };
                if process.send_next(attached.generation, place) == Sent::Last {
                    return;
                }
            }
        }
    }
}

/// Sends a connection the exit frame alone, once the process ends.
pub(crate) async fn tell_exit(process: Arc<Process>, outbox: Outbox) {
    let mut changes = process.subscribe();
    let info = loop {
        if let Some(info) = process.finished() {
            break info;
        }
        tokio::select! {
            changed = changes.changed() => if changed.is_err() { return },
            () = outbox.closed() => return,
        }
    };
    let _ = outbox.send_control(&process.exit_frame(&info)).await;
}

#[cfg(test)]
#[path = "process.test.rs"]
mod tests;
