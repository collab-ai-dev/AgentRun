use std::sync::Arc;

use parking_lot::Mutex;

use super::*;

#[derive(Debug, Default, Clone)]
struct Lines(Arc<Mutex<Vec<u8>>>, Arc<Mutex<Vec<Result<usize, i32>>>>);

impl Out for Lines {
    fn write(&self, buf: &[u8]) -> Result<usize, i32> {
        let scripted = {
            let mut s = self.1.lock();
            if s.is_empty() {
                None
            } else {
                Some(s.remove(0))
            }
        };
        let n = match scripted {
            Some(Ok(n)) => n.min(buf.len()),
            Some(Err(e)) => return Err(e),
            None => buf.len(),
        };
        self.0.lock().extend_from_slice(&buf[..n]);
        Ok(n)
    }
}

impl Lines {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().clone()).unwrap()
    }
}

fn fixed() -> (i64, u32) {
    (1_700_000_000, 123_456)
}

#[test]
fn a_json_record_is_one_line_in_field_order() {
    let out = Lines::default();
    let log = Log::new(
        Some(Box::new(out.clone())),
        Box::new(Lines::default()),
        fixed,
    );
    log.write(
        Level::Info,
        Limit::None,
        "start",
        &[
            ("version", Value::Str("0.1.0")),
            ("revision", Value::Uint(30)),
            ("descriptor_room", Value::Int(1024)),
        ],
    );
    assert_eq!(
        out.text(),
        "{\"time\":\"2023-11-14T22:13:20.123456Z\",\"level\":\"info\",\"event\":\"start\",\
         \"version\":\"0.1.0\",\"revision\":30,\"descriptor_room\":1024}\n"
    );
}

#[test]
fn strings_are_escaped_and_cut_and_the_first_field_that_does_not_fit_ends_the_list() {
    let mut buf = [0u8; LINE];
    let n = json_line(
        &mut buf,
        fixed(),
        Level::Error,
        "panic",
        &[("message", Value::Str("a \"q\" \\ \n\u{1}"))],
        0,
    );
    let line = std::str::from_utf8(&buf[..n]).unwrap();
    assert!(
        line.contains(r#""message":"a \"q\" \\ \n\u0001""#),
        "{line}"
    );
    let long = "x".repeat(2000);
    let n = json_line(
        &mut buf,
        fixed(),
        Level::Error,
        "panic",
        &[("message", Value::Str(&long)), ("tid", Value::Int(5))],
        0,
    );
    let line = std::str::from_utf8(&buf[..n]).unwrap();
    assert_eq!(n, LINE);
    assert!(line.ends_with("xx\"}\n"), "a string stops at the bound");
    assert!(!line.contains("tid"));
}

#[test]
fn without_a_log_only_errors_go_out_as_text() {
    let err = Lines::default();
    let log = Log::new(None, Box::new(err.clone()), fixed);
    log.write(Level::Info, Limit::None, "start", &[]);
    log.write(Level::Warn, Limit::None, "w", &[]);
    log.write(
        Level::Error,
        Limit::None,
        "start failed",
        &[
            ("message", Value::Str("no bind of the view")),
            ("errno", Value::Int(2)),
        ],
    );
    assert_eq!(
        err.text(),
        "agentrun-sentry: start failed: no bind of the view errno=2\n"
    );
}

#[test]
fn a_record_with_no_limit_is_written_while_every_limit_is_held() {
    let out = Lines::default();
    let log = Arc::new(Log::new(
        Some(Box::new(out.clone())),
        Box::new(Lines::default()),
        fixed,
    ));
    let held = log.hold_limits();
    let (done, wait) = std::sync::mpsc::channel();
    let writer = Arc::clone(&log);
    // A record that took a limit's lock would wait for the held one for ever.
    std::thread::spawn(move || {
        writer.write(
            Level::Error,
            Limit::None,
            "fault",
            &[("tid", Value::Int(7))],
        );
        let _ = done.send(());
    });
    wait.recv_timeout(std::time::Duration::from_secs(30))
        .unwrap();
    drop(held);
    assert!(out.text().contains("\"event\":\"fault\",\"tid\":7"));
}

#[test]
fn a_bucket_holds_twenty_and_the_next_passing_record_carries_the_count() {
    let out = Lines::default();
    let log = Log::new(
        Some(Box::new(out.clone())),
        Box::new(Lines::default()),
        fixed,
    );
    let fields: Vec<(&str, Value<'_>)> = (0..9)
        .map(|i| {
            (
                ["a", "b", "c", "d", "e", "f", "g", "h", "i"][i],
                Value::Int(i as i64),
            )
        })
        .collect();
    for _ in 0..25 {
        log.write(Level::Warn, Limit::Watchdog, "thread stuck", &fields);
    }
    assert_eq!(out.text().lines().count(), 20);
    assert_eq!(log.suppressed(Limit::Watchdog), 5);
    assert_eq!(log.suppressed(Limit::Refused), 0);
    let bucket = Bucket::new();
    for _ in 0..20 {
        assert_eq!(bucket.take(10), Some(0));
    }
    assert_eq!(bucket.take(10), None);
    assert_eq!(bucket.take(10), None);
    assert_eq!(
        bucket.take(11),
        Some(2),
        "one refilled a second, carrying the count"
    );
    assert_eq!(bucket.held(), 0);
    let mut buf = [0u8; LINE];
    let n = json_line(&mut buf, fixed(), Level::Warn, "thread stuck", &fields, 3);
    let line = std::str::from_utf8(&buf[..n]).unwrap();
    assert!(line.contains("\"g\":6,\"suppressed\":3}"), "{line}");
    assert!(!line.contains("\"h\""));
}

#[test]
fn a_failed_write_counts_a_lost_line_and_a_short_write_goes_on() {
    let out = Lines::default();
    out.1.lock().extend([Ok(5), Err(4), Ok(1000)]);
    let log = Log::new(
        Some(Box::new(out.clone())),
        Box::new(Lines::default()),
        fixed,
    );
    log.write(Level::Info, Limit::None, "end", &[("code", Value::Int(0))]);
    assert!(out.text().ends_with("\"code\":0}\n"));
    assert_eq!(log.lost(), 0);
    out.1.lock().extend([Ok(0)]);
    log.write(Level::Info, Limit::None, "end", &[]);
    out.1.lock().extend([Err(32)]);
    log.write(Level::Info, Limit::None, "end", &[]);
    assert_eq!(log.lost(), 2);
}

#[test]
fn timestamps_of_known_days() {
    assert_eq!(&timestamp(0, 0), b"1970-01-01T00:00:00.000000Z");
    assert_eq!(&timestamp(951_782_400, 7), b"2000-02-29T00:00:00.000007Z");
    assert_eq!(
        &timestamp(4_102_444_799, 999_999),
        b"2099-12-31T23:59:59.999999Z"
    );
}
