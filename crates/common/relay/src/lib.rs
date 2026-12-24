//! What the two hops of a guest's traffic share: the public ingress and the node's owner ingress
//! relay the same requests, so one bound means the same thing on both.
//!
//! - [`await_head`] waits for the head of an answer under one deadline that the request's body
//!   moves: [`HeadBounds::body_idle`] between two frames of the body, [`HeadBounds::head`] after
//!   its end. [`BodyProgress`] says when the body moved, and [`WatchedBody`] tells it.

#![forbid(unsafe_code)]

mod progress;

pub use progress::{BodyProgress, HeadBounds, Unanswered, WatchedBody, await_head};
