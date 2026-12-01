use super::*;

fn event(event: &str, data: &str, id: Option<&str>) -> SseEvent {
    SseEvent {
        event: event.to_string(),
        data: data.to_string(),
        id: id.map(str::to_string),
    }
}

#[test]
fn an_event_is_dispatched_at_a_blank_line() {
    let mut parser = SseParser::default();
    let events = parser
        .push(b"event: operation\nid: 3\ndata: {\"a\":1}\n\n")
        .unwrap();
    assert_eq!(events, vec![event("operation", "{\"a\":1}", Some("3"))]);
}

#[test]
fn bytes_split_anywhere_make_the_same_events() {
    let text =
        b"event: operation\r\nid: 4\r\ndata: x\r\n\r\n: keep-alive\n\nevent: revision_gap\n\n";
    for split in 0..text.len() {
        let mut parser = SseParser::default();
        let mut events = parser.push(&text[..split]).unwrap();
        events.extend(parser.push(&text[split..]).unwrap());
        assert_eq!(
            events,
            vec![
                event("operation", "x", Some("4")),
                event("revision_gap", "", None)
            ],
            "split at {split}"
        );
    }
}

#[test]
fn comments_and_unknown_fields_are_skipped() {
    let mut parser = SseParser::default();
    assert!(parser.push(b": keep-alive\n\n").unwrap().is_empty());
    assert!(parser.push(b"retry: 100\nother\n\n").unwrap().is_empty());
}

#[test]
fn data_lines_join_with_newlines_and_a_bare_event_is_a_message() {
    let mut parser = SseParser::default();
    let events = parser.push(b"data: one\ndata:two\ndata\n\n").unwrap();
    assert_eq!(events, vec![event("message", "one\ntwo\n", None)]);
}

#[test]
fn a_line_too_long_is_refused() {
    let mut parser = SseParser::default();
    let long = vec![b'a'; MAX_LINE_BYTES + 1];
    assert_eq!(parser.push(&long), Err(LineTooLong));
}
