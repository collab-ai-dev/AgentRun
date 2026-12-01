use super::{
    LIST_LIMIT_MAX, check_metrics_query, decode_next_token, encode_next_token, form_decode,
    metadata_pairs, parse_list_query, query_pairs,
};
use crate::wire::models::SandboxState;

/// Percent-encodes every byte but unreserved ones, as a client's quoting does.
fn quote(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// The SDK's encoding of a metadata filter: each key and value quoted, joined as a form, and the whole
/// value quoted again as a query parameter.
fn sdk_metadata(pairs: &[(&str, &str)]) -> String {
    let form: Vec<String> = pairs
        .iter()
        .map(|(k, v)| format!("{}={}", quote(&quote(k)), quote(&quote(v))))
        .collect();
    format!("metadata={}", quote(&form.join("&")))
}

#[test]
fn form_decoding_reads_plus_and_percent_in_either_case() {
    assert_eq!(form_decode("a+b%20c%2fd%2F").unwrap(), "a b c/d/");
    assert_eq!(form_decode("%E2%9C%93").unwrap(), "\u{2713}");
    assert_eq!(form_decode("plain").unwrap(), "plain");
    for bad in ["%", "%2", "%zz", "%FF", "a%C3"] {
        assert_eq!(form_decode(bad).unwrap_err().answer().status, 400, "{bad}");
    }
}

#[test]
fn the_sdk_metadata_encoding_decodes_to_its_labels() {
    let query = sdk_metadata(&[("app", "web server"), ("team", "a&b=c"), ("pct", "50%")]);
    let request = parse_list_query(Some(&query)).unwrap();
    assert_eq!(
        request.labels,
        vec![
            ("app".to_owned(), "web server".to_owned()),
            ("pct".to_owned(), "50%".to_owned()),
            ("team".to_owned(), "a&b=c".to_owned()),
        ]
    );
}

#[test]
fn metadata_pairs_split_then_decode_twice() {
    assert_eq!(
        metadata_pairs("k%2520x=c%2526d&flag").unwrap(),
        vec![
            ("k x".to_owned(), "c&d".to_owned()),
            ("flag".to_owned(), String::new()),
        ]
    );
    assert_eq!(
        metadata_pairs("x=1=2").unwrap(),
        vec![("x".to_owned(), "1=2".to_owned())]
    );
    assert!(metadata_pairs("").unwrap().is_empty());
    // An empty key, or a key holding `=` once decoded, is refused.
    // `%2B%25` decodes once to `+%`, whose second decoding finds `%` without two digits.
    for bad in ["=v", "a=1&&b=2", "a%253Db=c", "%2B%25=v"] {
        assert_eq!(
            metadata_pairs(bad).unwrap_err().answer().status,
            400,
            "{bad}"
        );
    }
}

#[test]
fn repeated_metadata_parameters_add_up_and_a_key_takes_one_value() {
    let request = parse_list_query(Some("metadata=a%3D1&metadata=b%3D2&metadata=a%3D1")).unwrap();
    assert_eq!(
        request.labels,
        vec![
            ("a".to_owned(), "1".to_owned()),
            ("b".to_owned(), "2".to_owned())
        ]
    );
    let error = parse_list_query(Some("metadata=a%3D1&metadata=a%3D2")).unwrap_err();
    assert_eq!(error.answer().status, 400);
    assert!(error.to_string().contains("two values"));
}

#[test]
fn at_most_sixteen_labels_filter() {
    let sixteen: Vec<String> = (0..16).map(|i| format!("k{i}%3Dv")).collect();
    let query = format!("metadata={}", sixteen.join("%26"));
    assert_eq!(parse_list_query(Some(&query)).unwrap().labels.len(), 16);
    let query = format!("{query}%26k16%3Dv");
    assert_eq!(
        parse_list_query(Some(&query)).unwrap_err().answer().status,
        400
    );
}

#[test]
fn states_are_repeated_or_comma_separated() {
    let request = parse_list_query(Some("state=running&state=paused")).unwrap();
    assert_eq!(
        request.states,
        vec![SandboxState::Running, SandboxState::Paused]
    );
    let request = parse_list_query(Some("state=paused%2Crunning")).unwrap();
    assert_eq!(
        request.states,
        vec![SandboxState::Paused, SandboxState::Running]
    );
    let request = parse_list_query(Some("state=running,running")).unwrap();
    assert_eq!(request.states, vec![SandboxState::Running]);
    for bad in ["state=", "state=killed", "state=Running", "state=running,"] {
        assert_eq!(
            parse_list_query(Some(bad)).unwrap_err().answer().status,
            400,
            "{bad}"
        );
    }
}

#[test]
fn the_limit_is_1_to_100_and_defaults_to_100() {
    assert_eq!(parse_list_query(None).unwrap().limit.get(), LIST_LIMIT_MAX);
    assert_eq!(parse_list_query(Some("")).unwrap().limit.get(), 100);
    assert_eq!(parse_list_query(Some("limit=1")).unwrap().limit.get(), 1);
    assert_eq!(
        parse_list_query(Some("limit=100")).unwrap().limit.get(),
        100
    );
    for bad in [
        "limit=0",
        "limit=101",
        "limit=-1",
        "limit=1.5",
        "limit=",
        "limit=+5",
        "limit=1&limit=2",
    ] {
        assert_eq!(
            parse_list_query(Some(bad)).unwrap_err().answer().status,
            400,
            "{bad}"
        );
    }
}

#[test]
fn the_next_token_is_the_native_cursor_in_base64url() {
    let token = encode_next_token("cursor/with+chars=");
    assert!(!token.contains('='));
    assert_eq!(decode_next_token(&token).unwrap(), "cursor/with+chars=");
    let request = parse_list_query(Some(&format!("nextToken={token}"))).unwrap();
    assert_eq!(request.cursor.as_deref(), Some("cursor/with+chars="));
    for bad in ["!!", "AAA=", "", "_w"] {
        assert_eq!(
            decode_next_token(bad).unwrap_err().answer().status,
            400,
            "{bad}"
        );
    }
    let twice = format!("nextToken={token}&nextToken={token}");
    assert_eq!(
        parse_list_query(Some(&twice)).unwrap_err().answer().status,
        400
    );
}

#[test]
fn any_other_parameter_is_refused() {
    for bad in ["page=2", "metadata=a%3D1&sort=asc", "State=running"] {
        let error = parse_list_query(Some(bad)).unwrap_err();
        assert_eq!(error.answer().status, 400, "{bad}");
    }
}

#[test]
fn query_pairs_decode_names_and_values_once() {
    assert_eq!(
        query_pairs("a=1&b=x%2By+z&c&&d=").unwrap(),
        vec![
            ("a".to_owned(), "1".to_owned()),
            ("b".to_owned(), "x+y z".to_owned()),
            ("c".to_owned(), String::new()),
            ("d".to_owned(), String::new()),
        ]
    );
}

#[test]
fn a_metrics_query_names_integer_start_and_end_only() {
    assert!(check_metrics_query(None).is_ok());
    assert!(check_metrics_query(Some("start=1700000000&end=-5")).is_ok());
    for bad in ["start=", "start=1.5", "end=now", "step=1", "start=1&x=2"] {
        assert_eq!(
            check_metrics_query(Some(bad)).unwrap_err().answer().status,
            400,
            "{bad}"
        );
    }
}
