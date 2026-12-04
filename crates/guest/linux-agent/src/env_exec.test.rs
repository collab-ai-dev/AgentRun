use super::*;

fn args(text: &[&str]) -> Vec<String> {
    text.iter().map(|a| a.to_string()).collect()
}

#[test]
fn the_command_follows_the_overrides_and_the_separator() {
    let parsed = parse_args(&args(&[
        "--set", "A=1", "--set", "B=x=y", "--", "env", "-0",
    ]))
    .unwrap();
    assert_eq!(
        parsed.overrides,
        vec![
            ("A".to_string(), "1".to_string()),
            ("B".to_string(), "x=y".to_string())
        ]
    );
    assert_eq!(parsed.command, args(&["env", "-0"]));
}

#[test]
fn a_malformed_command_line_is_refused() {
    for line in [
        vec![],
        vec!["env"],
        vec!["--"],
        vec!["--set"],
        vec!["--set", "NOEQUALS", "--", "env"],
        vec!["--set", "1BAD=x", "--", "env"],
        vec!["--set", "AGENTRUN_INTERNAL_X=1", "--", "env"],
        vec!["--other", "--", "env"],
    ] {
        assert!(parse_args(&args(&line)).is_err(), "{line:?}");
    }
}

#[test]
fn the_user_comes_from_passwd_by_uid() {
    let passwd =
        "root:x:0:0:root:/root:/bin/sh\n# comment\nalice:x:1000:1000::/home/alice:/bin/sh\n";
    assert_eq!(
        user_of(passwd, 0),
        ("root".to_string(), "/root".to_string())
    );
    assert_eq!(
        user_of(passwd, 1000),
        ("alice".to_string(), "/home/alice".to_string())
    );
    assert_eq!(user_of(passwd, 4242), ("4242".to_string(), "/".to_string()));
}

#[test]
fn defaults_apply_over_the_base_and_overrides_over_both() {
    let file = EnvFile {
        epoch: "0123456789abcdef0123456789abcdef".to_string(),
        revision: 1,
        entries: [("PATH", "/opt/bin"), ("GREETING", "hi"), ("KEEP", "kept")]
            .into_iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect(),
    };
    let env = environment(
        &file,
        "alice",
        "/home/alice",
        &[("GREETING".to_string(), "hello".to_string())],
    );
    assert_eq!(env["PATH"], "/opt/bin");
    assert_eq!(env["GREETING"], "hello");
    assert_eq!(env["KEEP"], "kept");
    assert_eq!(env["HOME"], "/home/alice");
    assert_eq!(env["USER"], "alice");
    assert_eq!(env["LOGNAME"], "alice");
    let bare = environment(&EnvFile::default(), "root", "/root", &[]);
    assert_eq!(bare["PATH"], DEFAULT_PATH);
    assert_eq!(bare.len(), 4);
}
