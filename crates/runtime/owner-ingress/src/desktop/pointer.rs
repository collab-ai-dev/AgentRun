//! The pointer of a macOS guest: a request's actions as datagrams of 8-byte events (`type`,
//! `code`, `value`, little-endian) to the VM's tablet, and turns of the wheel, which the desktop
//! helper posts in the guest.
//!
//! macOS takes the tablet as a trackpad: it moves its pointer only while a finger touches, and
//! takes a finger that stays for a long press. So each action begins with a touch at its point,
//! in the same datagram as the point, and ends with the finger lifted. A drag moves with the
//! button down, for a pointer that jumps from one end to the other drags nothing.
//!
//! **A request that pressed or turned something is never one to repeat.** Before its first press
//! or turn it has done nothing: a pointer that only moved can be moved again.

use std::future::Future;
use std::io;
use std::os::unix::net::UnixDatagram;
use std::time::Duration;

use agentrun_desktop_protocol::bounds::{
    DEFAULT_DRAG_MS, DISPLAY_HEIGHT, DISPLAY_WIDTH, WHEEL_NOTCH_PIXELS,
};
use agentrun_desktop_protocol::{PointerAction, PointerButton, PointerRequest, ScreenPoint};
use rustix::io::Errno;
use tokio_util::sync::CancellationToken;

use super::DesktopPaths;

/// What the guest has to see a touch, a lift or a released button.
pub const SETTLE: Duration = Duration::from_millis(50);
/// How often a release is tried while the guest takes no events: one second in all.
const RELEASE_TRIES: u32 = 20;
/// The shortest time that a tap holds its button.
pub const HOLD: Duration = Duration::from_millis(80);
/// The time between two points of a drag, in milliseconds, where they are not too many.
const DRAG_STEP_MS: u16 = 10;
/// The most points of a drag: a long one takes longer steps.
const DRAG_STEPS: u16 = 200;

/// The largest value of the tablet's axes, which are not pixels; the smallest is 0.
const AXIS_MAX: u32 = 0x7fff;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const BTN_TOOL_FINGER: u16 = 0x145;
const BTN_TOUCH: u16 = 0x14a;

/// An input event as the tablet takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputEvent {
    /// The event type.
    pub kind: u16,
    /// The event code.
    pub code: u16,
    /// The value.
    pub value: i32,
}

impl InputEvent {
    const fn new(kind: u16, code: u16, value: i32) -> Self {
        InputEvent { kind, code, value }
    }

    /// The event's 8 bytes.
    pub fn to_bytes(self) -> [u8; 8] {
        let mut bytes = [0u8; 8];
        bytes[..2].copy_from_slice(&self.kind.to_le_bytes());
        bytes[2..4].copy_from_slice(&self.code.to_le_bytes());
        bytes[4..].copy_from_slice(&self.value.to_le_bytes());
        bytes
    }
}

/// One step of a plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// One datagram to the tablet, and the pause after it.
    Tablet {
        /// The events, the last one a report.
        events: Vec<InputEvent>,
        then: Duration,
    },
    /// A turn of the wheel where the pointer is, in pixels.
    Turn {
        /// Towards the top.
        up: i32,
        /// Towards the right.
        right: i32,
    },
}

impl Step {
    /// Whether the step presses a button: what it does is not done again.
    fn presses(&self) -> bool {
        let is_button = |event: &InputEvent| {
            event.kind == EV_KEY && event.value != 0 && BUTTONS.contains(&event.code)
        };
        matches!(self, Step::Tablet { events, .. } if events.iter().any(is_button))
    }
}

/// Why a request did not end. Of all but the last, nothing was done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// The VM has no such device.
    NoDevice,
    /// The guest has not taken earlier events.
    Full,
    /// Nothing listens at the device's socket, or the run is over.
    Gone,
    /// The guest's own part of it cannot be reached now.
    NotNow(String),
    /// The guest does not do it, and never will.
    Never(String),
    /// Something was pressed or turned, or may have been.
    Midway,
}

/// What turns the wheel of a guest whose VM has none that its system obeys.
pub trait Wheel: Send + Sync {
    /// Turns it where the pointer is, in pixels towards the top and the right.
    fn turn(&self, up: i32, right: i32) -> impl Future<Output = Result<(), Stopped>> + Send;
}

/// The plan of a request's body, or why it is refused; the whole of it is checked before the
/// first event.
pub fn plan_of(body: &[u8]) -> Result<Vec<Step>, String> {
    let request = PointerRequest::decode(body).map_err(|error| error.to_string())?;
    plan(&request)
}

/// The steps of a request, in order; refused where a point lies outside the display.
pub fn plan(request: &PointerRequest) -> Result<Vec<Step>, String> {
    let mut steps = Vec::with_capacity(request.actions.len() * 4);
    for action in &request.actions {
        match *action {
            PointerAction::Move { at } => {
                steps.push(touch(at)?);
                steps.push(lift());
            }
            PointerAction::Tap {
                at,
                button,
                hold_ms,
            } => {
                let hold = Duration::from_millis(hold_ms.unwrap_or_default().into());
                steps.push(touch(at)?);
                steps.push(press(button, true, hold.max(HOLD)));
                steps.push(press(button, false, SETTLE));
                steps.push(lift());
            }
            PointerAction::Drag {
                from,
                to,
                duration_ms,
            } => {
                inside(to)?;
                let takes = duration_ms.unwrap_or(DEFAULT_DRAG_MS);
                let count = (takes / DRAG_STEP_MS).clamp(1, DRAG_STEPS);
                let pause = Duration::from_millis(takes.into()) / u32::from(count);
                steps.push(touch(from)?);
                steps.push(press(PointerButton::Left, true, SETTLE));
                for step in 1..=count {
                    let along = |from: u16, to: u16| {
                        let (from, to) = (i32::from(from), i32::from(to));
                        let at = from + (to - from) * i32::from(step) / i32::from(count);
                        u16::try_from(at).unwrap_or_default()
                    };
                    let at = ScreenPoint {
                        x: along(from.x, to.x),
                        y: along(from.y, to.y),
                    };
                    steps.push(tablet(position(at)?.to_vec(), pause));
                }
                steps.push(press(PointerButton::Left, false, SETTLE));
                steps.push(lift());
            }
            PointerAction::Wheel {
                at,
                notches,
                notches_right,
            } => {
                steps.push(touch(at)?);
                steps.push(lift());
                steps.push(Step::Turn {
                    up: i32::from(notches) * WHEEL_NOTCH_PIXELS,
                    right: i32::from(notches_right) * WHEEL_NOTCH_PIXELS,
                });
            }
        }
    }
    Ok(steps)
}

fn inside(at: ScreenPoint) -> Result<(), String> {
    if at.x < DISPLAY_WIDTH && at.y < DISPLAY_HEIGHT {
        return Ok(());
    }
    Err(format!(
        "({}, {}) is outside the {DISPLAY_WIDTH}x{DISPLAY_HEIGHT} display",
        at.x, at.y
    ))
}

/// A pixel on the tablet's axis; the last pixel is the axis's end.
fn axis(pixel: u16, pixels: u16) -> i32 {
    let value = u32::from(pixel) * AXIS_MAX / (u32::from(pixels) - 1);
    i32::try_from(value).unwrap_or_default()
}

fn position(at: ScreenPoint) -> Result<[InputEvent; 2], String> {
    inside(at)?;
    Ok([
        InputEvent::new(EV_ABS, ABS_X, axis(at.x, DISPLAY_WIDTH)),
        InputEvent::new(EV_ABS, ABS_Y, axis(at.y, DISPLAY_HEIGHT)),
    ])
}

fn report(mut events: Vec<InputEvent>) -> Vec<InputEvent> {
    events.push(InputEvent::new(EV_SYN, SYN_REPORT, 0));
    events
}

fn tablet(events: Vec<InputEvent>, then: Duration) -> Step {
    Step::Tablet {
        events: report(events),
        then,
    }
}

fn touch(at: ScreenPoint) -> Result<Step, String> {
    let mut events = position(at)?.to_vec();
    events.push(InputEvent::new(EV_KEY, BTN_TOOL_FINGER, 1));
    events.push(InputEvent::new(EV_KEY, BTN_TOUCH, 1));
    Ok(tablet(events, SETTLE))
}

fn lift() -> Step {
    tablet(
        vec![
            InputEvent::new(EV_KEY, BTN_TOUCH, 0),
            InputEvent::new(EV_KEY, BTN_TOOL_FINGER, 0),
        ],
        SETTLE,
    )
}

fn press(button: PointerButton, down: bool, then: Duration) -> Step {
    let code = match button {
        PointerButton::Left => BTN_LEFT,
        PointerButton::Right => BTN_RIGHT,
        PointerButton::Middle => BTN_MIDDLE,
    };
    tablet(vec![InputEvent::new(EV_KEY, code, down.into())], then)
}

/// The buttons that an action presses.
const BUTTONS: [u16; 3] = [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE];

/// Every button up and the finger lifted, whatever of it was down.
fn release() -> Vec<InputEvent> {
    let codes = BUTTONS.into_iter().chain([BTN_TOUCH, BTN_TOOL_FINGER]);
    report(codes.map(|code| InputEvent::new(EV_KEY, code, 0)).collect())
}

/// Does the plan's steps with its pauses, until `ended`: the run that the plan was for is over
/// then, and the guest with it.
///
/// A guest that has not taken earlier events refuses the next datagram at once, and no request
/// waits for one that stopped reading. A plan that stops with something down lets go of it, and
/// waits a moment for room to say so: a button held for good would make every later move a drag.
pub async fn send_plan(
    steps: &[Step],
    paths: &DesktopPaths,
    ended: &CancellationToken,
    wheel: &impl Wheel,
) -> Result<(), Stopped> {
    let socket = sender().map_err(|_| Stopped::Gone)?;
    let (mut is_touched, mut has_acted) = (false, false);
    for step in steps {
        let done = match step {
            Step::Tablet { events, then } => match send(&socket, events, paths) {
                Ok(()) => {
                    is_touched = true;
                    has_acted |= step.presses();
                    tokio::select! {
                        () = tokio::time::sleep(*then) => Ok(()),
                        () = ended.cancelled() => Err(Stopped::Gone),
                    }
                }
                Err(error) => Err(match error.kind() {
                    io::ErrorKind::NotFound => Stopped::NoDevice,
                    io::ErrorKind::WouldBlock => Stopped::Full,
                    _ => Stopped::Gone,
                }),
            },
            Step::Turn { up, right } => {
                let turned = tokio::select! {
                    turned = wheel.turn(*up, *right) => turned,
                    () = ended.cancelled() => Err(Stopped::Midway),
                };
                has_acted |= turned.is_ok();
                turned
            }
        };
        if let Err(stopped) = done {
            if is_touched {
                let_go(&socket, paths).await;
            }
            return Err(if has_acted { Stopped::Midway } else { stopped });
        }
    }
    Ok(())
}

/// Sends the release, waiting boundedly for a guest that takes no events now.
async fn let_go(socket: &UnixDatagram, paths: &DesktopPaths) {
    let release = release();
    for _ in 0..RELEASE_TRIES {
        match send(socket, &release, paths) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                tokio::time::sleep(SETTLE).await;
            }
            _ => return,
        }
    }
}

fn sender() -> io::Result<UnixDatagram> {
    let socket = UnixDatagram::unbound()?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

/// Sends `events` as one datagram. A tablet with no room for it is `WouldBlock`.
fn send(socket: &UnixDatagram, events: &[InputEvent], paths: &DesktopPaths) -> io::Result<()> {
    let datagram: Vec<u8> = events.iter().flat_map(|event| event.to_bytes()).collect();
    match socket.send_to(&datagram, &paths.tablet) {
        Ok(_) => Ok(()),
        // What macOS answers of a full socket.
        Err(error) if error.raw_os_error() == Some(Errno::NOBUFS.raw_os_error()) => {
            Err(io::ErrorKind::WouldBlock.into())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "pointer.test.rs"]
mod tests;
