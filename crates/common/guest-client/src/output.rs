//! What a client holds of a process's output between the task that reads the connection and the
//! caller that takes it: whole chunks in order, joined while they are short, and the credit that
//! keeps them within a window for each stream.

use std::collections::VecDeque;

use agentrun_guest_wire::operations::OutputStream;
use bytes::{Bytes, BytesMut};

/// Bytes that follow each other are joined into one chunk of at most this many.
const JOINED: usize = 32 << 10;
/// Bytes below this are copied out of the buffer they were read into, which they would hold.
const COPIED: usize = 4 << 10;
/// Past this many chunks, a stream's bytes join its own last chunk, although another stream's bytes
/// came after it.
const CHUNKS: usize = 1024;

/// Output at `offset` of its stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chunk {
    pub(crate) stream: OutputStream,
    pub(crate) offset: u64,
    pub(crate) data: Bytes,
}

/// Why output was not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The agent broke its rule: bytes past the credit, or bytes it sent before.
    Broken(&'static str),
    /// Without credit, more came than the client holds for a caller.
    Behind,
}

#[derive(Debug)]
struct Held {
    stream: OutputStream,
    offset: u64,
    data: Data,
}

#[derive(Debug)]
enum Data {
    Read(Bytes),
    Joined(BytesMut),
}

impl Data {
    fn len(&self) -> usize {
        match self {
            Data::Read(bytes) => bytes.len(),
            Data::Joined(bytes) => bytes.len(),
        }
    }

    /// Adds `more` behind what is here.
    fn join(&mut self, more: &[u8]) {
        if let Data::Read(bytes) = self {
            let mut joined = BytesMut::with_capacity((bytes.len() + more.len()).max(COPIED));
            joined.extend_from_slice(bytes);
            *self = Data::Joined(joined);
        }
        if let Data::Joined(bytes) = self {
            bytes.extend_from_slice(more);
        }
    }

    fn into_bytes(self) -> Bytes {
        match self {
            Data::Read(bytes) => bytes,
            Data::Joined(bytes) => bytes.freeze(),
        }
    }
}

/// One stream: where its next byte lies, how far the agent may send, and its last chunk.
#[derive(Clone, Copy, Debug, Default)]
struct Flow {
    begun: bool,
    next: u64,
    granted: u64,
    /// The number of its last chunk, counted from the first that was ever held.
    last: Option<u64>,
}

/// The output of one process that no caller took yet.
#[derive(Debug)]
pub(crate) struct OutputQueue {
    /// How far past what was taken the agent may send each stream; `None` where it does not know
    /// credit.
    window: Option<u64>,
    /// The bytes held where there is no credit.
    most: usize,
    chunks: VecDeque<Held>,
    /// How many chunks were taken.
    taken: u64,
    bytes: usize,
    flows: [Flow; 3],
    /// Nobody takes any more: what comes is dropped.
    released: bool,
}

fn index(stream: OutputStream) -> usize {
    match stream {
        OutputStream::Stdout => 0,
        OutputStream::Stderr => 1,
        OutputStream::Pty => 2,
    }
}

impl OutputQueue {
    pub(crate) fn new(window: Option<u64>, most: usize) -> OutputQueue {
        OutputQueue {
            window,
            most,
            chunks: VecDeque::new(),
            taken: 0,
            bytes: 0,
            flows: [Flow::default(); 3],
            released: false,
        }
    }

    /// Takes `data` at `offset` of `stream` from the agent. A stream begins at its first byte: an
    /// attach may begin where the agent's copy does.
    pub(crate) fn push(
        &mut self,
        stream: OutputStream,
        offset: u64,
        data: Bytes,
    ) -> Result<(), Refused> {
        if data.is_empty() {
            return Ok(());
        }
        let flow = &mut self.flows[index(stream)];
        if !flow.begun {
            flow.begun = true;
            flow.next = offset;
            flow.granted = (self.window).map_or(u64::MAX, |window| offset.saturating_add(window));
        }
        if offset < flow.next {
            return Err(Refused::Broken("output that it sent before"));
        }
        let end = offset.saturating_add(data.len() as u64);
        if end > flow.granted {
            return Err(Refused::Broken("output past its credit"));
        }
        let follows = offset == flow.next;
        flow.next = end;
        if self.released {
            return Ok(());
        }
        if self.window.is_none() && self.bytes + data.len() > self.most {
            return Err(Refused::Behind);
        }
        self.bytes += data.len();
        let newest = self.taken + self.chunks.len() as u64;
        let joins = (flow.last)
            .filter(|last| follows && *last >= self.taken)
            .filter(|last| last + 1 == newest || self.chunks.len() >= CHUNKS)
            .and_then(|last| usize::try_from(last - self.taken).ok())
            .and_then(|at| self.chunks.get_mut(at))
            .filter(|held| held.data.len() + data.len() <= JOINED);
        if let Some(held) = joins {
            held.data.join(&data);
            return Ok(());
        }
        flow.last = Some(newest);
        let data = match data.len() < COPIED {
            true => Bytes::copy_from_slice(&data),
            false => data,
        };
        self.chunks.push_back(Held {
            stream,
            offset,
            data: Data::Read(data),
        });
        Ok(())
    }

    /// The next chunk, and how far the agent may send its stream now, where that is to be told.
    pub(crate) fn take(&mut self) -> Option<(Chunk, Option<u64>)> {
        let held = self.chunks.pop_front()?;
        self.taken += 1;
        self.bytes -= held.data.len();
        let end = held.offset + held.data.len() as u64;
        let flow = &mut self.flows[index(held.stream)];
        let credit = self
            .window
            .filter(|window| flow.granted.saturating_sub(end) <= window / 2)
            .map(|window| {
                flow.granted = end.saturating_add(window);
                flow.granted
            });
        let chunk = Chunk {
            stream: held.stream,
            offset: held.offset,
            data: held.data.into_bytes(),
        };
        Some((chunk, credit))
    }

    /// Nobody takes any more: what is held goes, and what comes is dropped. Answers whether the
    /// agent is to be told that it may send everything, since its process would wait for a reader
    /// otherwise.
    pub(crate) fn release(&mut self) -> bool {
        self.released = true;
        self.taken += self.chunks.len() as u64;
        self.chunks = VecDeque::new();
        self.bytes = 0;
        for flow in &mut self.flows {
            flow.begun = true;
            flow.granted = u64::MAX;
        }
        self.window.is_some()
    }
}

#[cfg(test)]
#[path = "output.test.rs"]
mod tests;
