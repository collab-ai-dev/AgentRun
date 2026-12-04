use std::io::Cursor;

use flate2::read::ZlibDecoder;

use super::*;

fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let mut at = 8;
    let (mut width, mut height, mut data) = (0, 0, Vec::new());
    while at < png.len() {
        let length = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let kind = &png[at + 4..at + 8];
        let body = &png[at + 8..at + 8 + length];
        let crc = u32::from_be_bytes(png[at + 8 + length..at + 12 + length].try_into().unwrap());
        let mut check = flate2::Crc::new();
        check.update(kind);
        check.update(body);
        assert_eq!(check.sum(), crc, "chunk CRC");
        match kind {
            b"IHDR" => {
                width = u32::from_be_bytes(body[..4].try_into().unwrap());
                height = u32::from_be_bytes(body[4..8].try_into().unwrap());
                assert_eq!(&body[8..], &[8, 2, 0, 0, 0]);
            }
            b"IDAT" => data.extend_from_slice(body),
            _ => {}
        }
        at += 12 + length;
    }
    let mut raw = Vec::new();
    ZlibDecoder::new(data.as_slice())
        .read_to_end(&mut raw)
        .unwrap();
    (width, height, raw)
}

#[test]
fn the_screen_is_an_rgb_png_with_the_up_filter() {
    let (width, height) = (3u32, 2u32);
    // Row 0: blue, green, red pixels in BGRX; row 1: white, black, grey.
    let frame: Vec<u8> = [
        [255, 0, 0, 0],
        [0, 255, 0, 0],
        [0, 0, 255, 0],
        [255, 255, 255, 0],
        [0, 0, 0, 0],
        [128, 128, 128, 0],
    ]
    .concat();
    let png = encode_png(Cursor::new(frame), width, height).unwrap();
    let (w, h, raw) = decode(&png);
    assert_eq!((w, h), (3, 2));
    let stride = 1 + 3 * 3;
    assert_eq!(raw.len(), stride * 2);
    // Undo the Up filter.
    let mut previous = vec![0u8; 9];
    let mut pixels = Vec::new();
    for row in raw.chunks(stride) {
        assert_eq!(row[0], 2);
        let line: Vec<u8> = row[1..]
            .iter()
            .zip(&previous)
            .map(|(a, b)| a.wrapping_add(*b))
            .collect();
        pixels.extend_from_slice(&line);
        previous = line;
    }
    assert_eq!(
        pixels,
        vec![
            0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 0, 0, 0, 128, 128, 128
        ]
    );
}

#[test]
fn a_short_framebuffer_fails() {
    assert!(encode_png(Cursor::new(vec![0u8; 10]), 3, 2).is_err());
}

#[test]
fn a_pointer_plan_moves_presses_and_turns_the_wheel() {
    let request = PointerRequest {
        actions: vec![
            PointerAction::Tap {
                at: ScreenPoint { x: 10, y: 20 },
                button: PointerButton::Left,
            },
            PointerAction::Wheel {
                at: ScreenPoint { x: 1, y: 2 },
                notches: -3,
            },
        ],
    };
    let steps = plan(&request);
    let sends: Vec<_> = steps
        .iter()
        .filter_map(|step| match step {
            Step::Send(device, events) => Some((*device, events.clone())),
            Step::Wait(_) => None,
        })
        .collect();
    assert_eq!(sends.len(), 5);
    assert_eq!(
        sends[0],
        (
            Device::Tablet,
            vec![
                InputEvent::new(EV_ABS, ABS_X, 10),
                InputEvent::new(EV_ABS, ABS_Y, 20),
                InputEvent::new(EV_SYN, SYN_REPORT, 0),
            ]
        )
    );
    assert_eq!(sends[1].1[0], InputEvent::new(EV_KEY, BTN_LEFT, 1));
    assert_eq!(sends[1].1[1], InputEvent::new(EV_KEY, BTN_TOUCH, 1));
    assert_eq!(sends[2].1[0], InputEvent::new(EV_KEY, BTN_LEFT, 0));
    assert_eq!(
        sends[4],
        (
            Device::Mouse,
            vec![
                InputEvent::new(EV_REL, REL_WHEEL, -3),
                InputEvent::new(EV_SYN, SYN_REPORT, 0),
            ]
        )
    );
    assert_eq!(
        InputEvent::new(EV_REL, REL_WHEEL, -3).to_bytes(),
        [2, 0, 8, 0, 0xfd, 0xff, 0xff, 0xff]
    );
    assert!(steps.contains(&Step::Wait(POINTER_STEP)));
}

#[test]
fn a_point_outside_the_display_is_refused() {
    let request = PointerRequest {
        actions: vec![PointerAction::Move {
            at: ScreenPoint {
                x: DISPLAY_WIDTH,
                y: 0,
            },
        }],
    };
    assert!(check_points(&request).is_err());
}

#[tokio::test]
async fn a_plan_reaches_the_device_sockets_and_a_missing_device_fails() {
    let directory = tempfile::tempdir().unwrap();
    let tablet = tokio::net::UnixDatagram::bind(directory.path().join("tablet.sock")).unwrap();
    let paths = DesktopPaths {
        framebuffer: directory.path().join("display.fb"),
        tablet: directory.path().join("tablet.sock"),
        mouse: directory.path().join("mouse.sock"),
    };
    let moved = plan(&PointerRequest {
        actions: vec![PointerAction::Move {
            at: ScreenPoint { x: 1, y: 1 },
        }],
    });
    send_plan(&moved, &paths).await.unwrap();
    let mut datagram = [0u8; 64];
    let read = tablet.recv(&mut datagram).await.unwrap();
    assert_eq!(read, 24);
    let wheel = plan(&PointerRequest {
        actions: vec![PointerAction::Wheel {
            at: ScreenPoint { x: 1, y: 1 },
            notches: 1,
        }],
    });
    assert!(send_plan(&wheel, &paths).await.is_err(), "no mouse socket");
}
