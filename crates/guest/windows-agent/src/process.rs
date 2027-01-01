//! Executions: what the service keeps of each, by ID, for as long as the table keeps it.
//!
//! An execution belongs to the service, not to the connection that started it. Each output stream
//! keeps its last bytes by offset, so an attach replays them from the offset a client holds;
//! one connection at a time holds the output (a later attach takes it over, and the one before
//! hears of it), and a forwarder sends the replay, then the live output, then the exit frame once
//! the process exited and its pipes closed, each stream within the credit that its client grants.
//! An output worker whose attached connection is a window behind waits, holding no lock, so the
//! process's pipe applies backpressure; a detached stream drops its oldest bytes instead. Input is
//! taken once by offset and fed to the process's pipe by a thread of its own, and the forwarder
//! grants the client more as the process reads it.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_guest_wire::operations::{
    DetachedFrame, ExecResult, ExitFrame, GuestFrame, OutputStream, OutputStreamName, ProcessKind,
    StreamOffset, StreamReplay,
};
use bytes::Bytes;
use parking_lot::{Condvar, Mutex};

use crate::frames;
use crate::outbox::{Frame, Outbox};
use crate::platform::ProcessControl;

/// The output streams of an execution, in their index order.
pub const STREAMS: [OutputStream; 2] = [OutputStream::Stdout, OutputStream::Stderr];

fn stream_name(stream: OutputStream) -> OutputStreamName {
    match stream {
        OutputStream::Stdout => OutputStreamName::Stdout,
        OutputStream::Stderr => OutputStreamName::Stderr,
        OutputStream::Pty => OutputStreamName::Pty,
    }
}

/// A stream's last bytes, by offset.
#[derive(Debug, Default)]
pub struct Ring {
    start: u64,
    len: u64,
    chunks: VecDeque<Bytes>,
    max: u64,
}

impl Ring {
    /// An empty ring that keeps at most `max` bytes.
    pub fn new(max: u64) -> Ring {
        Ring {
            max,
            ..Ring::default()
        }
    }

    /// The offset of the first byte kept.
    pub fn start(&self) -> u64 {
        self.start
    }

    /// The offset past the last byte: every byte the stream produced.
    pub fn end(&self) -> u64 {
        self.start + self.len
    }

    /// Appends `data`, dropping the oldest bytes past what the ring keeps.
    pub fn push(&mut self, data: Bytes) {
        if data.is_empty() {
            return;
        }
        self.len += data.len() as u64;
        self.chunks.push_back(data);
        let mut excess = self.len.saturating_sub(self.max);
        while excess > 0 {
            let Some(front) = self.chunks.front_mut() else {
                break;
            };
            let front_len = front.len() as u64;
            if front_len <= excess {
                self.chunks.pop_front();
                self.start += front_len;
                self.len -= front_len;
                excess -= front_len;
            } else {
                *front = front.slice(excess as usize..);
                self.start += excess;
                self.len -= excess;
                excess = 0;
            }
        }
    }

    /// The kept bytes from `offset`, at most `max`, in one slice of one chunk: the offset of the
    /// first byte (later than `offset` where the bytes between are gone) and the bytes.
    pub fn read(&self, offset: u64, max: usize) -> Option<(u64, Bytes)> {
        let from = offset.max(self.start);
        if from >= self.end() || max == 0 {
            return None;
        }
        let mut chunk_start = self.start;
        for chunk in &self.chunks {
            let chunk_end = chunk_start + chunk.len() as u64;
            if from < chunk_end {
                let skip = (from - chunk_start) as usize;
                let take = (chunk.len() - skip).min(max);
                return Some((from, chunk.slice(skip..skip + take)));
            }
            chunk_start = chunk_end;
        }
        None
    }
}

/// The connection that holds an execution's output, and how far it has been sent each stream.
#[derive(Debug)]
struct Attachment {
    generation: u64,
    connection: u64,
    outbox: Arc<Outbox>,
    cursors: [u64; 2],
    /// How far the client takes each stream.
    credits: [u64; 2],
    /// The credit of the input that the client was told.
    input_told: u64,
}

/// Input taken by offset and queued for the feeder.
#[derive(Debug, Default)]
struct Input {
    accepted: u64,
    /// What went into the process's pipe.
    fed: u64,
    queue: VecDeque<Bytes>,
    eof: bool,
    /// The feeder ended: no more input is taken.
    closed: bool,
}

#[derive(Debug)]
struct State {
    rings: [Ring; 2],
    open_outputs: usize,
    exit_code: Option<i64>,
    finished: bool,
    attachment: Option<Attachment>,
    generations: u64,
    input: Input,
}

/// Why input was not taken: the offset the execution accepted up to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputRefused {
    /// The bytes the execution accepted.
    pub accepted: u64,
    /// The process reads no more.
    pub ended: bool,
}

/// What a connection that attaches asks for.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    /// The offsets it has: a stream not named replays from its first kept byte.
    pub offsets: &'a [StreamOffset],
    /// How far past what it took each stream may go; without one there is no bound.
    pub window: Option<u64>,
}

/// A frame of a forwarder, and what is noted once it is queued.
struct Forward {
    frame: Option<Frame>,
    then: Then,
}

enum Then {
    /// A stream was sent up to an offset.
    Sent { index: usize, end: u64 },
    /// The client was told the credit of its input.
    Credited(u64),
    /// Nothing follows.
    End,
}

/// One execution.
pub struct Process {
    /// Its ID.
    pub id: u64,
    /// Its name, while it runs.
    pub name: Option<String>,
    /// Its process ID.
    pub pid: u32,
    state: Mutex<State>,
    changed: Condvar,
    control: Arc<dyn ProcessControl>,
    max_input: u64,
    /// The connections that wait for its exit alone.
    watches: AtomicUsize,
    runs_desktop_helper: bool,
}

impl std::fmt::Debug for Process {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Process")
            .field("id", &self.id)
            .field("pid", &self.pid)
            .finish()
    }
}

/// What an attach answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attached {
    /// Each stream's replay.
    pub output: Vec<StreamReplay>,
    /// The input the execution accepted.
    pub input_offset: u64,
    /// How far the client may send its input.
    pub input_credit: u64,
    /// Its exit code, once it exited.
    pub exit_code: Option<i64>,
    /// The attachment's generation, which its forwarder holds.
    pub generation: u64,
}

impl Process {
    /// An execution whose streams keep `replay_bytes` each and whose input queue holds
    /// `max_input` bytes. `runs_desktop_helper` says that its program is the desktop's helper.
    pub fn new(
        id: u64,
        name: Option<String>,
        pid: u32,
        control: Arc<dyn ProcessControl>,
        replay_bytes: u64,
        max_input: u64,
        runs_desktop_helper: bool,
    ) -> Process {
        Process {
            id,
            name,
            pid,
            state: Mutex::new(State {
                rings: [Ring::new(replay_bytes), Ring::new(replay_bytes)],
                open_outputs: STREAMS.len(),
                exit_code: None,
                finished: false,
                attachment: None,
                generations: 0,
                input: Input::default(),
            }),
            changed: Condvar::new(),
            control,
            max_input,
            watches: AtomicUsize::new(0),
            runs_desktop_helper,
        }
    }

    /// How far a client may send the input: a window past what the process read. Input that is taken
    /// no more has no bound, so that a client that waits for room sends on and hears of it.
    fn input_credit(&self, input: &Input) -> u64 {
        match input.closed && !input.eof {
            true => u64::MAX,
            false => input.fed + self.max_input,
        }
    }

    /// The exit frame of an execution that finished.
    fn exit_frame(&self, state: &State) -> Option<Frame> {
        frames::control(&GuestFrame::Exit(ExitFrame {
            result: ExecResult {
                execution_id: self.id,
                exit_code: state.exit_code.unwrap_or(-1),
                setup_error: None,
                oom_killed: None,
                sentry_end: None,
                cpu_time_us: None,
            },
        }))
    }

    /// Whether it exited and its pipes closed.
    #[cfg(test)]
    pub fn finished(&self) -> bool {
        self.state.lock().finished
    }

    /// Ends the execution and everything it started.
    pub fn kill(&self) {
        let _ = self.control.kill();
    }

    /// Ends an execution that no thread serves: it is killed and recorded as exited, whatever its
    /// pipes held.
    pub fn abandon(&self) {
        self.kill();
        let mut state = self.state.lock();
        state.exit_code.get_or_insert(-1);
        state.input.closed = true;
        state.finished = true;
        drop(state);
        self.changed.notify_all();
    }

    /// Takes the output over for `connection`, as it `wanted`.
    pub fn attach(&self, connection: u64, outbox: Arc<Outbox>, wanted: Wanted<'_>) -> Attached {
        let Wanted { offsets, window } = wanted;
        let mut state = self.state.lock();
        state.generations += 1;
        let generation = state.generations;
        let mut cursors = [0u64; 2];
        let mut credits = [u64::MAX; 2];
        let mut output = Vec::with_capacity(STREAMS.len());
        for (index, stream) in STREAMS.into_iter().enumerate() {
            let name = stream_name(stream);
            let asked = offsets
                .iter()
                .find(|offset| offset.stream == name)
                .map_or(0, |offset| offset.offset);
            let ring = &state.rings[index];
            let from = asked.max(ring.start()).min(ring.end());
            cursors[index] = from;
            if let Some(window) = window {
                credits[index] = from.saturating_add(window);
            }
            output.push(StreamReplay {
                stream: name,
                from,
                to: ring.end(),
            });
        }
        let input_credit = self.input_credit(&state.input);
        state.attachment = Some(Attachment {
            generation,
            connection,
            outbox,
            cursors,
            credits,
            input_told: input_credit,
        });
        let attached = Attached {
            output,
            input_offset: state.input.accepted,
            input_credit,
            exit_code: state.exit_code,
            generation,
        };
        drop(state);
        self.changed.notify_all();
        attached
    }

    /// Lets go of the output where `connection` holds it.
    pub fn detach(&self, connection: u64) {
        let mut state = self.state.lock();
        if state
            .attachment
            .as_ref()
            .is_some_and(|attachment| attachment.connection == connection)
        {
            state.attachment = None;
        }
        drop(state);
        self.changed.notify_all();
    }

    /// The client of `connection` takes `stream` up to `up_to`.
    pub fn grant_output(&self, connection: u64, stream: OutputStream, up_to: u64) {
        let Some(index) = STREAMS.iter().position(|kept| *kept == stream) else {
            return;
        };
        self.grant(connection, |credits| {
            credits[index] = credits[index].max(up_to);
        });
    }

    /// The client of `connection` ended its side, and can grant no more: it is sent everything.
    pub fn grant_all_output(&self, connection: u64) {
        self.grant(connection, |credits| *credits = [u64::MAX; 2]);
    }

    fn grant(&self, connection: u64, raise: impl FnOnce(&mut [u64; 2])) {
        let mut state = self.state.lock();
        let held = state.attachment.as_mut();
        if let Some(attachment) = held.filter(|held| held.connection == connection) {
            raise(&mut attachment.credits);
        }
        drop(state);
        self.changed.notify_all();
    }

    /// The input accepted and the exit code, for whoever takes nobody's place.
    pub fn standing(&self) -> (u64, Option<i64>) {
        let state = self.state.lock();
        (state.input.accepted, state.exit_code)
    }

    /// A place to wait for the exit alone, of at most `most`.
    pub fn watch(self: &Arc<Self>, most: usize) -> Option<ExitWatch> {
        let took = self
            .watches
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |held| {
                (held < most).then_some(held + 1)
            });
        took.ok().map(|_| ExitWatch(Arc::clone(self)))
    }

    /// Lets go of the output whoever holds it: a restore retires the captured connections.
    pub fn retire_attachment(&self) {
        self.state.lock().attachment = None;
        self.changed.notify_all();
    }

    /// What the attachment of `generation` is sent next, or `None` where its connection is gone.
    fn next_forward(&self, generation: u64, outbox: &Outbox, read_max: usize) -> Option<Forward> {
        let mut state = self.state.lock();
        loop {
            if outbox.is_closed() {
                return None;
            }
            let attachment = state.attachment.as_ref()?;
            if attachment.generation != generation {
                let detached = GuestFrame::Detached(DetachedFrame {
                    kind: ProcessKind::Execution,
                    id: self.id,
                });
                return Some(Forward {
                    frame: frames::control(&detached),
                    then: Then::End,
                });
            }
            let next = (0..STREAMS.len()).find_map(|index| {
                let from = attachment.cursors[index];
                let room = attachment.credits[index].saturating_sub(from);
                let most = usize::try_from(room).map_or(read_max, |room| room.min(read_max));
                let (from, data) = state.rings[index].read(from, most)?;
                Some((index, from, data))
            });
            if let Some((index, from, data)) = next {
                let end = from + data.len() as u64;
                return Some(Forward {
                    frame: frames::execution_output(self.id, STREAMS[index], from, data),
                    then: Then::Sent { index, end },
                });
            }
            let up_to = self.input_credit(&state.input);
            // A client hears of it seldom: after half of what it may send. Input that ended needs no
            // more.
            let rose = !state.input.eof
                && up_to.saturating_sub(attachment.input_told) >= self.max_input.div_ceil(2);
            if rose && !state.finished {
                return Some(Forward {
                    frame: frames::execution_credit(self.id, up_to),
                    then: Then::Credited(up_to),
                });
            }
            let mut streams = attachment.cursors.iter().zip(&state.rings);
            if state.finished && streams.all(|(cursor, ring)| *cursor >= ring.end()) {
                return Some(Forward {
                    frame: self.exit_frame(&state),
                    then: Then::End,
                });
            }
            self.changed.wait(&mut state);
        }
    }

    /// Sends the attachment of `generation` its output, then the exit frame, to the `outbox` it
    /// came with; returns when the execution ended, another attach took the output over, or the
    /// connection closed.
    pub fn forward(&self, generation: u64, outbox: &Outbox, read_max: usize) {
        while let Some(Forward { frame, then }) = self.next_forward(generation, outbox, read_max) {
            if !frame.is_some_and(|frame| outbox.data(frame).is_ok()) {
                break;
            }
            let mut state = self.state.lock();
            let held = state.attachment.as_mut();
            let held = held.filter(|held| held.generation == generation);
            match (then, held) {
                (Then::End, _) => break,
                (Then::Sent { index, end }, Some(held)) => held.cursors[index] = end,
                (Then::Credited(up_to), Some(held)) => held.input_told = up_to,
                (_, None) => {}
            }
            drop(state);
            self.changed.notify_all();
        }
        self.detach_generation(generation);
    }

    fn detach_generation(&self, generation: u64) {
        let mut state = self.state.lock();
        if state
            .attachment
            .as_ref()
            .is_some_and(|attachment| attachment.generation == generation)
        {
            state.attachment = None;
        }
        drop(state);
        self.changed.notify_all();
    }

    /// Reads stream `index` from `pipe` until it closes. Answers whether the execution finished
    /// with this close.
    pub fn pump(&self, index: usize, mut pipe: Box<dyn Read + Send>, read_max: usize) -> bool {
        let read_max = read_max.max(1);
        let mut buffer = vec![0u8; read_max];
        loop {
            let read = match pipe.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            // A large read keeps its buffer; a small one is copied, so that a kept chunk never
            // holds a buffer much larger than its bytes.
            let chunk = if read >= read_max / 2 {
                buffer.truncate(read);
                Bytes::from(std::mem::replace(&mut buffer, vec![0u8; read_max]))
            } else {
                Bytes::copy_from_slice(&buffer[..read])
            };
            let mut state = self.state.lock();
            // An attached connection that would fall a window behind holds the pipe back.
            loop {
                let behind = match &state.attachment {
                    Some(attachment) if !attachment.outbox.is_closed() => {
                        let ring = &state.rings[index];
                        let unsent = ring.end().saturating_sub(attachment.cursors[index]);
                        unsent > 0 && unsent + chunk.len() as u64 > ring.max
                    }
                    _ => false,
                };
                if !behind {
                    break;
                }
                self.changed.wait(&mut state);
            }
            state.rings[index].push(chunk);
            drop(state);
            self.changed.notify_all();
        }
        let mut state = self.state.lock();
        state.open_outputs = state.open_outputs.saturating_sub(1);
        let finished = Self::settle(&mut state);
        drop(state);
        self.changed.notify_all();
        finished
    }

    /// Waits for the execution's own process, then ends what it left. Answers whether the
    /// execution finished with this exit.
    pub fn wait(&self) -> bool {
        let code = self.control.wait().map_or(-1, i64::from);
        self.control.end_descendants();
        let mut state = self.state.lock();
        state.exit_code = Some(code);
        state.input.closed = true;
        state.input.queue.clear();
        let finished = Self::settle(&mut state);
        drop(state);
        self.changed.notify_all();
        finished
    }

    fn settle(state: &mut State) -> bool {
        if !state.finished && state.exit_code.is_some() && state.open_outputs == 0 {
            state.finished = true;
            return true;
        }
        false
    }

    /// Takes input at `offset`: bytes already taken are skipped; a gap, a closed input or a full
    /// queue is refused with the offset accepted.
    pub fn offer_input(&self, offset: u64, data: Bytes, eof: bool) -> Result<(), InputRefused> {
        let mut state = self.state.lock();
        let input = &mut state.input;
        let refused = |ended| InputRefused {
            accepted: input.accepted,
            ended,
        };
        let end = offset.saturating_add(data.len() as u64);
        if input.closed || (input.eof && end > input.accepted) {
            return Err(refused(true));
        }
        if offset > input.accepted || end > input.fed + self.max_input {
            return Err(refused(false));
        }
        let skip = (input.accepted - offset).min(data.len() as u64) as usize;
        let fresh = data.slice(skip..);
        if !fresh.is_empty() {
            input.accepted += fresh.len() as u64;
            input.queue.push_back(fresh);
        }
        if eof {
            input.eof = true;
        }
        drop(state);
        self.changed.notify_all();
        Ok(())
    }

    /// Feeds queued input to the process's pipe until the input ends or the process exits.
    pub fn feed(&self, mut pipe: Box<dyn Write + Send>) {
        loop {
            let next = {
                let mut state = self.state.lock();
                loop {
                    if state.input.closed {
                        return;
                    }
                    if let Some(chunk) = state.input.queue.pop_front() {
                        break Some(chunk);
                    }
                    if state.input.eof {
                        break None;
                    }
                    self.changed.wait(&mut state);
                }
            };
            let Some(chunk) = next else {
                // The input ended: closing the pipe tells the process.
                self.state.lock().input.closed = true;
                return;
            };
            let written = pipe.write_all(&chunk).and_then(|()| pipe.flush());
            let mut state = self.state.lock();
            if written.is_err() {
                state.input.closed = true;
                state.input.queue.clear();
                drop(state);
                self.changed.notify_all();
                return;
            }
            state.input.fed += chunk.len() as u64;
            drop(state);
            self.changed.notify_all();
        }
    }
}

/// A place among those that wait for an execution's exit.
#[derive(Debug)]
pub struct ExitWatch(Arc<Process>);

impl ExitWatch {
    /// Sends the exit frame once the execution finished, or nothing where the connection closes
    /// before.
    pub fn follow(self, outbox: &Outbox) {
        let process = &self.0;
        let frame = {
            let mut state = process.state.lock();
            while !state.finished {
                if outbox.is_closed() {
                    return;
                }
                process.changed.wait(&mut state);
            }
            process.exit_frame(&state)
        };
        if let Some(frame) = frame {
            let _ = outbox.data(frame);
        }
    }
}

impl Drop for ExitWatch {
    fn drop(&mut self) {
        self.0.watches.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Why a start is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reserve {
    /// An execution of that name runs: its ID.
    NameRunning(u64),
    /// Executions running are at their bound.
    Exhausted,
}

/// A start's room in the table, and the exited executions it forgot.
#[derive(Debug)]
pub struct Reservation {
    /// The new execution's ID.
    pub id: u64,
    /// The exited executions forgotten past the bound, for the caller to drop outside the
    /// table's lock. Their keys stay remembered: a retry must not run the command again.
    pub evicted: Vec<Arc<Process>>,
}

/// Every execution the service keeps: those running and the last exited.
#[derive(Debug)]
pub struct ProcessTable {
    live: HashMap<u64, Arc<Process>>,
    exited: VecDeque<Arc<Process>>,
    names: HashMap<String, u64>,
    reserved: usize,
    next_id: u64,
    running_max: usize,
    exited_max: usize,
}

impl ProcessTable {
    /// A table of at most `running_max` running and `exited_max` exited executions.
    pub fn new(running_max: usize, exited_max: usize) -> ProcessTable {
        ProcessTable {
            live: HashMap::new(),
            exited: VecDeque::new(),
            names: HashMap::new(),
            reserved: 0,
            next_id: 1,
            running_max,
            exited_max,
        }
    }

    /// Reserves room for a start: a start forgets the oldest exited executions past the bound.
    pub fn reserve(&mut self, name: Option<&str>) -> Result<Reservation, Reserve> {
        if let Some(running) = name.and_then(|name| self.names.get(name)) {
            return Err(Reserve::NameRunning(*running));
        }
        if self.live.len() + self.reserved >= self.running_max {
            return Err(Reserve::Exhausted);
        }
        let mut evicted = Vec::new();
        while self.exited.len() > self.exited_max {
            match self.exited.pop_front() {
                Some(process) => evicted.push(process),
                None => break,
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.reserved += 1;
        if let Some(name) = name {
            self.names.insert(name.to_string(), id);
        }
        Ok(Reservation { id, evicted })
    }

    /// A reserved start began.
    pub fn insert(&mut self, process: Arc<Process>) {
        self.reserved = self.reserved.saturating_sub(1);
        self.live.insert(process.id, process);
    }

    /// A reserved start failed.
    pub fn abandon(&mut self, id: u64, name: Option<&str>) {
        self.reserved = self.reserved.saturating_sub(1);
        if let Some(name) = name
            && self.names.get(name) == Some(&id)
        {
            self.names.remove(name);
        }
    }

    /// An execution finished: it is kept among the exited, and its name is free.
    pub fn finished(&mut self, id: u64) {
        if let Some(process) = self.live.remove(&id) {
            if let Some(name) = &process.name
                && self.names.get(name) == Some(&id)
            {
                self.names.remove(name);
            }
            self.exited.push_back(process);
        }
    }

    /// The execution `id`, running or exited.
    pub fn get(&self, id: u64) -> Option<Arc<Process>> {
        self.live
            .get(&id)
            .or_else(|| self.exited.iter().find(|process| process.id == id))
            .cloned()
    }

    /// Every execution kept.
    pub fn all(&self) -> Vec<Arc<Process>> {
        self.live
            .values()
            .chain(self.exited.iter())
            .cloned()
            .collect()
    }

    /// Whether an execution runs that is the desktop's helper.
    pub fn runs_desktop_helper(&self) -> bool {
        (self.live.values()).any(|process| process.runs_desktop_helper)
    }

    /// Executions running.
    pub fn running(&self) -> usize {
        self.live.len()
    }
}

#[cfg(test)]
#[path = "process.test.rs"]
mod tests;
