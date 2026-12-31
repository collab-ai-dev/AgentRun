use super::*;

fn answer(output: &str, exit_code: i64) -> String {
    json!({"success": true, "data": {"output": output, "exit_code": exit_code}}).to_string()
}

#[test]
fn the_shells_computed_line_is_found_beside_an_echo_and_control_sequences() {
    for body in [
        answer("42\n", 0),
        answer("echo $((6 * 7))\r\n42\r\n", 0),
        answer("\u{1b}[?2004l\u{1b}[0m42\u{1b}[K\r\n", 0),
        answer("\u{1b}]0;user@guest: ~\u{7}42\r\n", 0),
        answer("\u{1b}]0;user@guest: ~\u{1b}\\42\r\n", 0),
        answer("\u{1b}]0;user@guest: ~\u{9c}42\r\n", 0),
        json!({"data": {"stdout": "42\n", "status": "completed"}}).to_string(),
    ] {
        assert_eq!(shell_answered(body.as_bytes()), Ok(()), "{body:?}");
    }
}

#[test]
fn an_answer_without_the_computed_line_is_no_answer() {
    for body in [
        answer("echo $((6 * 7))\r\n", 0),
        answer("420\n", 0),
        answer("\u{1b}]0;42\r\n", 0),
        answer("42\n", 1),
        json!({"success": false, "data": {"output": "42\n", "exit_code": 0}}).to_string(),
        "42\n".to_owned(),
    ] {
        assert!(shell_answered(body.as_bytes()).is_err(), "{body:?}");
    }
}

#[test]
fn a_call_is_bounded_by_what_is_left_of_its_step() {
    let now = Instant::now();
    for (left, bound) in [
        (Duration::from_secs(300), CALL),
        (Duration::from_secs(2), Duration::from_secs(2)),
        (Duration::ZERO, Duration::from_millis(1)),
    ] {
        assert_eq!(call_bound(now + left, now), bound);
    }
}

#[test]
fn failures_that_differ_in_numbers_and_identities_are_one_class() {
    let mut classes = std::collections::BTreeSet::new();
    for n in 0..500u64 {
        classes.insert(folded(&format!("port 8080: connection {n} was reset")));
        classes.insert(folded(&format!("sandbox {:016x}-{n} is gone", n * 7_919)));
    }
    assert_eq!(
        classes.into_iter().collect::<Vec<_>>(),
        ["port N: connection N was reset", "sandbox X-N is gone"]
    );
    assert_eq!(folded(&"é".repeat(500)).chars().count(), CLASS_MOST);
}

#[test]
fn a_kit_names_its_ports_and_its_templates() {
    let text = json!({
        "gateway_port": 8080, "business_port": 9900,
        "templates": [{"name": "app-1", "id": 17}, {"name": "app-2", "id": "b"}]
    })
    .to_string();
    let kit = Kit::parse(Path::new("/kit"), &text).unwrap();
    assert_eq!((kit.gateway_port, kit.business_port), (8080, 9900));
    assert_eq!(kit.templates[0].id, "17");
    assert_eq!(kit.templates[1].name, "app-2");
    for bad in [
        r#"{"gateway_port": 8080, "business_port": 9900, "templates": []}"#,
        r#"{"gateway_port": 8080, "templates": [{"name": "a", "id": "b"}]}"#,
        "[]",
    ] {
        assert!(Kit::parse(Path::new("/kit"), bad).is_err(), "{bad}");
    }
}

#[test]
fn a_guests_facts_and_its_mark_are_whole_or_none() {
    let facts = parse_facts("2\n4030464\n1798000000\n").unwrap();
    assert_eq!((facts.cpus, facts.mem_kib), (2, 4_030_464));
    assert_eq!(parse_facts("2\n4030464\n"), None);
    assert_eq!(parse_mark("a\n"), Some("a".to_owned()));
    assert_eq!(parse_mark("a\nb\n"), None);
}
