use super::*;

fn line(args: &[&str]) -> String {
    let argv: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    command_line_text(&argv)
}

/// The C runtime's parse of a command line's arguments after the program, so that the quoting is
/// checked against the rules it must meet.
fn parse(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| *c == ' ' || *c == '\t') {
            chars.next();
        }
        if chars.peek().is_none() {
            return args;
        }
        let mut arg = String::new();
        let mut quoted = false;
        loop {
            let mut backslashes = 0;
            while chars.peek() == Some(&'\\') {
                chars.next();
                backslashes += 1;
            }
            match chars.peek() {
                Some('"') => {
                    arg.extend(std::iter::repeat_n('\\', backslashes / 2));
                    chars.next();
                    if backslashes % 2 == 1 {
                        arg.push('"');
                    } else if quoted && chars.peek() == Some(&'"') {
                        chars.next();
                        arg.push('"');
                    } else {
                        quoted = !quoted;
                    }
                }
                Some(c) if !quoted && (*c == ' ' || *c == '\t') => {
                    arg.extend(std::iter::repeat_n('\\', backslashes));
                    break;
                }
                Some(c) => {
                    arg.extend(std::iter::repeat_n('\\', backslashes));
                    arg.push(*c);
                    chars.next();
                }
                None => {
                    arg.extend(std::iter::repeat_n('\\', backslashes));
                    break;
                }
            }
        }
        args.push(arg);
    }
}

#[test]
fn only_arguments_that_need_quotes_get_them() {
    assert_eq!(
        line(&[r"C:\Windows\System32\cmd.exe", "/c", "dir", r"C:\Users"]),
        r"C:\Windows\System32\cmd.exe /c dir C:\Users"
    );
    assert_eq!(
        line(&[r"C:\Program Files\x.exe", "a b", ""]),
        r#""C:\Program Files\x.exe" "a b" """#
    );
}

#[test]
fn quotes_and_backslashes_round_trip_through_the_runtime_parse() {
    let cases: &[&[&str]] = &[
        &["plain", "/switch", "-flag=value"],
        &["with space", "tab\there", "new\nline"],
        &[
            r#"say "hi""#,
            r#"\"escaped\""#,
            r"trailing\",
            r"trailing two\\",
        ],
        &[r"C:\path with space\", r#"a\\"b"#, "", "\u{0b}"],
        &["ünïcödé", "日本語 テキスト"],
    ];
    for args in cases {
        let argv: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        assert_eq!(parse(&command_line_text(&argv)), argv, "{args:?}");
    }
}

#[test]
fn a_command_line_past_the_bound_is_refused() {
    let argv = vec!["x".repeat(MAX_COMMAND_LINE_UNITS)];
    assert!(command_line(&argv).is_err());
    let units = command_line(&["ab".to_string()]).unwrap();
    assert_eq!(units, vec![u16::from(b'a'), u16::from(b'b'), 0]);
}

#[test]
fn the_request_environment_replaces_names_without_regard_to_case() {
    let base = vec![
        ("Path".to_string(), r"C:\Windows".to_string()),
        ("TEMP".to_string(), r"C:\Temp".to_string()),
        ("=C:".to_string(), r"C:\".to_string()),
    ];
    let overrides = BTreeMap::from([
        ("PATH".to_string(), r"C:\tools".to_string()),
        ("alpha".to_string(), "1".to_string()),
    ]);
    let merged = merged_environment(base, Some(&overrides));
    assert_eq!(
        merged,
        vec![
            ("=C:".to_string(), r"C:\".to_string()),
            ("alpha".to_string(), "1".to_string()),
            ("PATH".to_string(), r"C:\tools".to_string()),
            ("TEMP".to_string(), r"C:\Temp".to_string()),
        ]
    );
}

#[test]
fn an_environment_block_ends_with_two_nuls() {
    let block = environment_block(&[("A".to_string(), "1".to_string())]);
    assert_eq!(block, "A=1\0\0".encode_utf16().collect::<Vec<_>>());
    assert_eq!(environment_block(&[]), vec![0, 0]);
    assert_eq!(wide("C:"), vec![u16::from(b'C'), u16::from(b':'), 0]);
}
