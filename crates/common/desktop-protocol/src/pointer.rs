//! The body of the pointer route: moves, taps, drags and wheel turns at display pixels.

use serde::{Deserialize, Serialize};
use snafu::ensure;

use crate::bounds::{MAX_HELPER_REQUEST_BYTES, MAX_WHEEL_NOTCHES, POINTER_ACTIONS};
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
    },
    /// Presses the left button at one point and releases it at another.
    Drag { from: ScreenPoint, to: ScreenPoint },
    /// Turns the wheel at a point: positive notches scroll up.
    Wheel { at: ScreenPoint, notches: i8 },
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
        for action in &self.actions {
            if let PointerAction::Wheel { notches, .. } = action {
                ensure!(
                    *notches != 0 && notches.unsigned_abs() <= MAX_WHEEL_NOTCHES.unsigned_abs(),
                    OutOfBoundsSnafu {
                        what,
                        reason: format!(
                            "a wheel turn of {notches} notches is not 1 to {MAX_WHEEL_NOTCHES} either way"
                        ),
                    }
                );
            }
        }
        Ok(())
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
}

#[cfg(test)]
#[path = "pointer.test.rs"]
mod tests;
