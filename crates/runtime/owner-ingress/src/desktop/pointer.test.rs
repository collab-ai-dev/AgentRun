#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use super::*;

const SYN: (u16, u16, i32) = (EV_SYN, SYN_REPORT, 0);

/// A step's device, its events and its wait in milliseconds.
type Planned = (Device, Vec<(u16, u16, i32)>, u64);

fn at(x: u16, y: u16) -> ScreenPoint {
    ScreenPoint { x, y }
}

fn steps(action: PointerAction) -> Vec<Planned> {
    let request = PointerRequest {
        actions: vec![action],
    };
    let steps = plan(&request).unwrap();
    steps
        .into_iter()
        .map(|step| {
            let events = step.events.iter().map(|e| (e.kind, e.code, e.value));
            let then = u64::try_from(step.then.as_millis()).unwrap();
            (step.device, events.collect(), then)
        })
        .collect()
}

fn touched(x: i32, y: i32) -> Planned {
    let events = vec![
        (EV_ABS, ABS_X, x),
        (EV_ABS, ABS_Y, y),
        (EV_KEY, BTN_TOOL_FINGER, 1),
        (EV_KEY, BTN_TOUCH, 1),
        SYN,
    ];
    (Device::Tablet, events, 50)
}

fn lifted() -> Planned {
    let events = vec![(EV_KEY, BTN_TOUCH, 0), (EV_KEY, BTN_TOOL_FINGER, 0), SYN];
    (Device::Tablet, events, 50)
}

fn button(code: u16, value: i32, then: u64) -> (Device, Vec<(u16, u16, i32)>, u64) {
    (Device::Tablet, vec![(EV_KEY, code, value), SYN], then)
}

#[test]
fn a_pixel_is_its_share_of_the_tablet_s_axis() {
    for (pixel, device) in [
        ((0, 0), (0, 0)),
        ((22, 12), (375, 364)),
        ((960, 540), (16_392, 16_398)),
        ((1_919, 1_079), (32_767, 32_767)),
    ] {
        let action = PointerAction::Move {
            at: at(pixel.0, pixel.1),
        };
        assert_eq!(steps(action), [touched(device.0, device.1), lifted()]);
    }
}

#[test]
fn every_action_touches_its_point_and_lifts_the_finger() {
    let tap = |button| PointerAction::Tap {
        at: at(1_919, 1_079),
        button,
    };
    for (named, code) in [
        (PointerButton::Left, 0x110),
        (PointerButton::Right, 0x111),
        (PointerButton::Middle, 0x112),
    ] {
        assert_eq!(
            steps(tap(named)),
            [
                touched(32_767, 32_767),
                button(code, 1, 80),
                button(code, 0, 50),
                lifted(),
            ]
        );
    }
    let wheel = steps(PointerAction::Wheel {
        at: at(0, 0),
        notches: -2,
    });
    let turned = (Device::Mouse, vec![(EV_REL, REL_WHEEL, -2), SYN], 50);
    assert_eq!(wheel, [touched(0, 0), lifted(), turned]);
}

#[test]
fn a_drag_goes_there_in_steps_with_the_button_down() {
    let drag = steps(PointerAction::Drag {
        from: at(1_900, 10),
        to: at(1_880, 1_010),
    });
    assert_eq!(drag.len(), 24);
    assert_eq!(drag[1], button(BTN_LEFT, 1, 50));
    assert_eq!(drag[22], button(BTN_LEFT, 0, 50));
    assert_eq!(drag[23], lifted());
    let place = |step: usize| {
        let (device, events, then) = &drag[step];
        assert_eq!((*device, events.len(), *then), (Device::Tablet, 3, 10));
        (events[0].2, events[1].2)
    };
    // One pixel to the left and fifty down each time, and the last of them is the end.
    assert_eq!(place(2), (axis(1_899, 1_920), axis(60, 1_080)));
    assert_eq!(place(11), (axis(1_890, 1_920), axis(510, 1_080)));
    assert_eq!(place(21), (axis(1_880, 1_920), axis(1_010, 1_080)));
}

#[test]
fn a_request_with_one_point_outside_the_display_does_nothing() {
    let inside = at(5, 5);
    for bad in [at(1_920, 0), at(0, 1_080)] {
        for action in [
            PointerAction::Move { at: bad },
            PointerAction::Tap {
                at: bad,
                button: PointerButton::Left,
            },
            PointerAction::Drag {
                from: bad,
                to: inside,
            },
            PointerAction::Drag {
                from: inside,
                to: bad,
            },
            PointerAction::Wheel {
                at: bad,
                notches: 1,
            },
        ] {
            let request = PointerRequest {
                actions: vec![PointerAction::Move { at: inside }, action],
            };
            let error = plan(&request).unwrap_err();
            assert!(error.contains("outside the 1920x1080 display"), "{error}");
        }
    }
}

fn paths(dir: &Path) -> DesktopPaths {
    DesktopPaths {
        framebuffer: dir.join("framebuffer"),
        tablet: dir.join("tablet.sock"),
        mouse: dir.join("mouse.sock"),
    }
}

fn bind(path: &Path) -> UnixDatagram {
    let socket = UnixDatagram::bind(path).unwrap();
    socket.set_nonblocking(true).unwrap();
    socket
}

fn taken(socket: &UnixDatagram) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    let mut datagram = [0u8; 256];
    while let Ok(count) = socket.recv(&mut datagram) {
        all.push(datagram[..count].to_vec());
    }
    all
}

fn plan_of_one(action: PointerAction) -> Vec<Step> {
    plan(&PointerRequest {
        actions: vec![action],
    })
    .unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_plan_reaches_both_devices_and_a_missing_one_is_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let wheel = plan_of_one(PointerAction::Wheel {
        at: at(1, 1),
        notches: 1,
    });
    let run = CancellationToken::new();
    let outcome = send_plan(&wheel, &paths, &run).await;
    assert_eq!(outcome, Err(Stopped::NoDevice));
    let tablet = bind(&paths.tablet);
    // Two steps went out before the mouse was missing: the request is not one to repeat.
    let outcome = send_plan(&wheel, &paths, &run).await;
    assert_eq!(outcome, Err(Stopped::Midway(2)));
    assert_eq!(taken(&tablet).len(), 3, "a touch, a lift and the release");
    let mouse = bind(&paths.mouse);
    send_plan(&wheel, &paths, &run).await.unwrap();
    assert_eq!(taken(&tablet).len(), 2);
    let turned = InputEvent::new(EV_REL, REL_WHEEL, 1).to_bytes();
    assert_eq!(taken(&mouse), [[turned.to_vec(), vec![0; 8]].concat()]);
    // The VMM is gone and its socket's file is not.
    drop(tablet);
    let outcome = send_plan(&wheel, &paths, &run).await;
    assert_eq!(outcome, Err(Stopped::Gone));
}

/// Fills the socket at `path` until it takes no more, and answers how many datagrams it holds.
/// One sender may run out of its own buffer before that, so a fresh one has the last word.
fn fill(path: &Path) -> usize {
    let mut count = 0;
    loop {
        let socket = sender().unwrap();
        let before = count;
        while socket.send_to(&[0; 8], path).is_ok() {
            count += 1;
        }
        if count == before {
            return count;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_guest_that_takes_no_events_refuses_at_once_and_holds_no_button() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let tablet = bind(&paths.tablet);
    let drag = plan_of_one(PointerAction::Drag {
        from: at(1, 1),
        to: at(500, 500),
    });
    let run = CancellationToken::new();
    let held = fill(&paths.tablet);
    let outcome = send_plan(&drag, &paths, &run).await;
    assert_eq!(outcome, Err(Stopped::Full));
    // Room for a touch and a press, and no more: the drag stops with its button down.
    let mut datagram = [0u8; 256];
    for _ in 0..2 {
        tablet.recv(&mut datagram).unwrap();
    }
    let outcome = send_plan(&drag, &paths, &run).await;
    assert!(matches!(outcome, Err(Stopped::Midway(1..))), "{outcome:?}");
    assert!(held > 2);
    drop(taken(&tablet));
    // The guest takes events again a moment later, and finds the button released.
    fill(&paths.tablet);
    tablet.recv(&mut datagram).unwrap();
    let reader = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let events = taken(&tablet);
        tokio::time::sleep(Duration::from_millis(300)).await;
        (tablet.recv(&mut datagram).unwrap(), events.len(), tablet)
    });
    let outcome = send_plan(&drag, &paths, &run).await;
    assert_eq!(outcome, Err(Stopped::Midway(1)));
    let (released, before, tablet) = reader.await.unwrap();
    let release: Vec<u8> = release()
        .events
        .iter()
        .flat_map(|event| event.to_bytes())
        .collect();
    assert_eq!(released, release.len());
    assert!(before > 1);
    // A run that ends stops the plan, and lets go too.
    run.cancel();
    let outcome = send_plan(&drag, &paths, &run).await;
    assert_eq!(outcome, Err(Stopped::Midway(1)));
    let sent = taken(&tablet);
    assert_eq!(sent.last(), Some(&release));
}
