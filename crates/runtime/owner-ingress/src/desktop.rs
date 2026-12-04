//! Desktop routes: a desktop guest's screen and pointer, served from the VM's display and
//! pointer devices, as the route names them, with no guest service and no session.
//!
//! The screen reads the framebuffer one row at a time on the blocking pool, converts BGRX rows
//! to RGB and encodes PNG with the Up filter and deflate's fastest level, holding one row and
//! the image. The pointer checks every action of the request, then sends each as datagrams of
//! 8-byte events (`type`, `code`, `value`, little-endian) to the tablet or the mouse socket,
//! with the waits its plan needs; a device that has not taken earlier events refuses the next
//! datagram and the request fails.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_desktop_protocol::bounds::{DISPLAY_HEIGHT, DISPLAY_WIDTH, MAX_HELPER_REQUEST_BYTES};
use agentrun_desktop_protocol::{PointerAction, PointerButton, PointerRequest, ScreenPoint};
use agentrun_error::DataPlaneCode;
use bytes::Bytes;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use http::header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue};
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt, Limited};
use hyper::body::Body as HttpBody;

use crate::body::{Body, BodyError, empty, full};
use crate::refusal::{Refusal, RefusalReason};
use crate::request::{Parsed, Target};
use crate::route::Route;

/// The bytes of one framebuffer pixel: blue, green, red, unused.
const BGRX: usize = 4;

/// The pause between the steps of a tap, a drag or a wheel turn.
pub const POINTER_STEP: Duration = Duration::from_millis(30);

/// Where a desktop guest's devices are, as its route names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopPaths {
    /// The framebuffer file the VMM maps into the guest.
    pub framebuffer: PathBuf,
    /// The tablet's datagram socket: absolute moves, buttons, touch.
    pub tablet: PathBuf,
    /// The mouse's datagram socket: relative moves, buttons, the wheel.
    pub mouse: PathBuf,
}

/// Serves a screen or pointer request of a running sandbox.
pub(crate) async fn serve<B>(
    request: Request<B>,
    parsed: &Parsed,
    route: &Route,
) -> Result<Response<Body>, Refusal>
where
    B: HttpBody<Data = Bytes> + Send + Unpin + 'static,
    B::Error: Into<BodyError>,
{
    let no_display = || {
        Refusal::code(
            DataPlaneCode::Unsupported,
            RefusalReason::Request,
            "the VM has no display",
        )
    };
    let paths = match (&route.desktop, route.vsock.is_some()) {
        (Some(desktop), true) => desktop.clone(),
        (None, true) => return Err(no_display()),
        (_, false) => {
            return Err(Refusal::unavailable(
                RefusalReason::Guest,
                "no VMM serves the guest",
            ));
        }
    };
    match parsed.target {
        Target::Screen => {
            let png = tokio::task::spawn_blocking(move || screen(&paths.framebuffer))
                .await
                .map_err(|_| unavailable("the screen's read stopped"))?
                .map_err(|_| unavailable("the framebuffer cannot be read"))?;
            let mut response = Response::new(full(png));
            let headers = response.headers_mut();
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("image/png"));
            headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
            Ok(response)
        }
        _ => {
            let body = Limited::new(request.into_body(), MAX_HELPER_REQUEST_BYTES)
                .collect()
                .await
                .map_err(|_| Refusal::invalid("the pointer request is too large or broken"))?
                .to_bytes();
            let pointer = PointerRequest::decode(&body)
                .map_err(|error| Refusal::invalid(error.to_string()))?;
            check_points(&pointer)?;
            send_plan(&plan(&pointer), &paths)
                .await
                .map_err(|_| unavailable("a pointer device refused its events"))?;
            let mut response = Response::new(empty());
            *response.status_mut() = StatusCode::NO_CONTENT;
            Ok(response)
        }
    }
}

fn unavailable(message: &'static str) -> Refusal {
    Refusal::unavailable(RefusalReason::Guest, message)
}

/// Refuses a point outside the display.
fn check_points(request: &PointerRequest) -> Result<(), Refusal> {
    let inside = |point: &ScreenPoint| point.x < DISPLAY_WIDTH && point.y < DISPLAY_HEIGHT;
    let valid = request.actions.iter().all(|action| match action {
        PointerAction::Move { at }
        | PointerAction::Tap { at, .. }
        | PointerAction::Wheel { at, .. } => inside(at),
        PointerAction::Drag { from, to } => inside(from) && inside(to),
    });
    if valid {
        Ok(())
    } else {
        Err(Refusal::invalid("a point is outside the display"))
    }
}

/// Reads the framebuffer and encodes its PNG.
pub fn screen(framebuffer: &Path) -> io::Result<Vec<u8>> {
    let file = File::open(framebuffer)?;
    encode_png(file, u32::from(DISPLAY_WIDTH), u32::from(DISPLAY_HEIGHT))
}

/// Encodes `height` rows of `width` BGRX pixels read from `frame` as an RGB PNG: the Up
/// filter, deflate's fastest level. It holds one row of each kind and the image.
pub fn encode_png(mut frame: impl Read, width: u32, height: u32) -> io::Result<Vec<u8>> {
    let pixels = width as usize;
    let mut bgrx = vec![0u8; pixels * BGRX];
    let mut previous = vec![0u8; pixels * 3];
    let mut row = vec![0u8; pixels * 3 + 1];
    let mut deflate = ZlibEncoder::new(Vec::new(), Compression::fast());
    for _ in 0..height {
        frame.read_exact(&mut bgrx)?;
        row[0] = 2; // Up
        for (index, pixel) in bgrx.chunks_exact(BGRX).enumerate() {
            let rgb = [pixel[2], pixel[1], pixel[0]];
            for (channel, value) in rgb.into_iter().enumerate() {
                let at = index * 3 + channel;
                row[at + 1] = value.wrapping_sub(previous[at]);
                previous[at] = value;
            }
        }
        deflate.write_all(&row)?;
    }
    let data = deflate.finish()?;

    let mut png = Vec::with_capacity(data.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &data);
    chunk(&mut png, b"IEND", &[]);
    Ok(png)
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&(data.len() as u32).to_be_bytes());
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let mut crc = flate2::Crc::new();
    crc.update(kind);
    crc.update(data);
    png.extend_from_slice(&crc.sum().to_be_bytes());
}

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
const BTN_TOUCH: u16 = 0x14a;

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

/// One step of a pointer plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// A datagram of events, ending with a report.
    Send(Device, Vec<InputEvent>),
    /// A pause.
    Wait(Duration),
}

fn report(mut events: Vec<InputEvent>) -> Vec<InputEvent> {
    events.push(InputEvent::new(EV_SYN, SYN_REPORT, 0));
    events
}

fn move_to(at: ScreenPoint) -> Step {
    Step::Send(
        Device::Tablet,
        report(vec![
            InputEvent::new(EV_ABS, ABS_X, i32::from(at.x)),
            InputEvent::new(EV_ABS, ABS_Y, i32::from(at.y)),
        ]),
    )
}

fn press(button: PointerButton, down: bool) -> Step {
    let code = match button {
        PointerButton::Left => BTN_LEFT,
        PointerButton::Right => BTN_RIGHT,
        PointerButton::Middle => BTN_MIDDLE,
    };
    let value = i32::from(down);
    let mut events = vec![InputEvent::new(EV_KEY, code, value)];
    if button == PointerButton::Left {
        events.push(InputEvent::new(EV_KEY, BTN_TOUCH, value));
    }
    Step::Send(Device::Tablet, report(events))
}

/// The steps of a checked request, in order.
pub fn plan(request: &PointerRequest) -> Vec<Step> {
    let mut steps = Vec::with_capacity(request.actions.len() * 6);
    for action in &request.actions {
        match *action {
            PointerAction::Move { at } => steps.push(move_to(at)),
            PointerAction::Tap { at, button } => {
                steps.push(move_to(at));
                steps.push(Step::Wait(POINTER_STEP));
                steps.push(press(button, true));
                steps.push(Step::Wait(POINTER_STEP));
                steps.push(press(button, false));
            }
            PointerAction::Drag { from, to } => {
                steps.push(move_to(from));
                steps.push(Step::Wait(POINTER_STEP));
                steps.push(press(PointerButton::Left, true));
                steps.push(Step::Wait(POINTER_STEP));
                steps.push(move_to(to));
                steps.push(Step::Wait(POINTER_STEP));
                steps.push(press(PointerButton::Left, false));
            }
            PointerAction::Wheel { at, notches } => {
                steps.push(move_to(at));
                steps.push(Step::Wait(POINTER_STEP));
                steps.push(Step::Send(
                    Device::Mouse,
                    report(vec![InputEvent::new(EV_REL, REL_WHEEL, i32::from(notches))]),
                ));
            }
        }
        steps.push(Step::Wait(POINTER_STEP));
    }
    steps
}

async fn send_plan(steps: &[Step], paths: &DesktopPaths) -> io::Result<()> {
    let socket = tokio::net::UnixDatagram::unbound()?;
    for step in steps {
        match step {
            Step::Wait(pause) => tokio::time::sleep(*pause).await,
            Step::Send(device, events) => {
                let target = match device {
                    Device::Tablet => &paths.tablet,
                    Device::Mouse => &paths.mouse,
                };
                let datagram: Vec<u8> = events.iter().flat_map(|event| event.to_bytes()).collect();
                let sent = socket.send_to(&datagram, target).await?;
                if sent != datagram.len() {
                    return Err(io::ErrorKind::WriteZero.into());
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "desktop.test.rs"]
mod tests;
