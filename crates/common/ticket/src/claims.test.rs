use super::*;

use agentrun_error::DataPlaneCode;

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";

/// A connect payload with `extra` members appended before the closing brace.
fn connect(extra: &str) -> String {
    format!(
        r#"{{"exp":1767225890,"iat":1767225590,"kid":"k1","profile":"connect","sandbox_id":"{SANDBOX}","tenant":"t0a1b2c3","ver":1{extra}}}"#
    )
}

fn refusal(payload: &str) -> TicketError {
    parse(payload.as_bytes()).unwrap_err()
}

fn malformation(payload: &str) -> Option<Malformation> {
    refusal(payload).malformation()
}

#[test]
fn a_canonical_payload_parses() {
    let t = parse(connect("").as_bytes()).unwrap();
    assert_eq!(t.kid().as_str(), "k1");
    assert_eq!(t.kind(), TicketKind::Connect);
    assert_eq!(t.sandbox_id().to_string(), SANDBOX);
    assert_eq!(
        (t.issued_at(), t.expires_at()),
        (1_767_225_590, 1_767_225_890)
    );

    let ingress = connect(r#","port":8080"#).replace("connect", "ingress");
    assert_eq!(parse(ingress.as_bytes()).unwrap().port(), Some(8080));
}

#[test]
fn any_json_spelling_of_the_claims_parses() {
    // Whitespace, member order and escapes are the sender's; the bytes are verified as received.
    let payload = format!(
        " {{ \"ver\" : 1 ,\n\t\"t\\u0065nant\":\"t0a1b2c3\", \"kid\":\"k\\u0031\",\r\n\
         \"profile\":\"conn\\u0065ct\",\"sandbox_id\":\"{SANDBOX}\",\"iat\":-0,\"exp\":-5 }} "
    );
    let t = parse(payload.as_bytes()).unwrap();
    assert_eq!(t.kid().as_str(), "k1");
    assert_eq!(t.kind(), TicketKind::Connect);
    assert_eq!((t.issued_at(), t.expires_at()), (0, -5));
}

#[test]
fn another_version_is_refused_as_that_version_whatever_else_is_wrong() {
    for payload in [
        connect("").replace(r#""ver":1"#, r#""ver":2"#),
        connect("").replace(r#""ver":1"#, r#""ver":0"#),
        connect("").replace(r#""ver":1"#, r#""ver":"1""#),
        connect("").replace(r#""ver":1"#, r#""ver":1.0"#),
        connect("").replace(r#""ver":1"#, r#""ver":true"#),
        connect("").replace(r#""ver":1"#, r#""ver":null"#),
        connect("").replace(r#""ver":1"#, r#""ver":18446744073709551617"#),
        connect("").replace(r#","ver":1"#, ""),
        r#"{"ver":2,"node":{"a":[1,{"b":null}]},"kid":"k 1","port":0}"#.to_owned(),
        "{}".to_owned(),
    ] {
        let error = refusal(&payload);
        assert!(
            matches!(error, TicketError::UnsupportedVersion { .. }),
            "{payload}: {error:?}"
        );
        assert_eq!(
            error.data_plane_code(),
            DataPlaneCode::UnsupportedCapabilityVersion
        );
    }
}

#[test]
fn text_that_is_not_one_json_object_is_malformed() {
    for payload in [
        "",
        " ",
        "[]",
        "1",
        "\"ver\"",
        "null",
        "{",
        "{\"ver\":1",
        "{\"ver\":1,}",
        "{\"ver\" 1}",
        "{ver:1}",
        "{'ver':1}",
        "{\"ver\":01}",
        "{\"ver\":1.}",
        "{\"ver\":1e}",
        "{\"ver\":-}",
        "{\"ver\":NaN}",
        "{\"ver\":Infinity}",
        "{\"ver\":1}x",
        "{\"ver\":1}{}",
        "{\"ver\":tru}",
        "{\"ver\":\"\\x\"}",
        "{\"ver\":\"\\u12\"}",
        "{\"ver\":\"a\nb\"}",
        "{\"x\":[1,]}",
        "{\"x\":{\"a\"}}",
        "\u{feff}{\"ver\":1}",
    ] {
        assert_eq!(
            malformation(payload),
            Some(Malformation::Json),
            "{payload:?}"
        );
    }
    let invalid_utf8 = [b'{', b'"', 0xff, b'"', b':', b'1', b'}'];
    assert_eq!(
        parse(&invalid_utf8).unwrap_err().malformation(),
        Some(Malformation::Json)
    );
}

#[test]
fn a_claim_named_twice_is_malformed() {
    assert_eq!(
        malformation(&connect(r#","kid":"k1""#)),
        Some(Malformation::Json)
    );
    assert_eq!(
        malformation(&connect(r#","v\u0065r":1"#)),
        Some(Malformation::Json),
        "an escaped name is the same name"
    );
}

#[test]
fn nesting_deeper_than_the_bound_is_malformed() {
    let deep = |n: usize| connect(&format!(r#","x":{}1{}"#, "[".repeat(n), "]".repeat(n)));
    assert_eq!(
        malformation(&deep(MAX_DEPTH)),
        Some(Malformation::UnknownClaim)
    );
    assert_eq!(malformation(&deep(MAX_DEPTH + 1)), Some(Malformation::Json));
    assert_eq!(malformation(&deep(5_000)), Some(Malformation::Json));
}

#[test]
fn an_unknown_claim_is_malformed_whatever_its_value() {
    for extra in [
        r#","node":"n1""#,
        r#","node":null"#,
        r#","nbf":0"#,
        r#","Ver":1"#,
        r#","ver ":1"#,
        r#","sandbox_ids":"x""#,
        r#","x":{"y":[true,false,null,-1.5e+3,"\u00e9"]}"#,
        r#","":0"#,
    ] {
        assert_eq!(
            malformation(&connect(extra)),
            Some(Malformation::UnknownClaim),
            "{extra}"
        );
    }
}

#[test]
fn the_key_id_keeps_its_alphabet_and_length() {
    let with_kid = |kid: &str| connect("").replace(r#""kid":"k1""#, &format!(r#""kid":{kid}"#));
    for kid in [
        r#""k 1""#.to_owned(),
        r#""""#.to_owned(),
        r#""k\u00e9""#.to_owned(),
        "\"ké\"".to_owned(),
        "1".to_owned(),
        "null".to_owned(),
        format!("\"{}\"", "x".repeat(129)),
    ] {
        assert_eq!(
            malformation(&with_kid(&kid)),
            Some(Malformation::KeyId),
            "{kid}"
        );
    }
    let longest = format!("\"{}\"", "x".repeat(128));
    assert!(parse(with_kid(&longest).as_bytes()).is_ok());
    assert_eq!(
        malformation(&connect("").replace(r#""kid":"k1","#, "")),
        Some(Malformation::KeyId)
    );
}

#[test]
fn the_tenant_is_the_one_the_sandbox_id_encodes() {
    let base = connect("");
    assert_eq!(
        malformation(&base.replace(r#""tenant":"t0a1b2c3""#, r#""tenant":"t9z9z9z9""#)),
        Some(Malformation::Tenant)
    );
    assert_eq!(
        malformation(&base.replace(r#""tenant":"t0a1b2c3""#, r#""tenant":null"#)),
        Some(Malformation::Tenant)
    );
    assert_eq!(
        malformation(&base.replace(r#","tenant":"t0a1b2c3""#, "")),
        Some(Malformation::Tenant)
    );
    for sandbox in [
        "\"ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w\"",
        "\"AR1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6\"",
        "\"ar1-t0a1b2c3-zzzzzzzzzzzzzzzzzzzzzzzzz-n9x8y7w6\"",
        "47",
        "null",
    ] {
        assert_eq!(
            malformation(&base.replace(&format!("\"{SANDBOX}\""), sandbox)),
            Some(Malformation::SandboxId),
            "{sandbox}"
        );
    }
}

#[test]
fn a_profile_is_connect_or_ingress() {
    for profile in [r#""Connect""#, r#""admin""#, r#""""#, "1", "null"] {
        let payload = connect("").replace(r#""connect""#, profile);
        assert_eq!(
            malformation(&payload),
            Some(Malformation::Profile),
            "{profile}"
        );
    }
}

#[test]
fn a_port_is_on_the_tickets_that_open_one_and_in_range() {
    for extra in [r#","port":80"#, r#","port":null"#, r#","port":"80""#] {
        assert_eq!(
            malformation(&connect(extra)),
            Some(Malformation::Port),
            "connect{extra}"
        );
    }
    let of = |profile: &str, extra: &str| {
        connect(extra).replace(r#""connect""#, &format!(r#""{profile}""#))
    };
    for extra in [
        "",
        r#","port":0"#,
        r#","port":65536"#,
        r#","port":-1"#,
        r#","port":8080.0"#,
        r#","port":8e3"#,
        r#","port":"8080""#,
        r#","port":true"#,
        r#","port":null"#,
    ] {
        for profile in ["ingress", "port"] {
            assert_eq!(
                malformation(&of(profile, extra)),
                Some(Malformation::Port),
                "{profile}{extra}"
            );
        }
    }
    for (profile, port) in [("ingress", 1u16), ("ingress", 65535), ("port", 3389)] {
        let t = parse(of(profile, &format!(r#","port":{port}"#)).as_bytes()).unwrap();
        assert_eq!((t.kind().profile(), t.port()), (profile, Some(port)));
    }
}

#[test]
fn iat_and_exp_are_integers_of_64_bits() {
    let base = connect("");
    for (from, to) in [
        (r#""iat":1767225590"#, r#""iat":1767225590.5"#),
        (r#""iat":1767225590"#, r#""iat":"1767225590""#),
        (r#""iat":1767225590"#, r#""iat":false"#),
        (r#""exp":1767225890"#, r#""exp":1.76e9"#),
        (r#""exp":1767225890"#, r#""exp":9223372036854775808"#),
        (r#""exp":1767225890"#, r#""exp":-9223372036854775809"#),
        (r#""exp":1767225890,"#, ""),
    ] {
        let payload = base.replace(from, to);
        assert_eq!(malformation(&payload), Some(Malformation::Time), "{to}");
    }
    let extremes = base
        .replace(r#""iat":1767225590"#, r#""iat":-9223372036854775808"#)
        .replace(r#""exp":1767225890"#, r#""exp":9223372036854775807"#);
    let t = parse(extremes.as_bytes()).unwrap();
    assert_eq!((t.issued_at(), t.expires_at()), (i64::MIN, i64::MAX));
}

#[test]
fn the_checks_keep_their_order() {
    // An unknown claim is judged before the key ID, the key ID before the sandbox, and so on.
    let all_wrong = connect(r#","node":"n1""#)
        .replace(r#""kid":"k1""#, r#""kid":"k 1""#)
        .replace(r#""tenant":"t0a1b2c3""#, r#""tenant":"x""#);
    assert_eq!(malformation(&all_wrong), Some(Malformation::UnknownClaim));
    let no_unknown = all_wrong.replace(r#","node":"n1""#, "");
    assert_eq!(malformation(&no_unknown), Some(Malformation::KeyId));
    let kid_fixed = no_unknown.replace(r#""kid":"k 1""#, r#""kid":"k1""#);
    assert_eq!(malformation(&kid_fixed), Some(Malformation::Tenant));
    let profile_and_time = connect("")
        .replace(r#""connect""#, r#""other""#)
        .replace(r#""iat":1767225590"#, r#""iat":null"#);
    assert_eq!(malformation(&profile_and_time), Some(Malformation::Profile));
}
