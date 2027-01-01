use super::*;

#[test]
fn a_prelude_names_a_port_and_maybe_a_wait() {
    let plain = ForwardPrelude {
        port: 8080,
        wait_ms: None,
    };
    assert_eq!(plain.line(), "FORWARD 8080\n");
    assert_eq!(
        ForwardPrelude::parse(plain.line().as_bytes()).unwrap(),
        plain
    );
    let waiting = ForwardPrelude {
        port: 1,
        wait_ms: Some(60_000),
    };
    assert_eq!(waiting.line(), "FORWARD 1 60000\n");
    assert_eq!(
        ForwardPrelude::parse(waiting.line().as_bytes()).unwrap(),
        waiting
    );
    assert_eq!(
        ForwardPrelude::parse(b"FORWARD 65535 0\n").unwrap(),
        ForwardPrelude {
            port: 65535,
            wait_ms: Some(0)
        }
    );
}

#[test]
fn a_malformed_prelude_is_refused() {
    let long = format!("FORWARD 80{}\n", " ".repeat(60));
    for bad in [
        &b"FORWARD 80"[..],
        b"FORWARD 0\n",
        b"FORWARD 65536\n",
        b"FORWARD -1\n",
        b"FORWARD 80 60001\n",
        b"FORWARD 80 1 2\n",
        b"FORWARD  80\n",
        b"FORWARD 80 \n",
        b"forward 80\n",
        b"CONNECT 80\n",
        b"FORWARD \xff\n",
        long.as_bytes(),
    ] {
        assert!(
            ForwardPrelude::parse(bad).is_err(),
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn an_answer_is_ok_or_a_known_refusal() {
    assert_eq!(ForwardReply::parse(b"OK\n").unwrap(), ForwardReply::Ok);
    for refusal in ForwardRefusal::ALL {
        let reply = ForwardReply::Refused(refusal);
        assert_eq!(ForwardReply::parse(reply.line().as_bytes()).unwrap(), reply);
    }
    assert_eq!(
        ForwardReply::Refused(ForwardRefusal::GuestPortTimeout).line(),
        "ERR guest_port_timeout\n"
    );
    for bad in [&b"OK"[..], b"ok\n", b"ERR\n", b"ERR guest_port_refused"] {
        assert!(ForwardReply::parse(bad).is_err());
    }
}

#[test]
fn the_refusal_of_two_failed_dials_follows_the_order_of_the_rule() {
    use DialFailure::{Other, Refused, TimedOut, Unreachable};
    let of = ForwardRefusal::of_failed_dials;
    assert_eq!(of(Refused, TimedOut), ForwardRefusal::GuestPortTimeout);
    assert_eq!(of(Unreachable, TimedOut), ForwardRefusal::GuestPortTimeout);
    assert_eq!(
        of(Unreachable, Refused),
        ForwardRefusal::GuestPortUnreachable
    );
    assert_eq!(of(Refused, Refused), ForwardRefusal::GuestPortRefused);
    assert_eq!(of(Refused, Other), ForwardRefusal::GuestPortUnavailable);
    assert_eq!(of(Other, Other), ForwardRefusal::GuestPortUnavailable);
}

#[test]
fn a_waiting_forward_pauses_longer_the_longer_it_waited() {
    let pause = |ms| retry_pause(Duration::from_millis(ms)).as_micros();
    assert_eq!([pause(0), pause(10), pause(32)], [2_000; 3]);
    assert_eq!(pause(160), 10_000);
    assert_eq!([pause(800), pause(60_000)], [50_000; 2]);
    // The dials of a whole wait: as many as find a quick port at once, and few after.
    let (mut at, mut dials) = (Duration::ZERO, 0);
    while at < Duration::from_secs(60) {
        at += retry_pause(at);
        dials += 1;
    }
    assert!((1_100..1_300).contains(&dials), "{dials}");
}
