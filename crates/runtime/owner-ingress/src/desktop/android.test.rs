#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_guest_wire::boot::AGENT_PATH;

use super::*;

fn asked(actions: &str) -> Result<Touches, String> {
    let body = format!(r#"{{"actions":[{actions}]}}"#);
    touches(&PointerRequest::decode(body.as_bytes()).unwrap())
}

#[test]
fn a_request_is_one_line_whose_pauses_are_the_guest_s() {
    let at = r#""at":{"x":10,"y":1279}"#;
    let line = |actions: &str| asked(actions).unwrap().line;
    let tap = format!(r#"{{"kind":"tap",{at},"button":"left"}}"#);
    assert_eq!(line(&tap), "cmd input tap 10 1279");
    let hold = format!(r#"{{"kind":"tap",{at},"button":"left","hold_ms":700}}"#);
    assert_eq!(line(&hold), "cmd input swipe 10 1279 10 1279 700");
    let drag = r#"{"kind":"drag","from":{"x":1,"y":2},"to":{"x":3,"y":4}}"#;
    assert_eq!(line(drag), "cmd input swipe 1 2 3 4 200");
    let slow = r#"{"kind":"drag","from":{"x":1,"y":2},"to":{"x":3,"y":4},"duration_ms":1500}"#;
    let wheel = format!(r#"{{"kind":"wheel",{at},"notches":-3,"notches_right":2}}"#);
    assert_eq!(
        line(&wheel),
        "cmd input mouse scroll 10 1279 --axis VSCROLL,-3 --axis HSCROLL,2"
    );
    let all = asked(&[hold, slow.to_owned(), tap].join(",")).unwrap();
    assert_eq!(
        all.line,
        "cmd input swipe 10 1279 10 1279 700 && sleep 0.05 && cmd input swipe 1 2 3 4 1500 \
         && sleep 0.05 && cmd input tap 10 1279"
    );
    // What the request asks to take is not taken from its bound.
    assert_eq!(all.within, TOUCH_TIMEOUT + Duration::from_millis(2_200));
    let program = all.program();
    assert!(program.is_told_by_arguments);
    assert_eq!(
        program.argv,
        [
            AGENT_PATH,
            "--android-exec",
            "--",
            "/system/bin/sh",
            "-c",
            all.line.as_str()
        ]
    );
}

#[test]
fn what_a_touch_screen_does_not_do_is_refused_before_any_of_it() {
    let good = r#"{"kind":"tap","at":{"x":1,"y":1},"button":"left"}"#;
    for (bad, says) in [
        (r#"{"kind":"move","at":{"x":1,"y":1}}"#, "no pointer"),
        (
            r#"{"kind":"tap","at":{"x":1,"y":1},"button":"right"}"#,
            "one button",
        ),
        (
            r#"{"kind":"tap","at":{"x":1,"y":1280},"button":"left"}"#,
            "outside an Android display",
        ),
        (
            r#"{"kind":"drag","from":{"x":1,"y":1},"to":{"x":1280,"y":1}}"#,
            "outside an Android display",
        ),
        (
            r#"{"kind":"wheel","at":{"x":1280,"y":1},"notches":1}"#,
            "outside an Android display",
        ),
    ] {
        let why = asked(&format!("{good},{bad}")).unwrap_err();
        assert!(why.contains(says), "{bad}: {why}");
    }
}

fn written(header: [u32; 4], pixels: usize) -> Ended {
    let mut output: Vec<u8> = header.iter().flat_map(|word| word.to_le_bytes()).collect();
    output.extend((0..pixels).map(|byte| byte as u8));
    Ended {
        status: 0,
        output,
        reason: String::new(),
    }
}

#[test]
fn a_picture_is_taken_only_at_the_size_that_it_says() {
    for format in FORMATS {
        let pixels = picture(written([2, 3, format, 1], 24)).unwrap();
        assert_eq!((pixels.width, pixels.height), (2, 3));
        assert_eq!(pixels.order, Order::Rgbx);
        assert_eq!(pixels.data, (0..24).collect::<Vec<u8>>());
    }
    for (header, bytes) in [
        ([2, 3, 1, 1], 23),
        ([2, 3, 1, 1], 25),
        ([0, 3, 1, 1], 0),
        ([2, 0, 1, 1], 0),
        ([2_049, 1, 1, 1], 8_196),
        ([1, 2_049, 1, 1], 8_196),
        ([u32::MAX, u32::MAX, 1, 1], 4),
        // Sixteen bits a pixel.
        ([2, 3, 4, 1], 12),
    ] {
        let refused = picture(written(header, bytes));
        assert!(refused.is_err(), "{header:?} with {bytes} bytes");
    }
    let mut short = written([2, 3, 1, 1], 0);
    short.output.truncate(11);
    assert!(picture(short).unwrap_err().contains("no header"));
    let mut failed = written([2, 3, 1, 1], 24);
    failed.status = 1;
    failed.reason = "no display".to_owned();
    let why = picture(failed).unwrap_err();
    assert_eq!(why, "Android's screencap ended with status 1: no display");
}

#[test]
fn only_a_touch_that_never_began_may_be_sent_again() {
    let ended = |status| {
        let mut ended = written([0; 4], 0);
        ended.status = status;
        touched(Ok(ended))
    };
    assert_eq!(ended(0), Ok(()));
    assert_eq!(ended(NOT_ENTERED), Err(Stopped::NotNow(String::new())));
    // The first touch of the line may have been taken.
    assert_eq!(ended(1), Err(Stopped::Midway));
    let why = || "why".to_owned();
    for (failed, stopped) in [
        (Failed::NotNow(why()), Stopped::NotNow(why())),
        (Failed::Missing(why()), Stopped::Never(why())),
        (Failed::Unknown(why()), Stopped::Midway),
    ] {
        assert_eq!(touched(Err(failed)), Err(stopped));
    }
}
