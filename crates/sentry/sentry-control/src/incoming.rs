//! What a launcher reads: a reply to one of its requests, or an event.

use crate::error::{Error, UnknownKindSnafu};
use crate::event::Event;
use crate::frame::Frame;
use crate::reply::Reply;

/// A frame the sentry sent, told apart by kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Incoming {
    /// A reply, with its request's ID.
    Reply {
        id: u32,
        reply: Reply,
    },
    Event(Event),
}

impl Incoming {
    /// Decodes a frame: kinds 101 to 108 are replies, 201 to 203 events; any other kind is
    /// refused.
    pub fn decode(frame: Frame<'_>) -> Result<Incoming, Error> {
        if Event::is_event(frame.kind) {
            return Event::decode(frame.kind, frame.payload).map(Incoming::Event);
        }
        if (Reply::HELLO..=Reply::THREADS).contains(&frame.kind) {
            return Reply::decode(frame.kind, frame.payload).map(|reply| Incoming::Reply {
                id: frame.id,
                reply,
            });
        }
        UnknownKindSnafu { kind: frame.kind }.fail()
    }
}

#[cfg(test)]
#[path = "incoming.test.rs"]
mod tests;
