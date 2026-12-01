use std::collections::HashMap;
use std::io;

use parking_lot::Mutex;

use super::*;

fn lookup(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let vars: HashMap<String, OsString> = vars
        .iter()
        .map(|(name, value)| ((*name).to_owned(), OsString::from(*value)))
        .collect();
    move |name| vars.get(name).cloned()
}

/// A writer whose lines the test reads back.
#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

impl Capture {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().clone()).unwrap()
    }
}

struct CaptureLine(Arc<Mutex<Vec<u8>>>);

impl io::Write for CaptureLine {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Capture {
    type Writer = CaptureLine;

    fn make_writer(&'a self) -> Self::Writer {
        CaptureLine(Arc::clone(&self.0))
    }
}

#[test]
fn the_defaults_hold_where_nothing_is_named() {
    let style = LogStyle::from_lookup(lookup(&[]), false).unwrap();
    assert_eq!(
        style,
        LogStyle {
            filter: "agentrun=info,warn".to_owned(),
            filter_variable: None,
            format: LogFormat::Compact,
            ansi: false,
            location: false,
            target: true,
            threads: false,
        }
    );
    assert!(LogStyle::from_lookup(lookup(&[]), true).unwrap().ansi);
}

#[test]
fn rust_log_comes_before_agentrun_log() {
    let style = LogStyle::from_lookup(
        lookup(&[("RUST_LOG", "debug"), ("AGENTRUN_LOG", "trace")]),
        false,
    )
    .unwrap();
    assert_eq!(style.filter, "debug");
    assert_eq!(style.filter_variable, Some("RUST_LOG"));
    let style =
        LogStyle::from_lookup(lookup(&[("AGENTRUN_LOG", "agentrun=trace")]), false).unwrap();
    assert_eq!(style.filter, "agentrun=trace");
    assert_eq!(style.filter_variable, Some("AGENTRUN_LOG"));
}

#[test]
fn an_empty_or_invalid_filter_named_explicitly_fails() {
    let empty = LogStyle::from_lookup(lookup(&[("RUST_LOG", "  ")]), false).unwrap_err();
    assert!(matches!(
        empty,
        Error::EmptyFilter {
            variable: "RUST_LOG",
            ..
        }
    ));
    let invalid =
        LogStyle::from_lookup(lookup(&[("AGENTRUN_LOG", "agentrun=loudest")]), false).unwrap_err();
    assert!(
        matches!(
            invalid,
            Error::InvalidFilter {
                variable: "AGENTRUN_LOG",
                ..
            }
        ),
        "{invalid:?}"
    );
    // An empty RUST_LOG is still the one named: it does not fall through to AGENTRUN_LOG.
    assert!(
        LogStyle::from_lookup(lookup(&[("RUST_LOG", ""), ("AGENTRUN_LOG", "info")]), false)
            .is_err()
    );
}

#[test]
fn switches_take_only_their_words() {
    for (word, on) in [
        ("1", true),
        ("true", true),
        ("yes", true),
        ("on", true),
        ("0", false),
        ("false", false),
        ("no", false),
        ("off", false),
    ] {
        let style = LogStyle::from_lookup(
            lookup(&[
                ("AGENTRUN_LOG_LOCATION", word),
                ("AGENTRUN_LOG_TARGET", word),
                ("AGENTRUN_LOG_THREADS", word),
                ("AGENTRUN_LOG_ANSI", word),
            ]),
            !on,
        )
        .unwrap();
        assert_eq!(
            (style.location, style.target, style.threads, style.ansi),
            (on, on, on, on)
        );
    }
    let error =
        LogStyle::from_lookup(lookup(&[("AGENTRUN_LOG_THREADS", "maybe")]), false).unwrap_err();
    assert!(
        matches!(&error, Error::InvalidSwitch { variable: "AGENTRUN_LOG_THREADS", value, .. } if value == "maybe")
    );
    assert!(LogStyle::from_lookup(lookup(&[("AGENTRUN_LOG_TARGET", "TRUE")]), false).is_err());
}

#[test]
fn the_format_is_one_of_three_and_json_has_no_colours() {
    let json = LogStyle::from_lookup(
        lookup(&[("AGENTRUN_LOG_FORMAT", "json"), ("AGENTRUN_LOG_ANSI", "on")]),
        true,
    )
    .unwrap();
    assert_eq!(json.format, LogFormat::Json);
    assert!(!json.ansi);
    let pretty =
        LogStyle::from_lookup(lookup(&[("AGENTRUN_LOG_FORMAT", "pretty")]), false).unwrap();
    assert_eq!(pretty.format, LogFormat::Pretty);
    let error =
        LogStyle::from_lookup(lookup(&[("AGENTRUN_LOG_FORMAT", "xml")]), false).unwrap_err();
    assert!(matches!(error, Error::InvalidFormat { .. }));
    assert_eq!(LogFormat::Json.to_string(), "json");
}

#[cfg(unix)]
#[test]
fn a_variable_that_is_not_unicode_fails() {
    use std::os::unix::ffi::OsStringExt;
    let lookup = |name: &str| (name == "RUST_LOG").then(|| OsString::from_vec(vec![0xff]));
    let error = LogStyle::from_lookup(lookup, false).unwrap_err();
    assert!(matches!(
        error,
        Error::NotUnicode {
            variable: "RUST_LOG",
            ..
        }
    ));
}

#[test]
fn a_compact_line_names_the_time_process_level_target_and_message() {
    let style = LogStyle::from_lookup(lookup(&[("RUST_LOG", "info")]), false).unwrap();
    let capture = Capture::default();
    let subscriber = style.subscriber("control", capture.clone()).unwrap();
    tracing::subscriber::with_default(subscriber, || {
        let span = tracing::info_span!("request", request_id = "0193a1b2c3d4e5f60718293a4b5c6d7e");
        let _entered = span.enter();
        tracing::info!(sandbox_id = "sbx", "sandbox created");
        tracing::debug!("not at this level");
    });
    let text = capture.text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1, "{text}");
    let line = lines[0];
    let (time, rest) = line.split_once(' ').unwrap();
    assert!(time.ends_with('Z') && time.contains('T'), "{line}");
    assert!(rest.starts_with("control "), "{line}");
    assert!(line.contains("INFO"), "{line}");
    assert!(line.contains("sandbox created"), "{line}");
    assert!(line.contains("request_id"), "{line}");
    assert!(line.contains("sandbox_id"), "{line}");
    assert!(
        line.contains("agentrun_telemetry::log::tests"),
        "the target is on by default: {line}"
    );
    assert!(!line.contains('\u{1b}'), "no colours: {line}");
}

#[test]
fn a_json_line_is_one_object_with_the_process_first() {
    let style = LogStyle::from_lookup(
        lookup(&[("RUST_LOG", "info"), ("AGENTRUN_LOG_FORMAT", "json")]),
        true,
    )
    .unwrap();
    let capture = Capture::default();
    let subscriber = style.subscriber("remote \"one\"", capture.clone()).unwrap();
    tracing::subscriber::with_default(subscriber, || {
        let span = tracing::info_span!("request", request_id = "abc");
        let _entered = span.enter();
        tracing::warn!(attempt = 2, "fill failed");
    });
    let text = capture.text();
    let line = text.lines().next().unwrap();
    assert!(
        line.starts_with("{\"process\":\"remote \\\"one\\\"\","),
        "{line}"
    );
    assert!(line.contains("\"level\":\"WARN\""), "{line}");
    assert!(line.contains("\"message\":\"fill failed\""), "{line}");
    assert!(line.contains("\"attempt\":2"), "{line}");
    assert!(line.contains("\"request_id\":\"abc\""), "{line}");
    assert!(line.contains("\"timestamp\""), "{line}");
    assert!(line.ends_with('}'), "{line}");
    assert!(!line.contains('\u{1b}'), "{line}");
}

#[test]
fn the_switches_shape_the_line() {
    let style = LogStyle::from_lookup(
        lookup(&[
            ("RUST_LOG", "info"),
            ("AGENTRUN_LOG_TARGET", "off"),
            ("AGENTRUN_LOG_LOCATION", "on"),
            ("AGENTRUN_LOG_THREADS", "on"),
        ]),
        false,
    )
    .unwrap();
    let capture = Capture::default();
    let subscriber = style.subscriber("net", capture.clone()).unwrap();
    tracing::subscriber::with_default(subscriber, || tracing::info!("shaped"));
    let text = capture.text();
    assert!(!text.contains("agentrun_telemetry::"), "no target: {text}");
    assert!(text.contains("log.test.rs"), "the location: {text}");
    assert!(
        text.contains("the_switches_shape_the_line"),
        "the thread's name: {text}"
    );
    let pretty = LogStyle::from_lookup(
        lookup(&[("RUST_LOG", "info"), ("AGENTRUN_LOG_FORMAT", "pretty")]),
        false,
    )
    .unwrap();
    let capture = Capture::default();
    let subscriber = pretty.subscriber("net", capture.clone()).unwrap();
    tracing::subscriber::with_default(subscriber, || tracing::info!("pretty line"));
    let text = capture.text();
    assert!(
        text.contains("pretty line") && text.contains(" net"),
        "{text}"
    );
}

#[test]
fn json_strings_escape_control_characters() {
    let mut out = String::new();
    push_json_string(&mut out, "a\"b\\c\nd\u{1}");
    assert_eq!(out, "\"a\\\"b\\\\c\\nd\\u0001\"");
}
