//! The body of the pointer route: moves, taps, drags and wheel turns at display pixels.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use snafu::ensure;

use crate::bounds::{
    DEFAULT_DRAG_MS, DRAG_MS, HOLD_MS, MAX_HELPER_REQUEST_BYTES, MAX_WHEEL_NOTCHES, POINTER_ACTIONS,
};
use crate::codec::{self, Bounded};
use crate::error::{OutOfBoundsSnafu, Result};

/// A display pixel (one pixel a point).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenPoint {
    pub x: u16,
    pub y: u16,
}

/// A pointer button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerButton {
    #[default]
    Left,
    Right,
    Middle,
}

/// One pointer action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PointerAction {
    /// Moves to a point.
    Move { at: ScreenPoint },
    /// Presses and releases a button at a point; the left one by default.
    Tap {
        at: ScreenPoint,
        #[serde(default)]
        button: PointerButton,
        /// How long the button stays down, in milliseconds. A time below a click's own is a
        /// click.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hold_ms: Option<u16>,
    },
    /// Presses the left button at one point, moves to another and releases it there.
    Drag {
        from: ScreenPoint,
        to: ScreenPoint,
        /// How long the way takes, in milliseconds.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u16>,
    },
    /// Turns the wheel at a point. One of the two turns is not 0.
    Wheel {
        at: ScreenPoint,
        /// Positive notches scroll towards the top.
        #[serde(default)]
        notches: i8,
        /// Positive notches scroll towards the right.
        #[serde(default)]
        notches_right: i8,
    },
}

impl PointerAction {
    /// Why the action breaks a bound, if it does.
    fn broken(&self) -> Option<String> {
        let outside = |what, ms: &u16, range: &std::ops::RangeInclusive<u16>| {
            format!(
                "{what} of {ms} ms is not {} to {}",
                range.start(),
                range.end()
            )
        };
        match self {
            PointerAction::Tap {
                hold_ms: Some(ms), ..
            } if !HOLD_MS.contains(ms) => Some(outside("a hold", ms, &HOLD_MS)),
            PointerAction::Drag {
                duration_ms: Some(ms),
                ..
            } if !DRAG_MS.contains(ms) => Some(outside("a drag", ms, &DRAG_MS)),
            PointerAction::Wheel {
                notches,
                notches_right,
                ..
            } => {
                let most = MAX_WHEEL_NOTCHES.unsigned_abs();
                let turns = [notches, notches_right].map(|turn| turn.unsigned_abs());
                let is_turn = turns != [0, 0] && turns.iter().all(|turn| *turn <= most);
                (!is_turn).then(|| {
                    format!(
                        "a wheel turn of {notches} notches up and {notches_right} to the right is \
                         not 1 to {MAX_WHEEL_NOTCHES} either way"
                    )
                })
            }
            _ => None,
        }
    }
}

/// The body of `POST /v1/sandboxes/{id}/pointer`, answered `204`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointerRequest {
    /// 1 to 32 actions, done in order.
    pub actions: Vec<PointerAction>,
}

impl Bounded for PointerRequest {
    fn check(&self) -> Result<()> {
        let what = "a pointer request";
        ensure!(
            POINTER_ACTIONS.contains(&self.actions.len()),
            OutOfBoundsSnafu {
                what,
                reason: format!(
                    "{} actions are outside {} to {}",
                    self.actions.len(),
                    POINTER_ACTIONS.start(),
                    POINTER_ACTIONS.end()
                ),
            }
        );
        match self.actions.iter().find_map(PointerAction::broken) {
            Some(reason) => OutOfBoundsSnafu { what, reason }.fail(),
            None => Ok(()),
        }
    }
}

impl PointerRequest {
    /// Decodes a pointer request and checks every action.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        codec::decode("a pointer request", bytes, MAX_HELPER_REQUEST_BYTES)
    }

    /// Checks every action and encodes the request.
    pub fn encode(&self) -> Result<Vec<u8>> {
        codec::encode("a pointer request", self, MAX_HELPER_REQUEST_BYTES)
    }

    /// The time that its actions ask for: whoever waits for the request waits that much longer.
    pub fn asked_time(&self) -> Duration {
        let of = |action: &PointerAction| match action {
            PointerAction::Tap { hold_ms, .. } => hold_ms.unwrap_or_default(),
            PointerAction::Drag { duration_ms, .. } => duration_ms.unwrap_or(DEFAULT_DRAG_MS),
            PointerAction::Move { .. } | PointerAction::Wheel { .. } => 0,
        };
        let all = self.actions.iter().map(|action| u64::from(of(action)));
        Duration::from_millis(all.sum())
    }
}

#[cfg(test)]
#[path = "pointer.test.rs"]
mod tests;
