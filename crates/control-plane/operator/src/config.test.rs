use super::*;

fn flags(args: &[&str]) -> Flags {
    let args = std::iter::once("agentrun-operator").chain(args.iter().copied());
    Flags::try_parse_from(args).unwrap()
}

fn refusal(args: &[&str]) -> String {
    Settings::of(&flags(args)).unwrap_err()
}

#[test]
fn the_url_and_the_token_are_required() {
    assert!(refusal(&[]).contains("--api-url"));
    assert!(refusal(&["--api-url=https://api:8443"]).contains("--token-file"));
    let settings = Settings::of(&flags(&[
        "--api-url=https://api:8443",
        "--token-file=/run/t",
        "--api-ca-file=/run/ca.crt",
    ]));
    let expected = Settings {
        api_url: "https://api:8443".to_owned(),
        api_ca_file: Some("/run/ca.crt".into()),
        token_file: "/run/t".into(),
        call_timeout: Duration::from_secs(120),
    };
    assert_eq!(settings, Ok(expected));
}

#[test]
fn the_token_crosses_no_network_in_the_clear_unless_that_is_stated() {
    let token = "--token-file=/run/t";
    let refused = refusal(&["--api-url=http://api:8080", token]);
    assert!(refused.contains("--api-url"), "{refused}");
    let ways: [&[&str]; 2] = [
        &["--api-url=http://127.0.0.1:8080", token],
        &[
            "--api-url=http://api:8080",
            "--api-transport=trusted-proxy",
            token,
        ],
    ];
    for way in ways {
        Settings::of(&flags(way)).unwrap();
    }
    for bad in ["ftp://api", "api:8443", "https://"] {
        refusal(&[&format!("--api-url={bad}"), token]);
    }
}

#[test]
fn an_authority_without_tls_and_a_timeout_out_of_bounds_are_refused() {
    let local = "--api-url=http://127.0.0.1:8080";
    let token = "--token-file=/run/t";
    let refused = refusal(&[local, token, "--api-ca-file=/run/ca.crt"]);
    assert!(refused.contains("--api-ca-file"), "{refused}");
    for secs in ["0", "3601"] {
        let timeout = format!("--call-timeout-secs={secs}");
        assert!(refusal(&[local, token, &timeout]).contains("--call-timeout-secs"));
    }
}

#[test]
fn a_check_reads_the_flags_or_the_files_too() {
    assert_eq!(flags(&["--check"]).check, Some(Check::Flags));
    assert_eq!(flags(&["--check=full"]).check, Some(Check::Full));
    assert_eq!(flags(&[]).check, None);
}

#[test]
fn metrics_that_other_hosts_reach_need_a_token_or_a_word() {
    let of = |more: &[&str]| {
        let base = [
            "agentrun-operator",
            "--api-url=https://api",
            "--token-file=/t",
        ];
        let flags = Flags::try_parse_from(base.iter().chain(more)).map_err(|e| e.to_string())?;
        Settings::of(&flags)
    };
    let (exposed, token) = ("--metrics-listen=0.0.0.0:2675", "--metrics-token-file=/s");
    of(&[]).unwrap();
    assert!(of(&[exposed]).unwrap_err().contains("no token file"));
    of(&[exposed, token]).unwrap();
    of(&[exposed, "--metrics-open"]).unwrap();
    of(&[exposed, token, "--metrics-open"]).unwrap_err();
}
