//! Executions: what the service keeps of each, by ID, for as long as the table keeps it.
//!
//! An execution belongs to the service, not to the connection that started it. Each output stream
//! keeps its last bytes by offset, so an attach replays them from the offset a client holds;
//! one connection at a time holds the output (a later attach takes it over), and a forwarder sends
//! the replay, then the live output, then the exit frame once the process exited and its pipes
//! closed. An output worker whose attached connection is a window behind waits, holding no lock,
//! so the process's pipe applies backpressure; a detached stream drops its oldest bytes instead.
//! Input is taken once by offset and fed to the process's pipe by a thread of its own.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::Arc;

use agentrun_guest_wire::operations::{
    ExecResult, ExitFrame, GuestFrame, OutputStream, OutputStreamName, StreamOffset, StreamReplay,
};
use bytes::Bytes;
use parking_lot::{Condvar, Mutex};

use crate::frames;
use crate::outbox::Outbox;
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
}

/// Input taken by offset and queued for the feeder.
#[derive(Debug, Default)]
struct Input {
    accepted: u64,
    queue: VecDeque<Bytes>,
    queued: u64,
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
            runs_desktop_helper,
        }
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

    /// Takes the output over for `connection`, from `offsets` (a stream not named replays from its
    /// first kept byte).
    pub fn attach(
        &self,
        connection: u64,
        outbox: Arc<Outbox>,
        offsets: &[StreamOffset],
    ) -> Attached {
        let mut state = self.state.lock();
        state.generations += 1;
        let generation = state.generations;
        let mut cursors = [0u64; 2];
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
            output.push(StreamReplay {
                stream: name,
                from,
                to: ring.end(),
            });
        }
        state.attachment = Some(Attachment {
            generation,
            connection,
            outbox,
            cursors,
        });
        let attached = Attached {
            output,
            input_offset: state.input.accepted,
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

    /// Lets go of the output whoever holds it: a restore retires the captured connections.
    pub fn retire_attachment(&self) {
        self.state.lock().attachment = None;
        self.changed.notify_all();
    }

    /// Sends the attachment of `generation` its output, then the exit frame; returns when the
    /// execution ended, another attach took the output over, or the connection closed.
    pub fn forward(&self, generation: u64, read_max: usize) {
        loop {
            let (outbox, frame, step) = {
                let mut state = self.state.lock();
                loop {
                    let Some(attachment) = &state.attachment else {
                        return;
                    };
                    if attachment.generation != generation || attachment.outbox.is_closed() {
                        return;
                    }
                    let next = (0..STREAMS.len()).find_map(|index| {
                        state.rings[index]
                            .read(attachment.cursors[index], read_max)
                            .map(|(from, data)| (index, from, data))
                    });
                    if let Some((index, from, data)) = next {
                        let end = from + data.len() as u64;
                        let frame = frames::execution_output(self.id, STREAMS[index], from, data);
                        break (Arc::clone(&attachment.outbox), frame, Some((index, end)));
                    }
                    if state.finished {
                        let frame = frames::control(&GuestFrame::Exit(ExitFrame {
                            result: ExecResult {
                                execution_id: self.id,
                                exit_code: state.exit_code.unwrap_or(-1),
                                setup_error: None,
                                oom_killed: None,
                            },
                        }));
                        break (Arc::clone(&attachment.outbox), frame, None);
                    }
                    self.changed.wait(&mut state);
                }
            };
            let Some(frame) = frame else {
                return;
            };
            if outbox.data(frame).is_err() {
                self.detach_generation(generation);
                return;
            }
            match step {
                Some((index, end)) => {
                    let mut state = self.state.lock();
                    if let Some(attachment) = &mut state.attachment
                        && attachment.generation == generation
                    {
                        attachment.cursors[index] = end;
                    }
                    drop(state);
                    self.changed.notify_all();
                }
                None => {
                    self.detach_generation(generation);
                    return;
                }
            }
        }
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
        let refused = InputRefused {
            accepted: input.accepted,
        };
        if input.closed || (input.eof && (offset + data.len() as u64 > input.accepted)) {
            return Err(refused);
        }
        if offset > input.accepted {
            return Err(refused);
        }
        let skip = (input.accepted - offset).min(data.len() as u64) as usize;
        let fresh = data.slice(skip..);
        if input.queued + fresh.len() as u64 > self.max_input {
            return Err(refused);
        }
        if !fresh.is_empty() {
            input.accepted += fresh.len() as u64;
            input.queued += fresh.len() as u64;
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
                        state.input.queued -= chunk.len() as u64;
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
            if pipe.write_all(&chunk).and_then(|()| pipe.flush()).is_err() {
                self.state.lock().input.closed = true;
                return;
            }
        }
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
