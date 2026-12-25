//! What the two hops of a guest's traffic share: the public ingress and the node's owner ingress
//! relay the same requests, so one bound means the same thing on both.
//!
//! - The names of the headers both must read alike.
//! - [`await_head`] waits for the head of an answer under one deadline that the request's body
//!   moves: [`HeadBounds::body_idle`] between two frames of the body, [`HeadBounds::head`] after
//!   its end. [`BodyProgress`] says when the body moved, and [`WatchedBody`] tells it.
//! - [`copy_both`] moves the bytes of a tunnel, with a bound on silence and no buffer while the
//!   tunnel is idle.
//! - [`Heard`] finds the connection on which nothing moves, at its socket ([`HeardIo`]).
//! - [`LingerIo`] ends a connection so that an answer given before the request's body was read
//!   reaches the peer.
//! - [`StallTable`] bounds the streams whose readers take nothing, which the shared connection
//!   between the hops would otherwise let pile up unread bytes; [`StallBody`] tells it of a body.

#![forbid(unsafe_code)]

mod copy;
mod heard;
mod linger;
mod names;
mod progress;
mod stall;
mod stall_body;

pub use copy::{Copied, CopyEnd, Direction, PIECE_BYTES, Silence, copy_both};
pub use heard::{Heard, HeardIo};
pub use linger::{LINGER, LINGER_QUIET, LingerIo, Unread, UnreadBody};
pub use names::{
    NOT_HERE_HEADER, NOT_SWITCHED_HEADER, ORIGIN_CLAIMS, STREAM_IDLE_HEADER, STREAM_IDLE_SECS,
};
pub use progress::{BodyProgress, HeadBounds, Unanswered, WatchedBody, await_head};
pub use stall::{SWEEP_PERIOD, StallBounds, StallTable, StallWatch};
pub use stall_body::StallBody;
