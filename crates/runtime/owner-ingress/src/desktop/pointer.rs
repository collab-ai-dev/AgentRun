//! The pointer: a request's actions as datagrams of 8-byte events (`type`, `code`, `value`,
//! little-endian) to the VM's tablet and mouse.
//!
//! macOS takes the tablet as a trackpad: it moves its pointer only while a finger touches, and
//! takes a finger that stays for a long press. So each action begins with a touch at its point,
//! in the same datagram as the point, and ends with the finger lifted.

use std::io;
use std::os::unix::net::UnixDatagram;
use std::time::Duration;

use agentrun_desktop_protocol::bounds::{DISPLAY_HEIGHT, DISPLAY_WIDTH};
use agentrun_desktop_protocol::{PointerAction, PointerButton, PointerRequest, ScreenPoint};
use tokio_util::sync::CancellationToken;

use super::DesktopPaths;

/// What the guest has to see a touch, a lift or a released button.
pub const SETTLE: Duration = Duration::from_millis(50);
/// How often a release is tried while the guest takes no events: one second in all.
const RELEASE_TRIES: u32 = 20;
/// How long a tap holds its button.
pub const HOLD: Duration = Duration::from_millis(80);
/// The points of a drag between its two ends, and the time between them: a pointer that jumps
/// from one end to the other drags nothing.
pub const DRAG_STEPS: u16 = 20;
pub const DRAG_STEP: Duration = Duration::from_millis(10);

/// The largest value of the tablet's axes, which are not pixels; the smallest is 0.
const AXIS_MAX: u32 = 0x7fff;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const EV_ABS: u16 = 3;
const SYN_REPORT: u16 = 0;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const REL_WHEEL: u16 = 8;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const BTN_TOOL_FINGER: u16 = 0x145;
const BTN_TOUCH: u16 = 0x14a;

/// An input event as the pointer devices take it.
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

/// Which device a datagram goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// The absolute tablet.
    Tablet,
    /// The relative mouse.
    Mouse,
}

/// One datagram of a plan and the pause after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub device: Device,
    /// The events, the last one a report.
    pub events: Vec<InputEvent>,
    pub then: Duration,
}

/// Why a plan did not end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// The VM has no such device; nothing was sent.
    NoDevice,
    /// The guest has not taken earlier events; nothing was sent.
    Full,
    /// Nothing listens at the device's socket; nothing was sent.
    Gone,
    /// After so many steps.
    Midway(usize),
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
            PointerAction::Tap { at, button } => {
                steps.push(touch(at)?);
                steps.push(press(button, true, HOLD));
                steps.push(press(button, false, SETTLE));
                steps.push(lift());
            }
            PointerAction::Drag { from, to } => {
                inside(to)?;
                steps.push(touch(from)?);
                steps.push(press(PointerButton::Left, true, SETTLE));
                for step in 1..=DRAG_STEPS {
                    let along = |from: u16, to: u16| {
                        let (from, to) = (i32::from(from), i32::from(to));
                        let at = from + (to - from) * i32::from(step) / i32::from(DRAG_STEPS);
                        u16::try_from(at).unwrap_or_default()
                    };
                    let at = ScreenPoint {
                        x: along(from.x, to.x),
                        y: along(from.y, to.y),
                    };
                    steps.push(tablet(position(at)?.to_vec(), DRAG_STEP));
                }
                steps.push(press(PointerButton::Left, false, SETTLE));
                steps.push(lift());
            }
            PointerAction::Wheel { at, notches } => {
                steps.push(touch(at)?);
                steps.push(lift());
                steps.push(Step {
                    device: Device::Mouse,
                    events: report(vec![InputEvent::new(EV_REL, REL_WHEEL, notches.into())]),
                    then: SETTLE,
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
    Step {
        device: Device::Tablet,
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

/// Every button up and the finger lifted, whatever of it was down.
fn release() -> Step {
    let mut events: Vec<_> = [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE]
        .into_iter()
        .chain([BTN_TOUCH, BTN_TOOL_FINGER])
        .map(|code| InputEvent::new(EV_KEY, code, 0))
        .collect();
    events = report(events);
    Step {
        device: Device::Tablet,
        events,
        then: Duration::ZERO,
    }
}

/// Sends the plan's datagrams with its pauses, until `ended`: the run that the plan was for is
/// over then, and the guest with it.
///
/// A guest that has not taken earlier events refuses the next datagram at once, and no request
/// waits for one that stopped reading. A plan that stops with something down lets go of it, and
/// waits a moment for room to say so: a button held for good would make every later move a drag.
pub async fn send_plan(
    steps: &[Step],
    paths: &DesktopPaths,
    ended: &CancellationToken,
) -> Result<(), Stopped> {
    let socket = sender().map_err(|_| Stopped::Gone)?;
    for (sent, step) in steps.iter().enumerate() {
        if let Err(error) = send(&socket, step, paths) {
            if sent == 0 {
                return Err(match error.kind() {
                    io::ErrorKind::NotFound => Stopped::NoDevice,
                    io::ErrorKind::WouldBlock => Stopped::Full,
                    _ => Stopped::Gone,
                });
            }
            let_go(&socket, paths).await;
            return Err(Stopped::Midway(sent));
        }
        tokio::select! {
            () = tokio::time::sleep(step.then) => {}
            () = ended.cancelled() => {
                let_go(&socket, paths).await;
                return Err(Stopped::Midway(sent + 1));
            }
        }
    }
    Ok(())
}

/// Sends the release, waiting boundedly for a guest that takes no events now.
async fn let_go(socket: &UnixDatagram, paths: &DesktopPaths) {
    for _ in 0..RELEASE_TRIES {
        match send(socket, &release(), paths) {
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

fn send(socket: &UnixDatagram, step: &Step, paths: &DesktopPaths) -> io::Result<()> {
    let target = match step.device {
        Device::Tablet => &paths.tablet,
        Device::Mouse => &paths.mouse,
    };
    let datagram: Vec<u8> = step
        .events
        .iter()
        .flat_map(|event| event.to_bytes())
        .collect();
    socket.send_to(&datagram, target).map(drop)
}

#[cfg(test)]
#[path = "pointer.test.rs"]
mod tests;
