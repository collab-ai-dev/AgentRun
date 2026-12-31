//! The screen and the touch of an Android guest, through Android's own programs.
//!
//! The VM has no display device: Android composes into memory of its own. `screencap` writes it as
//! it is, and the node makes the picture of it, for the guest's own processor is slower and is the
//! tenant's. A request of touches is one line of a shell in Android, so the time between two of
//! them is the guest's and not the network's.
//!
//! - **No text of a request is in the line**: each number of it is a checked integer.
//! - What the guest writes is a guest's word: its sizes are checked before anything is taken by
//!   them.
//! - `input` ends well whatever becomes of a touch: the answer says that it was sent. Who asks
//!   looks at the screen.

use std::fmt::Write as _;
use std::time::Duration;

use agentrun_desktop_protocol::bounds::DEFAULT_DRAG_MS;
use agentrun_desktop_protocol::{PointerAction, PointerButton, PointerRequest, ScreenPoint};
use agentrun_guest_wire::boot::IN_ANDROID;
use bytes::Bytes;

use super::pointer::Stopped;
use super::screen::{Order, Pixels};
use crate::program::{Ended, Failed, Program};

/// The status of the agent's mode that enters Android where Android itself does not run: its command did not start.
const NOT_ENTERED: i64 = 125;

/// The longest side of the display. It turns with its application, so either axis may be it.
const LONG_SIDE: u16 = 1_280;
/// The longest side of a picture that the node takes.
const MAX_SIDE: u32 = 2_048;
/// The bytes before the pixels: width, height, format and colour space, each four of them.
const HEADER_BYTES: usize = 16;
/// The bytes of a pixel: red, green, blue, and one that is not used.
const PIXEL_BYTES: usize = 4;
/// The formats with that order of bytes.
const FORMATS: [u32; 2] = [1, 2];
/// The most that a picture takes.
const MOST: usize = HEADER_BYTES + (MAX_SIDE as usize) * (MAX_SIDE as usize) * PIXEL_BYTES;

/// How long a picture may take in the guest.
pub(crate) const PICTURE_TIMEOUT: Duration = Duration::from_secs(20);
/// How long a request of touches may take beside the times that it asks for.
const TOUCH_TIMEOUT: Duration = Duration::from_secs(20);
/// The most that a request of touches may say.
const TOUCH_OUTPUT: usize = 64 << 10;
/// The pause between two actions, as a shell takes it: two taps closer together are no double tap.
const PAUSE: &str = " && sleep 0.05 && ";

fn in_android(command: &[&str]) -> Vec<String> {
    let words = IN_ANDROID.iter().chain(command);
    words.map(|word| (*word).to_owned()).collect()
}

/// The program that writes the screen.
pub(crate) fn screencap() -> Program {
    Program {
        argv: in_android(&["/system/bin/screencap"]),
        input: Bytes::new(),
        most: MOST,
        is_told_by_arguments: true,
    }
}

/// The picture that `screencap` wrote.
pub(crate) fn picture(ended: Ended) -> Result<Pixels, String> {
    if ended.status != 0 {
        return Err(format!(
            "Android's screencap ended with status {}: {}",
            ended.status, ended.reason
        ));
    }
    let mut data = ended.output;
    let word = |at: usize| {
        let bytes = data.get(at * 4..at * 4 + 4)?;
        bytes.try_into().ok().map(u32::from_le_bytes)
    };
    let (Some(width), Some(height), Some(format)) = (word(0), word(1), word(2)) else {
        return Err("Android's picture has no header".to_owned());
    };
    let sides = 1..=MAX_SIDE;
    if !sides.contains(&width) || !sides.contains(&height) || !FORMATS.contains(&format) {
        return Err(format!(
            "Android's picture is {width}x{height} of format {format}, which the node does not read"
        ));
    }
    let length = HEADER_BYTES + width as usize * height as usize * PIXEL_BYTES;
    if data.len() != length {
        return Err(format!(
            "Android's picture of {width}x{height} is {} bytes and not {length}",
            data.len()
        ));
    }
    data.drain(..HEADER_BYTES);
    Ok(Pixels {
        width,
        height,
        order: Order::Rgbx,
        data,
    })
}

/// A request of touches as one line of a shell in Android, and how long it may take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Touches {
    pub line: String,
    pub within: Duration,
}

/// The line that does `request`, or why it is refused; the whole of it is checked first.
pub(crate) fn touches(request: &PointerRequest) -> Result<Touches, String> {
    let mut line = String::new();
    for action in &request.actions {
        if !line.is_empty() {
            line.push_str(PAUSE);
        }
        // Writing to a text does not fail.
        let _ = match *action {
            PointerAction::Move { .. } => {
                return Err("an Android screen has no pointer to move without a touch".to_owned());
            }
            PointerAction::Tap {
                at,
                button,
                hold_ms,
            } => {
                if button != PointerButton::Left {
                    return Err(
                        "an Android screen has one button: a long press is a tap with hold_ms"
                            .to_owned(),
                    );
                }
                let ScreenPoint { x, y } = inside(at)?;
                match hold_ms.unwrap_or_default() {
                    0 => write!(line, "cmd input tap {x} {y}"),
                    hold => write!(line, "cmd input swipe {x} {y} {x} {y} {hold}"),
                }
            }
            PointerAction::Drag {
                from,
                to,
                duration_ms,
            } => {
                let (from, to) = (inside(from)?, inside(to)?);
                let takes = duration_ms.unwrap_or(DEFAULT_DRAG_MS);
                write!(
                    line,
                    "cmd input swipe {} {} {} {} {takes}",
                    from.x, from.y, to.x, to.y
                )
            }
            PointerAction::Wheel {
                at,
                notches,
                notches_right,
            } => {
                let ScreenPoint { x, y } = inside(at)?;
                let _ = write!(line, "cmd input mouse scroll {x} {y}");
                for (axis, turn) in [("VSCROLL", notches), ("HSCROLL", notches_right)] {
                    if turn != 0 {
                        let _ = write!(line, " --axis {axis},{turn}");
                    }
                }
                Ok(())
            }
        };
    }
    Ok(Touches {
        line,
        within: TOUCH_TIMEOUT + request.asked_time(),
    })
}

/// Android turns its display with its application, and ignores a touch outside of it: only what no
/// turn of it holds is refused.
fn inside(at: ScreenPoint) -> Result<ScreenPoint, String> {
    if at.x < LONG_SIDE && at.y < LONG_SIDE {
        return Ok(at);
    }
    Err(format!(
        "({}, {}) is outside an Android display, whose longest side is {LONG_SIDE}",
        at.x, at.y
    ))
}

impl Touches {
    /// The shell that does them.
    pub(crate) fn program(&self) -> Program {
        Program {
            argv: in_android(&["/system/bin/sh", "-c", &self.line]),
            input: Bytes::new(),
            most: TOUCH_OUTPUT,
            is_told_by_arguments: true,
        }
    }
}

/// What became of the touches.
pub(crate) fn touched(ended: Result<Ended, Failed>) -> Result<(), Stopped> {
    match ended {
        Ok(ended) if ended.status == 0 => Ok(()),
        Ok(ended) if ended.status == NOT_ENTERED => Err(Stopped::NotNow(ended.reason)),
        // The line stops at the first step that fails: those before it were done.
        Ok(_) | Err(Failed::Unknown(_)) => Err(Stopped::Midway),
        Err(Failed::NotNow(why)) => Err(Stopped::NotNow(why)),
        Err(Failed::Missing(why)) => Err(Stopped::Never(why)),
    }
}

#[cfg(test)]
#[path = "android.test.rs"]
mod tests;
