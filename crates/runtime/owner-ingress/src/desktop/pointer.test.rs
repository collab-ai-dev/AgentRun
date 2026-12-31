#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use parking_lot::Mutex;

use super::*;

const SYN: (u16, u16, i32) = (EV_SYN, SYN_REPORT, 0);

/// A datagram's events and the wait after it in milliseconds.
type Planned = (Vec<(u16, u16, i32)>, u64);

fn at(x: u16, y: u16) -> ScreenPoint {
    ScreenPoint { x, y }
}

fn planned(step: &Step) -> Planned {
    let Step::Tablet { events, then } = step else {
        panic!("a turn of the wheel");
    };
    let events = events.iter().map(|e| (e.kind, e.code, e.value));
    (events.collect(), u64::try_from(then.as_millis()).unwrap())
}

fn steps(action: PointerAction) -> Vec<Planned> {
    plan_of_one(action).iter().map(planned).collect()
}

fn tap(button: PointerButton, hold_ms: Option<u16>) -> PointerAction {
    PointerAction::Tap {
        at: at(1_919, 1_079),
        button,
        hold_ms,
    }
}

fn drag(from: ScreenPoint, to: ScreenPoint, duration_ms: Option<u16>) -> PointerAction {
    PointerAction::Drag {
        from,
        to,
        duration_ms,
    }
}

fn wheel(at: ScreenPoint, notches: i8, notches_right: i8) -> PointerAction {
    PointerAction::Wheel {
        at,
        notches,
        notches_right,
    }
}

fn touched(x: i32, y: i32) -> Planned {
    let events = vec![
        (EV_ABS, ABS_X, x),
        (EV_ABS, ABS_Y, y),
        (EV_KEY, BTN_TOOL_FINGER, 1),
        (EV_KEY, BTN_TOUCH, 1),
        SYN,
    ];
    (events, 50)
}

fn lifted() -> Planned {
    let events = vec![(EV_KEY, BTN_TOUCH, 0), (EV_KEY, BTN_TOOL_FINGER, 0), SYN];
    (events, 50)
}

fn button(code: u16, value: i32, then: u64) -> Planned {
    (vec![(EV_KEY, code, value), SYN], then)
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
    for (named, code) in [
        (PointerButton::Left, 0x110),
        (PointerButton::Right, 0x111),
        (PointerButton::Middle, 0x112),
    ] {
        assert_eq!(
            steps(tap(named, None)),
            [
                touched(32_767, 32_767),
                button(code, 1, 80),
                button(code, 0, 50),
                lifted(),
            ]
        );
    }
    // A tap that asks to be held is; one shorter than a tap is a tap.
    for (asked, held) in [(700, 700), (10, 80)] {
        let long = steps(tap(PointerButton::Left, Some(asked)));
        assert_eq!(long[1], button(BTN_LEFT, 1, held));
    }
    // The wheel turns where the pointer was placed, with no finger on it.
    let turned = plan_of_one(wheel(at(0, 0), -2, 1));
    assert_eq!(planned(&turned[0]), touched(0, 0));
    assert_eq!(planned(&turned[1]), lifted());
    let turn = Step::Turn {
        up: -100,
        right: 50,
    };
    assert_eq!(turned[2..], [turn]);
}

#[test]
fn a_drag_goes_there_in_steps_with_the_button_down() {
    let (from, to) = (at(1_900, 10), at(1_880, 1_010));
    let dragged = steps(drag(from, to, None));
    assert_eq!(dragged.len(), 24);
    assert_eq!(dragged[1], button(BTN_LEFT, 1, 50));
    assert_eq!(dragged[22], button(BTN_LEFT, 0, 50));
    assert_eq!(dragged[23], lifted());
    let place = |step: usize| {
        let (events, then) = &dragged[step];
        assert_eq!((events.len(), *then), (3, 10));
        (events[0].2, events[1].2)
    };
    // One pixel to the left and fifty down each time, and the last of them is the end.
    assert_eq!(place(2), (axis(1_899, 1_920), axis(60, 1_080)));
    assert_eq!(place(11), (axis(1_890, 1_920), axis(510, 1_080)));
    assert_eq!(place(21), (axis(1_880, 1_920), axis(1_010, 1_080)));
    // It takes as long as it is asked to, in no more points than a guest takes well.
    for (asked, points, pause) in [(50, 5, 10), (2_000, 200, 10), (10_000, 200, 50)] {
        let dragged = steps(drag(from, to, Some(asked)));
        assert_eq!(dragged.len(), points + 4, "{asked} ms");
        assert!(dragged[2..points + 2].iter().all(|step| step.1 == pause));
        let end = &dragged[points + 1].0;
        assert_eq!(
            (end[0].2, end[1].2),
            (axis(1_880, 1_920), axis(1_010, 1_080))
        );
    }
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
                hold_ms: None,
            },
            drag(bad, inside, None),
            drag(inside, bad, None),
            wheel(bad, 1, 0),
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

/// A wheel that notes its turns, and answers as it is told: well, once it has no other answer.
#[derive(Default)]
struct Turns {
    seen: Mutex<Vec<(i32, i32)>>,
    answers: Mutex<Vec<Stopped>>,
}

impl Turns {
    fn failing(answers: impl IntoIterator<Item = Stopped>) -> Self {
        Turns {
            answers: Mutex::new(answers.into_iter().collect()),
            ..Turns::default()
        }
    }
}

impl Wheel for Turns {
    async fn turn(&self, up: i32, right: i32) -> Result<(), Stopped> {
        self.seen.lock().push((up, right));
        self.answers.lock().pop().map_or(Ok(()), Err)
    }
}

#[tokio::test(start_paused = true)]
async fn a_wheel_turns_once_the_pointer_is_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let plan = plan_of_one(wheel(at(1, 1), 1, -2));
    let run = CancellationToken::new();
    let turns = Turns::default();
    let outcome = send_plan(&plan, &paths, &run, &turns).await;
    assert_eq!(outcome, Err(Stopped::NoDevice));
    assert!(turns.seen.lock().is_empty());
    let tablet = bind(&paths.tablet);
    send_plan(&plan, &paths, &run, &turns).await.unwrap();
    assert_eq!(*turns.seen.lock(), [(50, -100)]);
    assert_eq!(taken(&tablet).len(), 2);
    // The VMM is gone and its socket's file is not.
    drop(tablet);
    let outcome = send_plan(&plan, &paths, &run, &turns).await;
    assert_eq!(outcome, Err(Stopped::Gone));
}

#[tokio::test(start_paused = true)]
async fn what_only_moved_the_pointer_may_be_asked_again_and_what_acted_may_not() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let tablet = bind(&paths.tablet);
    let run = CancellationToken::new();
    let not_now = || Stopped::NotNow("the guest is busy".to_owned());
    let turn = || wheel(at(1, 1), 1, 0);
    let press = tap(PointerButton::Left, None);
    for (actions, answers, expected) in [
        (vec![turn()], vec![not_now()], not_now()),
        (vec![turn()], vec![Stopped::Midway], Stopped::Midway),
        // A click came before: the same request again would click twice.
        (vec![press, turn()], vec![not_now()], Stopped::Midway),
    ] {
        let plan = plan(&PointerRequest { actions }).unwrap();
        let outcome = send_plan(&plan, &paths, &run, &Turns::failing(answers)).await;
        assert_eq!(outcome, Err(expected));
        let sent = taken(&tablet);
        let release: Vec<u8> = release().iter().flat_map(|e| e.to_bytes()).collect();
        assert_eq!(sent.last(), Some(&release), "nothing stays down");
    }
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
    let drag = plan_of_one(drag(at(1, 1), at(500, 500), None));
    let (run, wheel) = (CancellationToken::new(), Turns::default());
    let held = fill(&paths.tablet);
    let outcome = send_plan(&drag, &paths, &run, &wheel).await;
    assert_eq!(outcome, Err(Stopped::Full));
    // Room for a touch, and no more: nothing was pressed, and the request may come again.
    let mut datagram = [0u8; 256];
    tablet.recv(&mut datagram).unwrap();
    let outcome = send_plan(&drag, &paths, &run, &wheel).await;
    assert_eq!(outcome, Err(Stopped::Full));
    drop(taken(&tablet));
    fill(&paths.tablet);
    // Room for a touch and a press, and no more: the drag stops with its button down.
    for _ in 0..2 {
        tablet.recv(&mut datagram).unwrap();
    }
    let outcome = send_plan(&drag, &paths, &run, &wheel).await;
    assert_eq!(outcome, Err(Stopped::Midway));
    assert!(held > 2);
    drop(taken(&tablet));
    // The guest takes events again a moment later, and finds the button released.
    fill(&paths.tablet);
    for _ in 0..2 {
        tablet.recv(&mut datagram).unwrap();
    }
    let reader = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        let events = taken(&tablet);
        tokio::time::sleep(Duration::from_millis(300)).await;
        (tablet.recv(&mut datagram).unwrap(), events.len(), tablet)
    });
    let outcome = send_plan(&drag, &paths, &run, &wheel).await;
    assert_eq!(outcome, Err(Stopped::Midway));
    let (released, before, tablet) = reader.await.unwrap();
    let release: Vec<u8> = release().iter().flat_map(|e| e.to_bytes()).collect();
    assert_eq!(released, release.len());
    assert!(before > 1);
    // A run that ends stops the plan before it pressed anything, and the finger is lifted.
    run.cancel();
    let outcome = send_plan(&drag, &paths, &run, &wheel).await;
    assert_eq!(outcome, Err(Stopped::Gone));
    let sent = taken(&tablet);
    assert_eq!(sent.last(), Some(&release));
}
