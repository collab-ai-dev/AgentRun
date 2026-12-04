use super::*;

const EPOCH: &str = "0123456789abcdef0123456789abcdef";

fn file(entries: &[(&str, &str)]) -> EnvFile {
    EnvFile {
        epoch: EPOCH.to_string(),
        revision: 7,
        entries: entries
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect(),
    }
}

#[test]
fn an_empty_file_is_the_header_alone() {
    let text = EnvFile::empty(EPOCH.to_string()).render().unwrap();
    assert_eq!(
        text,
        format!("# agentrun-environment-v1\n# epoch={EPOCH}\n# revision=0\n")
    );
    assert_eq!(
        EnvFile::parse(&text).unwrap(),
        EnvFile::empty(EPOCH.to_string())
    );
}

#[test]
fn values_escape_the_four_characters_and_keep_newlines() {
    let original = file(&[
        ("A_NAME", "plain"),
        ("MULTI", "line one\nline two"),
        ("Z", r#"back\slash "quote" $dollar `tick`"#),
    ]);
    let text = original.render().unwrap();
    assert!(text.contains("MULTI=\"line one\nline two\"\n"));
    assert!(text.contains(r#"Z="back\\slash \"quote\" \$dollar \`tick\`""#));
    assert_eq!(EnvFile::parse(&text).unwrap(), original);
}

#[test]
fn entries_are_sorted_by_name() {
    let text = file(&[("B", "2"), ("A", "1")]).render().unwrap();
    assert!(text.find("A=").unwrap() < text.find("B=").unwrap());
}

#[test]
fn a_reader_refuses_what_the_grammar_does_not_admit() {
    let head = format!("# agentrun-environment-v1\n# epoch={EPOCH}\n# revision=3\n");
    for (body, why) in [
        ("B=\"1\"\nA=\"2\"\n", "out of order"),
        ("A=\"1\"\nA=\"2\"\n", "repeated"),
        ("1A=\"x\"\n", "a leading digit"),
        ("A-B=\"x\"\n", "a hyphen"),
        ("AGENTRUN_INTERNAL_TOKEN=\"x\"\n", "a reserved name"),
        ("A=\"x$y\"\n", "an unescaped dollar"),
        ("A=\"x\\n\"\n", "an unknown escape"),
        ("A=\"x\"", "no final newline"),
        ("A=\"open\n", "an unclosed value"),
        ("A=x\n", "no quotes"),
    ] {
        assert!(EnvFile::parse(&format!("{head}{body}")).is_err(), "{why}");
    }
    for text in [
        "# agentrun-environment-v2\n# epoch=0123456789abcdef0123456789abcdef\n# revision=0\n",
        "# agentrun-environment-v1\n# epoch=0123\n# revision=0\n",
        "# agentrun-environment-v1\n# epoch=0123456789ABCDEF0123456789abcdef\n# revision=0\n",
        "# agentrun-environment-v1\n# epoch=0123456789abcdef0123456789abcdef\n# revision=01\n",
        "# agentrun-environment-v1\n# epoch=0123456789abcdef0123456789abcdef\n",
        "",
    ] {
        assert!(EnvFile::parse(text).is_err(), "{text:?}");
    }
}

#[test]
fn the_bounds_hold() {
    let many: Vec<(String, String)> = (0..=MAX_ENTRIES)
        .map(|index| (format!("N{index:04}"), String::new()))
        .collect();
    let too_many = EnvFile {
        epoch: EPOCH.to_string(),
        revision: 0,
        entries: many.into_iter().collect(),
    };
    assert!(too_many.render().is_err());
    let long = file(&[("A", &"x".repeat(MAX_VALUE_BYTES + 1))]);
    assert!(long.render().is_err());
    let at_limit = file(&[("A", &"x".repeat(MAX_VALUE_BYTES))]);
    assert!(at_limit.render().is_ok());
    let big = "x".repeat(MAX_FILE_BYTES + 1);
    assert!(EnvFile::parse(&big).unwrap_err().contains("above"));
}

#[cfg(target_os = "linux")]
#[test]
fn a_published_file_is_private_and_reads_back() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agentrun/environment.env");
    let original = file(&[("A", "1")]);
    publish(&path, &original).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let dir_mode = std::fs::metadata(path.parent().unwrap())
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(dir_mode, 0o700);
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(EnvFile::parse(&text).unwrap(), original);
}
